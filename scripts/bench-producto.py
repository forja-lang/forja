#!/usr/bin/env python3
"""Perfil reproducible de producto de Forja AOT.

Mide lo que le importa a quien usa el lenguaje, no sólo un bucle:
- compilación AOT vs rustc (tiempo y tamaño de binario);
- arranque y RSS pico de un programa mínimo;
- JSON (serializar + parsear) interno y RSS;
- latencia de cuadros de std/ui (headless, FORJA_UI_HEADLESS=1);
- latencia p50/p95 y req/s de un servidor HTTP AOT real.

Uso:
    python scripts/bench-producto.py                 # perfil + tabla
    python scripts/bench-producto.py --json F        # además guarda JSON
    python scripts/bench-producto.py --update        # regenera baseline
    python scripts/bench-producto.py --check         # compara con baseline

No usa dependencias externas. En Windows y Unix mide RSS pico con
GetProcessMemoryInfo / wait4 (igual que bench-competencias.py).
"""
from __future__ import annotations

import argparse
import ctypes
import json
import os
import re
import select
import shutil
import signal
import socket
import statistics
import subprocess
import sys
import time
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
DIR = RAIZ / "benches" / "producto"
OUT = RAIZ / "target" / "bench-producto"
BASE = DIR / "baseline.json"
WIN = os.name == "nt"
EXE = ".exe" if WIN else ""
FORJA = Path(os.environ.get("FORJA") or (RAIZ / "target" / "release" / ("forja.exe" if WIN else "forja")))
if not FORJA.is_absolute():
    FORJA = (Path.cwd() / FORJA).resolve()
RUSTC = os.environ.get("RUSTC") or shutil.which("rustc")
REPS = int(os.environ.get("REPS", "3"))
HTTP_REQS = int(os.environ.get("HTTP_REQS", "500"))
UI_FRAMES = os.environ.get("UI_FRAMES", "120")


# ── medición de procesos ────────────────────────────────────────────────────
if WIN:
    class _PMC(ctypes.Structure):
        _fields_ = [
            ("cb", ctypes.c_ulong), ("PageFaultCount", ctypes.c_ulong),
            ("PeakWorkingSetSize", ctypes.c_size_t), ("WorkingSetSize", ctypes.c_size_t),
            ("QuotaPeakPagedPoolUsage", ctypes.c_size_t), ("QuotaPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t), ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
            ("PagefileUsage", ctypes.c_size_t), ("PeakPagefileUsage", ctypes.c_size_t),
        ]
    _psapi = ctypes.windll.psapi


def _rss_handle_win(h) -> float:
    pmc = _PMC()
    pmc.cb = ctypes.sizeof(_PMC)
    if _psapi.GetProcessMemoryInfo(h, ctypes.byref(pmc), pmc.cb):
        return pmc.PeakWorkingSetSize / (1024.0 * 1024.0)
    return 0.0


def medir_proceso(cmd, env=None, timeout=120.0, stdin_nulo=True):
    """Ejecuta cmd; devuelve (stdout, wall_ms, rss_pico_mib)."""
    entorno = os.environ.copy()
    if env:
        entorno.update(env)
    if WIN:
        proc = subprocess.Popen(
            cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=entorno,
            stdin=subprocess.DEVNULL if stdin_nulo else None,
        )
        pico = 0.0
        t0 = time.perf_counter()
        while True:
            r = _rss_handle_win(int(proc._handle))
            if r > pico:
                pico = r
            if proc.poll() is not None:
                break
            if time.perf_counter() - t0 > timeout:
                proc.kill()
                raise TimeoutError(f"{cmd[0]}: excedió {timeout}s")
            time.sleep(0.002)
        salida = proc.stdout.read() if proc.stdout else b""
        wall = (time.perf_counter() - t0) * 1000.0
        proc.wait()
        if proc.returncode != 0:
            raise RuntimeError(f"{cmd[0]} salió {proc.returncode}: {salida.decode('utf-8','replace')[-400:]}")
        return salida.decode("utf-8", "replace"), wall, max(pico, 0.1)

    r, w = os.pipe()
    t0 = time.perf_counter()
    pid = os.fork()
    if pid == 0:
        try:
            os.close(r)
            os.dup2(w, 1)
            os.dup2(w, 2)
            os.close(w)
            if stdin_nulo:
                dn = os.open(os.devnull, os.O_RDONLY)
                os.dup2(dn, 0)
                os.close(dn)
            os.execvpe(cmd[0], cmd, entorno)
        finally:
            os._exit(127)
    os.close(w)
    datos = bytearray()
    limite = time.monotonic() + timeout
    try:
        while True:
            restante = limite - time.monotonic()
            if restante <= 0:
                raise TimeoutError(f"{cmd[0]}: excedió {timeout}s")
            listos, _, _ = select.select([r], [], [], restante)
            if not listos:
                raise TimeoutError(f"{cmd[0]}: excedió {timeout}s")
            trozo = os.read(r, 65536)
            if not trozo:
                break
            datos.extend(trozo)
    except BaseException:
        try:
            os.kill(pid, signal.SIGKILL)
        except OSError:
            pass
        os.close(r)
        try:
            os.waitpid(pid, 0)
        except OSError:
            pass
        raise
    os.close(r)
    _, estado, uso = os.wait4(pid, 0)
    wall = (time.perf_counter() - t0) * 1000.0
    if not os.WIFEXITED(estado) or os.WEXITSTATUS(estado) != 0:
        raise RuntimeError(f"{cmd[0]} salió {estado}: {datos.decode('utf-8','replace')[-400:]}")
    if sys.platform == "darwin":
        rss = uso.ru_maxrss / (1024.0 * 1024.0)
    else:
        rss = uso.ru_maxrss / 1024.0
    return datos.decode("utf-8", "replace"), wall, rss


def mediana(valores):
    return statistics.median(valores) if valores else 0.0


def compilar(fuente: Path, salida: Path):
    salida.parent.mkdir(parents=True, exist_ok=True)
    t0 = time.perf_counter()
    env = os.environ.copy()
    env["FORJA_SIN_CACHE_EXE"] = "1"
    res = subprocess.run(
        [str(FORJA), "aot", str(fuente), str(salida)],
        env=env,
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180,
    )
    ms = (time.perf_counter() - t0) * 1000.0
    if res.returncode != 0:
        raise RuntimeError(f"forja aot falló para {fuente.name}: {res.stdout.decode('utf-8','replace')[-500:]}")
    return ms


def compilar_rust(src: Path, exe: Path) -> float:
    t0 = time.perf_counter()
    res = subprocess.run(
        [RUSTC, "-O", str(src), "-o", str(exe)],
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120,
    )
    ms = (time.perf_counter() - t0) * 1000.0
    if res.returncode != 0:
        raise RuntimeError(f"rustc falló: {res.stdout.decode('utf-8','replace')[-500:]}")
    return ms


def extraer(patron: str, texto: str) -> float:
    m = re.search(patron, texto)
    if not m:
        raise RuntimeError(f"no se encontró {patron!r} en la salida:\n{texto[-500:]}")
    return float(m.group(1).replace(",", "."))


def rss_pid(pid: int) -> float:
    if WIN:
        try:
            k32 = ctypes.windll.kernel32
            k32.OpenProcess.restype = ctypes.c_void_p
            h = k32.OpenProcess(0x1000 | 0x0010, False, int(pid))
            if not h:
                return 0.0
            r = _rss_handle_win(h)
            k32.CloseHandle(ctypes.c_void_p(h))
            return r
        except Exception:
            return 0.0
    try:
        if sys.platform.startswith("linux"):
            txt = Path(f"/proc/{pid}/status").read_text(encoding="utf-8", errors="ignore")
            m = re.search(r"^VmRSS:\s+(\d+)\s+kB", txt, re.M)
            return float(m.group(1)) / 1024.0 if m else 0.0
        out = subprocess.check_output(["ps", "-o", "rss=", "-p", str(pid)], text=True)
        return float(out.strip()) / 1024.0 if out.strip() else 0.0
    except Exception:
        return 0.0


def puerto_libre() -> int:
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


# ── benchmarks ──────────────────────────────────────────────────────────────
def medir_arranque(exe: Path):
    walls, rss = [], []
    for _ in range(10):
        _, w, r = medir_proceso([str(exe)], timeout=30)
        walls.append(w)
        rss.append(r)
    return mediana(walls), mediana(rss)


def bench_json(exe: Path):
    ms_vals, rss_vals = [], []
    for _ in range(REPS):
        out, _, r = medir_proceso([str(exe)], timeout=120)
        ms_vals.append(extraer(r"JSON ms:\s*([0-9.]+)", out))
        rss_vals.append(r)
    ms = min(ms_vals)
    return {"json_ms": ms, "json_ops_s": 50000.0 / (ms / 1000.0) if ms > 0 else 0.0,
            "json_rss_mib": mediana(rss_vals)}


def bench_ui(exe: Path):
    proms, maxs, walls, rss_vals = [], [], [], []
    frames = 0
    for _ in range(REPS):
        out, w, r = medir_proceso(
            [str(exe)],
            env={"FORJA_UI_HEADLESS": "1", "FORJA_UI_FRAMES": str(UI_FRAMES)},
            timeout=120,
        )
        proms.append(extraer(r"UI promedio ms:\s*([0-9.]+)", out))
        maxs.append(extraer(r"UI max ms:\s*([0-9.]+)", out))
        frames = int(extraer(r"UI cuadros:\s*([0-9]+)", out))
        walls.append(w)
        rss_vals.append(r)
    return {"ui_promedio_ms": mediana(proms), "ui_max_ms": mediana(maxs),
            "ui_cuadros": frames, "ui_wall_ms": mediana(walls),
            "ui_rss_mib": mediana(rss_vals)}


def bench_http(exe: Path):
    puerto = puerto_libre()
    entorno = os.environ.copy()
    entorno["FORJA_BENCH_PORT"] = str(puerto)
    log = OUT / "http-server.log"
    f = open(log, "wb")
    proc = subprocess.Popen([str(exe)], stdout=f, stderr=subprocess.STDOUT, env=entorno)
    try:
        limite = time.monotonic() + 15
        while True:
            try:
                with socket.create_connection(("127.0.0.1", puerto), timeout=0.2):
                    break
            except OSError:
                if time.monotonic() > limite:
                    raise RuntimeError(f"servidor HTTP no escuchó en {puerto}:\n{log.read_text(errors='replace')[-500:]}")
                if proc.poll() is not None:
                    raise RuntimeError(f"servidor HTTP salió {proc.returncode}")
                time.sleep(0.05)
        import http.client

        def nueva():
            return http.client.HTTPConnection("127.0.0.1", puerto, timeout=5)

        conn = nueva()

        def pedir():
            nonlocal conn
            for intento in range(2):
                try:
                    conn.request("GET", "/ping")
                    r = conn.getresponse()
                    cuerpo = r.read()
                    cerrar = (r.getheader("Connection") or "").lower() == "close"
                    if r.status != 200 or cuerpo != b"pong":
                        raise RuntimeError(f"respuesta HTTP inesperada: {r.status} {cuerpo!r}")
                    if cerrar:
                        conn.close()
                        conn = nueva()
                    return
                except (ConnectionResetError, http.client.RemoteDisconnected, BrokenPipeError):
                    conn.close()
                    conn = nueva()
                    if intento == 1:
                        raise

        for _ in range(20):
            pedir()
        tiempos = []
        t0 = time.perf_counter()
        for _ in range(HTTP_REQS):
            q0 = time.perf_counter()
            pedir()
            tiempos.append((time.perf_counter() - q0) * 1000.0)
        total = time.perf_counter() - t0
        conn.close()
        rss = 0.0
        for _ in range(5):
            r = rss_pid(proc.pid)
            if r > rss:
                rss = r
            time.sleep(0.01)
        tiempos.sort()
        p50 = tiempos[len(tiempos) // 2]
        p95 = tiempos[int(len(tiempos) * 0.95)]
        return {"http_p50_ms": p50, "http_p95_ms": p95,
                "http_promedio_ms": statistics.mean(tiempos),
                "http_rps": HTTP_REQS / total if total > 0 else 0.0,
                "http_rss_mib": rss}
    finally:
        try:
            proc.terminate()
            proc.wait(timeout=5)
        except Exception:
            try:
                proc.kill()
            except Exception:
                pass
        f.close()


def main() -> int:
    ap = argparse.ArgumentParser(description="Perfil de producto AOT de Forja")
    ap.add_argument("--json", default=str(OUT / "producto.json"), help="salida JSON")
    ap.add_argument("--baseline", default=str(BASE), help="baseline para --update/--check")
    ap.add_argument("--update", action="store_true", help="regenerar baseline")
    ap.add_argument("--check", action="store_true", help="fallar si empeora > factor contra baseline")
    ap.add_argument("--factor", type=float, default=3.0, help="factor máximo permitido en --check")
    args = ap.parse_args()

    if not FORJA.exists():
        print(f"❌ Falta {FORJA}; compilá con cargo build --release --bin forja", file=sys.stderr)
        return 2
    OUT.mkdir(parents=True, exist_ok=True)
    m = {}
    print("== Compilando fixtures ==", file=sys.stderr)
    exes = {}
    compilas = {}
    for nombre in ("hola", "json", "ui", "http"):
        exe = OUT / f"{nombre}{EXE}"
        compilas[nombre] = compilar(DIR / f"{nombre}.fa", exe)
        exes[nombre] = exe
    # tiempo de compilación mediano de hola (3 compilaciones extra)
    tm = [compilas["hola"]]
    for i in range(2):
        tm.append(compilar(DIR / "hola.fa", OUT / f"hola_{i}{EXE}"))
    m["compilar_forja_ms"] = mediana(tm)
    m["binario_forja_kib"] = exes["hola"].stat().st_size / 1024.0
    hola_w, hola_rss = medir_arranque(exes["hola"])
    m["arranque_forja_ms"] = hola_w
    m["rss_forja_mib"] = hola_rss

    # Comparación con Rust si hay rustc (mismo proceso/máquina).
    if RUSTC:
        try:
            src = OUT / "hola.rs"
            src.write_text('fn main(){println!("hola producto");}\n', encoding="utf-8")
            r_exe = OUT / f"hola_rust{EXE}"
            rc = [compilar_rust(src, r_exe)]
            for i in range(2):
                rc.append(compilar_rust(src, OUT / f"hola_rust_{i}{EXE}"))
            m["compilar_rust_ms"] = mediana(rc)
            m["binario_rust_kib"] = r_exe.stat().st_size / 1024.0
            rw, rr = medir_arranque(r_exe)
            m["arranque_rust_ms"] = rw
            m["rss_rust_mib"] = rr
            m["compilar_ratio"] = m["compilar_forja_ms"] / m["compilar_rust_ms"] if m["compilar_rust_ms"] else 0
            m["binario_ratio"] = m["binario_forja_kib"] / m["binario_rust_kib"] if m["binario_rust_kib"] else 0
            m["arranque_ratio"] = m["arranque_forja_ms"] / m["arranque_rust_ms"] if m["arranque_rust_ms"] else 0
            m["rss_ratio"] = m["rss_forja_mib"] / m["rss_rust_mib"] if m["rss_rust_mib"] else 0
        except Exception as e:
            print(f"⚠️  Rust no medido: {e}", file=sys.stderr)
    else:
        print("⚠️  rustc no está en PATH: se omite la comparación con Rust", file=sys.stderr)

    print("== JSON ==", file=sys.stderr)
    m.update(bench_json(exes["json"]))
    print("== UI headless ==", file=sys.stderr)
    m.update(bench_ui(exes["ui"]))
    print("== HTTP ==", file=sys.stderr)
    m.update(bench_http(exes["http"]))

    datos = {
        "schema": 1,
        "fecha": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "os": sys.platform,
        "reps": REPS,
        "metricas": m,
    }
    Path(args.json).parent.mkdir(parents=True, exist_ok=True)
    Path(args.json).write_text(json.dumps(datos, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

    def f2(x):
        return f"{x:.2f}" if isinstance(x, float) else str(x)

    print(f"\nForja: {FORJA} | Rust: {RUSTC or 'n/d'} | reps={REPS}\n")
    print(f"compilar (forja/rust): {f2(m['compilar_forja_ms'])} / {f2(m.get('compilar_rust_ms', 0))} ms"
          f"  ratio {f2(m.get('compilar_ratio', 0))}x")
    print(f"binario  (forja/rust): {f2(m['binario_forja_kib'])} / {f2(m.get('binario_rust_kib', 0))} KiB"
          f"  ratio {f2(m.get('binario_ratio', 0))}x")
    print(f"arranque (forja/rust): {f2(m['arranque_forja_ms'])} / {f2(m.get('arranque_rust_ms', 0))} ms"
          f"  ratio {f2(m.get('arranque_ratio', 0))}x")
    print(f"RSS hola (forja/rust): {f2(m['rss_forja_mib'])} / {f2(m.get('rss_rust_mib', 0))} MiB"
          f"  ratio {f2(m.get('rss_ratio', 0))}x")
    print(f"JSON: {f2(m['json_ms'])} ms  ({f2(m['json_ops_s'])} ops/s)  RSS {f2(m['json_rss_mib'])} MiB")
    print(f"UI:   prom {f2(m['ui_promedio_ms'])} ms  max {f2(m['ui_max_ms'])} ms  {int(m['ui_cuadros'])} cuadros"
          f"  pared {f2(m['ui_wall_ms'])} ms  RSS {f2(m['ui_rss_mib'])} MiB")
    print(f"HTTP: p50 {f2(m['http_p50_ms'])} ms  p95 {f2(m['http_p95_ms'])} ms"
          f"  {f2(m['http_rps'])} req/s  RSS servidor {f2(m['http_rss_mib'])} MiB")
    print(f"\nJSON guardado en {args.json}")

    if args.update:
        Path(args.baseline).parent.mkdir(parents=True, exist_ok=True)
        Path(args.baseline).write_text(json.dumps(datos, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        print(f"✅ baseline actualizada: {args.baseline}")
    elif args.check:
        bpath = Path(args.baseline)
        if not bpath.exists():
            print(f"⚠️  sin baseline en {bpath}", file=sys.stderr)
            return 0
        base = json.loads(bpath.read_text(encoding="utf-8")).get("metricas", {})
        malos = []
        for k, v in m.items():
            if k not in base or not isinstance(v, (int, float)) or base[k] in (None, 0):
                continue
            # sólo métricas "más es peor" se comparan por factor
            if k.endswith("_ops_s") or k.endswith("_rps") or k == "ui_cuadros":
                continue
            if v > base[k] * args.factor:
                malos.append((k, base[k], v))
        for k, b, v in malos:
            print(f"⚠️  {k}: {f2(v)} vs baseline {f2(b)} (> {args.factor}x)", file=sys.stderr)
        if malos:
            return 1
        print("✅ perfil dentro del baseline")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
