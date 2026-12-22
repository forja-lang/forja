#!/usr/bin/env python3
"""Benchmarks de `benches/competencias/`: Forja AOT vs Rust (`rustc -O`).

Mide el **tiempo interno** que reporta cada programa (no el de pared del
proceso), el **RSS pico** y el **tamaño de cada binario**. Toma el mínimo de
`REPETICIONES` corridas para el tiempo y la mediana para el RSS; pensado para
correr con la máquina quieta.

Uso:
    scripts/bench-competencias.sh                 # mide y compara con la baseline
    scripts/bench-competencias.sh --update        # regenera la baseline
    REPETICIONES=5 scripts/bench-competencias.sh
"""
import ctypes
import json
import os
import re
import select
import shutil
import signal
import statistics
import subprocess
import sys
import time
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
DIR = RAIZ / "benches" / "competencias"
OUT = RAIZ / "target" / "bench-competencias"
BASE = DIR / "baseline.json"
WIN = os.name == "nt"
EXE = ".exe" if WIN else ""

FORJA = Path(os.environ.get("FORJA") or (RAIZ / "target" / "release" / ("forja.exe" if WIN else "forja")))
if not FORJA.is_absolute():
    FORJA = (Path.cwd() / FORJA).resolve()
REPETICIONES = int(os.environ.get("REPETICIONES", "5"))
UMBRAL = float(os.environ.get("UMBRAL_REGRESION", "2.5"))
RUSTC = os.environ.get("RUSTC") or shutil.which("rustc")

CASOS = [
    ("ffi", "ffi.fa", "ffi.rs"),
    ("dispatch", "dispatch.fa", "rust_escala/dispatch.rs"),
    ("parseo", "parseo.fa", "parseo.rs"),
    ("memcache", "memcache_repetir.fa", "rust_escala/memcache.rs"),
    ("vectores", "vectores.fa", "vectores.rs"),
    ("overflowpanic", "overflowpanic.fa", "rust_escala/overflowpanic.rs"),
    ("hash", "hash.fa", "hash.rs"),
    ("erroresanidados", "erroresanidados.fa", "erroresanidados.rs"),
    ("concurrencia", "concurrencia.fa", "rust_escala/concurrencia.rs"),
    ("stress", "stress5m.fa", "stress.rs"),
]

# Tiempo interno reportado por el programa: Forja imprime ms enteros; Rust usa
# `{:.2?}` de Duration (s/ms/µs/ns).
RE_TIEMPO = re.compile(
    r"Tiempo(?:\s+de\s+[^:]+)?\s*:\s*([0-9]+(?:[.,][0-9]+)?)\s*(ns|µs|us|ms|s)"
)
A_MS = {"ns": 1e-6, "µs": 1e-3, "us": 1e-3, "ms": 1.0, "s": 1000.0}


def parsear_ms(salida, caso):
    valores = [
        float(m.group(1).replace(",", ".")) * A_MS[m.group(2)]
        for m in RE_TIEMPO.finditer(salida)
    ]
    if not valores:
        raise RuntimeError(f"{caso}: no se encontró tiempo interno en la salida:\n{salida}")
    return sum(valores)  # memcache reporta dos recorridos (hit + miss)


if WIN:
    class PMC(ctypes.Structure):
        _fields_ = [
            ("cb", ctypes.c_ulong),
            ("PageFaultCount", ctypes.c_ulong),
            ("PeakWorkingSetSize", ctypes.c_size_t),
            ("WorkingSetSize", ctypes.c_size_t),
            ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
            ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
            ("PagefileUsage", ctypes.c_size_t),
            ("PeakPagefileUsage", ctypes.c_size_t),
        ]

    _psapi = ctypes.windll.psapi
    _psapi.GetProcessMemoryInfo.argtypes = [
        ctypes.c_void_p,
        ctypes.POINTER(PMC),
        ctypes.c_ulong,
    ]
    _psapi.GetProcessMemoryInfo.restype = ctypes.c_int
    _handle_t = ctypes.c_void_p


def medir_windows(exe, timeout):
    proc = subprocess.Popen([str(exe)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    h = _handle_t(int(proc._handle))
    pico = 0
    inicio = time.monotonic()
    while True:
        pmc = PMC()
        pmc.cb = ctypes.sizeof(PMC)
        if _psapi.GetProcessMemoryInfo(h, ctypes.byref(pmc), pmc.cb):
            if pmc.PeakWorkingSetSize > pico:
                pico = pmc.PeakWorkingSetSize
        if proc.poll() is not None:
            break
        if time.monotonic() - inicio > timeout:
            proc.kill()
            raise TimeoutError(f"{exe}: excedió {timeout}s")
        time.sleep(0.002)
    salida = proc.stdout.read()
    proc.wait()
    if pico == 0:
        raise RuntimeError(f"{exe}: no se pudo medir RSS pico")
    return salida.decode("utf-8", "replace"), pico / (1024.0 * 1024.0)


def medir_unix(exe, timeout):
    r, w = os.pipe()
    pid = os.fork()
    if pid == 0:
        try:
            os.close(r)
            os.dup2(w, 1)
            os.dup2(w, 2)
            os.close(w)
            devnull = os.open(os.devnull, os.O_RDONLY)
            os.dup2(devnull, 0)
            os.execv(str(exe), [str(exe)])
        finally:
            os._exit(127)
    os.close(w)
    datos = bytearray()
    limite = time.monotonic() + timeout
    try:
        while True:
            restante = limite - time.monotonic()
            if restante <= 0:
                raise TimeoutError(f"{exe}: excedió {timeout}s")
            listos, _, _ = select.select([r], [], [], restante)
            if not listos:
                raise TimeoutError(f"{exe}: excedió {timeout}s")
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
    if not os.WIFEXITED(estado) or os.WEXITSTATUS(estado) != 0:
        raise RuntimeError(f"{exe}: salió con estado {estado}")
    # Linux: ru_maxrss en KiB; macOS: en bytes.
    if sys.platform == "darwin":
        rss_mib = uso.ru_maxrss / (1024.0 * 1024.0)
    else:
        rss_mib = uso.ru_maxrss / 1024.0
    return datos.decode("utf-8", "replace"), rss_mib


def medir_una(exe, timeout=180):
    if WIN:
        return medir_windows(exe, timeout)
    return medir_unix(exe, timeout)


def medir_binario(exe, caso):
    tiempos = []
    rss = []
    for _ in range(REPETICIONES):
        salida, pico = medir_una(exe)
        tiempos.append(parsear_ms(salida, caso))
        rss.append(pico)
    return min(tiempos), statistics.median(rss)


def autoprueba():
    assert parsear_ms("Tiempo de ejecución: 17 ms\n", "x") == 17.0
    assert parsear_ms("Tiempo de ejecución: 16.84ms\n", "x") == 16.84
    assert abs(parsear_ms("Tiempo de ejecución: 395.00µs\n", "x") - 0.395) < 1e-9
    assert abs(parsear_ms("Tiempo de análisis: 1.20s\n", "x") - 1200.0) < 1e-9
    assert (
        parsear_ms(
            "Suma Hit: 1 | Tiempo: 10 ms\nSuma Miss: 2 | Tiempo: 12.5ms\n", "memcache"
        )
        == 22.5
    )
    try:
        parsear_ms("sin tiempos\n", "x")
    except RuntimeError:
        pass
    else:
        raise AssertionError("debió fallar sin tiempos")


def ejecutar_compilacion(orden, log):
    with open(log, "w", encoding="utf-8") as f:
        proc = subprocess.run(orden, stdout=f, stderr=subprocess.STDOUT)
    texto = Path(log).read_text(encoding="utf-8", errors="replace")
    return proc.returncode, texto


def main():
    if "--self-test" in sys.argv[1:]:
        autoprueba()
        print("✅ self-test OK")
        return 0
    actualizar = "--update" in sys.argv[1:]
    if not FORJA.exists():
        print(f"❌ Falta {FORJA}. Compilá con: cargo build --release -p forja-cli", file=sys.stderr)
        return 2
    if not RUSTC:
        print("❌ No se encontró rustc en PATH (o RUSTC).", file=sys.stderr)
        return 2

    if OUT.exists():
        # Un binario viejo se mediría como si fuera de esta corrida.
        for hijo in OUT.iterdir():
            if hijo.is_dir():
                shutil.rmtree(hijo)
            else:
                hijo.unlink()
    OUT.mkdir(parents=True, exist_ok=True)

    print(f"Forja: {FORJA}")
    print(f"Repeticiones: {REPETICIONES} (tiempo = mínimo; RSS = mediana)")
    print("Tiempo interno reportado por cada programa; RSS pico; tamaño de binario.")
    print()
    cabecera = (
        f"{'caso':<17} {'forja ms':>10} {'rust ms':>10} {'ratio':>8} "
        f"{'forja MiB':>10} {'rust MiB':>10} {'forja KiB':>10} {'rust KiB':>10}"
    )
    print(cabecera)
    print("-" * len(cabecera))

    filas = {}
    fallo = False
    for caso, fsrc, rsrc in CASOS:
        fsrc = DIR / fsrc
        rsrc = DIR / rsrc
        if caso == "ffi" and not WIN:
            # `ffi.fa` declara la libc de Windows; en Unix se usa la del sistema.
            lib = "libSystem.B.dylib" if sys.platform == "darwin" else "libc.so.6"
            fuente = OUT / "ffi.fa"
            fuente.write_text(
                fsrc.read_text(encoding="utf-8").replace("msvcrt.dll", lib),
                encoding="utf-8",
            )
            fsrc = fuente
        fout = OUT / f"{caso}{EXE}"
        rout = OUT / f"{caso}.rust{EXE}"
        log_f = OUT / f"{caso}.build.log"
        log_r = OUT / f"{caso}.rust.log"

        codigo, texto = ejecutar_compilacion(
            [str(FORJA), "aot", str(fsrc), str(fout)], log_f
        )
        if codigo != 0 or not fout.exists():
            print(f"❌ {caso}: Forja no compiló (ver {log_f})", file=sys.stderr)
            print("\n".join(texto.splitlines()[-3:]), file=sys.stderr)
            fallo = True
            continue
        codigo, texto = ejecutar_compilacion(
            [RUSTC, "-O", "-o", str(rout), str(rsrc)], log_r
        )
        if codigo != 0 or not rout.exists():
            print(f"❌ {caso}: rustc falló (ver {log_r})", file=sys.stderr)
            print("\n".join(texto.splitlines()[-3:]), file=sys.stderr)
            fallo = True
            continue

        try:
            t_forja, rss_forja = medir_binario(fout, caso)
            t_rust, rss_rust = medir_binario(rout, caso)
        except Exception as e:  # noqa: BLE001 - reportar y seguir con el resto
            print(f"❌ {caso}: {e}", file=sys.stderr)
            fallo = True
            continue

        ratio = t_forja / t_rust if t_rust > 0 else 999.0
        bin_forja = fout.stat().st_size / 1024.0
        bin_rust = rout.stat().st_size / 1024.0
        print(
            f"{caso:<17} {t_forja:>10.2f} {t_rust:>10.2f} {ratio:>7.2f}x "
            f"{rss_forja:>10.1f} {rss_rust:>10.1f} {bin_forja:>10.1f} {bin_rust:>10.1f}"
        )
        filas[caso] = {
            "forja_ms": round(t_forja, 3),
            "rust_ms": round(t_rust, 3),
            "ratio": round(ratio, 3),
            "forja_rss_mib": round(rss_forja, 2),
            "rust_rss_mib": round(rss_rust, 2),
            "forja_bin_kib": round(bin_forja, 1),
            "rust_bin_kib": round(bin_rust, 1),
        }

    if fallo:
        print("\n❌ Algunos casos no compilaron o fallaron.", file=sys.stderr)
        return 1

    if actualizar:
        datos = {
            "nota": (
                "Tiempo interno mínimo de REPETICIONES (ms), RSS pico (mediana, MiB) "
                "y tamaño de binario (KiB). Ratio = forja/rust. Regenerar con "
                "scripts/bench-competencias.sh --update"
            ),
            "plataforma": f"{sys.platform}",
            "repeticiones": REPETICIONES,
            "casos": filas,
        }
        BASE.write_text(json.dumps(datos, indent=2, sort_keys=True) + "\n", encoding="utf-8")
        print(f"\n✅ baseline actualizada: {BASE}")
        return 0

    if BASE.exists():
        datos_base = json.loads(BASE.read_text(encoding="utf-8"))
        plataforma_base = datos_base.get("plataforma")
        if plataforma_base and plataforma_base != sys.platform:
            print(
                f"\n(omito comparación contra baseline de {plataforma_base} en {sys.platform})",
                file=sys.stderr,
            )
            return 0
        base = datos_base["casos"]
        peor = False
        for caso, fila in filas.items():
            esperado = base.get(caso, {}).get("ratio")
            if esperado is None:
                continue
            if fila["ratio"] > esperado * UMBRAL:
                print(
                    f"⚠️  {caso}: ratio {fila['ratio']:.2f}x vs baseline {esperado:.2f}x",
                    file=sys.stderr,
                )
                peor = True
        print("\n✅ ratios dentro de la baseline" if not peor else "\n❌ regresión de rendimiento")
        return 1 if peor else 0

    print("\n(sin baseline todavía: generá una con --update)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
