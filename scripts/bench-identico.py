#!/usr/bin/env python3
"""Compara el MISMO código pesado en Forja AOT vs Rust.

Fixtures en `benches/identico/`:
- `pesado.{fa,rs}`: recurrencia lineal con módulo constante (80M iteraciones).
- `fib.{fa,rs}`: Fibonacci recursivo ingenuo `fib(40)` (sin memoización).

Mide:
- tiempo de compilación (forja aot vs rustc -O, mediana de N);
- tamaño de binario;
- tiempo de ejecución interno (lo reporta el programa) y pared (proceso),
  con el resultado verificado idéntico entre ambos.

Uso:
    python scripts/bench-identico.py [--compilar-reps 3] [--reps 5]
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
FIX = RAIZ / "benches" / "identico"
OUT = RAIZ / "target" / "bench-identico"
WIN = os.name == "nt"
EXE = ".exe" if WIN else ""
FORJA = Path(os.environ.get("FORJA") or (RAIZ / "target" / "release" / ("forja.exe" if WIN else "forja")))
if not FORJA.is_absolute():
    FORJA = (Path.cwd() / FORJA).resolve()
RUSTC = os.environ.get("RUSTC") or shutil.which("rustc")


def mediana(xs):
    return statistics.median(xs) if xs else 0.0


def compilar_forja(src: Path, exe: Path, cwd: Path, cache: Path) -> float:
    t0 = time.perf_counter()
    env = os.environ.copy()
    env["FORJA_RUNTIME_CACHE"] = str(cache)
    env["FORJA_SIN_CACHE_EXE"] = "1"
    r = subprocess.run(
        [str(FORJA), "aot", str(src), str(exe)],
        cwd=cwd,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        timeout=180,
    )
    ms = (time.perf_counter() - t0) * 1000.0
    if r.returncode != 0:
        raise RuntimeError(f"forja aot falló ({src.name}):\n{r.stdout.decode('utf-8','replace')[-800:]}")
    return ms


def compilar_rust(src: Path, exe: Path) -> float:
    t0 = time.perf_counter()
    r = subprocess.run(
        [RUSTC, "-O", str(src), "-o", str(exe)],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        timeout=120,
    )
    ms = (time.perf_counter() - t0) * 1000.0
    if r.returncode != 0:
        raise RuntimeError(f"rustc falló ({src.name}):\n{r.stdout.decode('utf-8','replace')[-800:]}")
    return ms


def ejecutar(exe: Path, timeout: float = 120.0):
    t0 = time.perf_counter()
    r = subprocess.run(
        [str(exe)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=timeout
    )
    pared = (time.perf_counter() - t0) * 1000.0
    txt = r.stdout.decode("utf-8", "replace")
    if r.returncode != 0:
        raise RuntimeError(f"{exe.name} salió {r.returncode}:\n{txt[-500:]}")
    mr = re.search(r"resultado=(-?\d+)", txt)
    mt = re.search(r"tiempo interno=([0-9.]+)", txt)
    if not mr or not mt:
        raise RuntimeError(f"salida inesperada de {exe.name}:\n{txt}")
    return int(mr.group(1)), float(mt.group(1)), pared


def main() -> int:
    ap = argparse.ArgumentParser(description="Forja AOT vs Rust: mismo código, compilación y ejecución")
    ap.add_argument("--compilar-reps", type=int, default=3, help="repeticiones de compilación (mediana)")
    ap.add_argument("--reps", type=int, default=5, help="repeticiones de ejecución (mediana)")
    ap.add_argument("--json", default=str(OUT / "resultado.json"))
    args = ap.parse_args()

    if not FORJA.exists():
        print(f"❌ Falta {FORJA}; compilá con cargo build --release --bin forja", file=sys.stderr)
        return 2
    if not RUSTC:
        print("❌ No se encontró rustc en PATH", file=sys.stderr)
        return 2
    OUT.mkdir(parents=True, exist_ok=True)
    # Configuración con memoización desactivada para que fib sea recursivo real.
    work = Path(tempfile.mkdtemp(prefix="forja_identico_"))
    try:
        origen_cfg = RAIZ / "forja.yaml"
        if origen_cfg.exists():
            cfg = origen_cfg.read_text(encoding="utf-8")
        else:
            cfg = ""
        if re.search(r"(?m)^memoizacion:", cfg):
            cfg = re.sub(r"(?m)^memoizacion:.*$", "memoizacion: falso", cfg)
        else:
            cfg += "\nmemoizacion: falso\n"
        (work / "forja.yaml").write_text(cfg, encoding="utf-8")

        casos = ["pesado", "fib"]
        salida = {"compilar_reps": args.compilar_reps, "reps": args.reps, "casos": {}}
        print(f"Forja: {FORJA}\nRust:  {RUSTC}\ncompilación: mediana de {args.compilar_reps}; ejecución: mediana de {args.reps}\n")
        cache_caliente = work / "rt-cache-caliente"
        print(f"{'caso':8} | {'comp fría F ms':>14} | {'comp cal F ms':>13} | {'comp Rust ms':>12} | {'fría/Rust':>9} | {'cal/Rust':>8} | {'bin F KiB':>9} | {'bin R KiB':>9}")
        print("-" * 105)
        for nombre in casos:
            fsrc = FIX / f"{nombre}.fa"
            rsrc = FIX / f"{nombre}.rs"
            fexe = OUT / f"{nombre}_forja{EXE}"
            rexe = OUT / f"{nombre}_rust{EXE}"

            cache_frio = Path(tempfile.mkdtemp(prefix="forja_rt_frio_", dir=str(work)))
            fcomp_fria = compilar_forja(fsrc, fexe, work, cache_frio)
            fcomp, rcomp = [], []
            for i in range(args.compilar_reps):
                fcomp.append(compilar_forja(fsrc, fexe, work, cache_caliente))
                rcomp.append(compilar_rust(rsrc, rexe))
            fcomp_ms, rcomp_ms = mediana(fcomp), mediana(rcomp)
            fbin = fexe.stat().st_size / 1024.0
            rbin = rexe.stat().st_size / 1024.0

            fj, rj = [], []
            res_f = res_r = None
            for _ in range(args.reps):
                rf, tf, wf = ejecutar(fexe)
                rr, tr, wr = ejecutar(rexe)
                if res_f is None:
                    res_f, res_r = rf, rr
                    if rf != rr:
                        raise RuntimeError(f"resultado distinto en {nombre}: Forja={rf} Rust={rr}")
                if rf != res_f or rr != res_r:
                    raise RuntimeError(f"resultado inestable en {nombre}")
                fj.append((tf, wf))
                rj.append((tr, wr))
            fint, fwall = mediana([x[0] for x in fj]), mediana([x[1] for x in fj])
            rint, rwall = mediana([x[0] for x in rj]), mediana([x[1] for x in rj])
            salida["casos"][nombre] = {
                "resultado": res_f,
                "compilar_forja_fria_ms": fcomp_fria,
                "compilar_forja_caliente_ms": fcomp_ms,
                "compilar_rust_ms": rcomp_ms,
                "compilar_ratio_frio": fcomp_fria / rcomp_ms if rcomp_ms else 0,
                "compilar_ratio_caliente": fcomp_ms / rcomp_ms if rcomp_ms else 0,
                "binario_forja_kib": fbin,
                "binario_rust_kib": rbin,
                "ejecucion_interna_forja_ms": fint,
                "ejecucion_interna_rust_ms": rint,
                "ejecucion_interna_ratio": fint / rint if rint else 0,
                "ejecucion_pared_forja_ms": fwall,
                "ejecucion_pared_rust_ms": rwall,
                "ejecucion_pared_ratio": fwall / rwall if rwall else 0,
            }
            print(f"{nombre:8} | {fcomp_fria:14.1f} | {fcomp_ms:13.1f} | {rcomp_ms:12.1f} | "
                  f"{fcomp_fria/rcomp_ms:8.2f}x | {fcomp_ms/rcomp_ms:7.2f}x | {fbin:9.1f} | {rbin:9.1f}")

        print(f"\n{'caso':8} | {'interno F ms':>12} | {'interno R ms':>12} | {'ratio':>6} | {'pared F ms':>10} | {'pared R ms':>10} | {'ratio':>6} | resultado")
        print("-" * 98)
        for nombre in casos:
            c = salida["casos"][nombre]
            print(f"{nombre:8} | {c['ejecucion_interna_forja_ms']:12.2f} | {c['ejecucion_interna_rust_ms']:12.2f} | "
                  f"{c['ejecucion_interna_ratio']:5.2f}x | {c['ejecucion_pared_forja_ms']:10.2f} | "
                  f"{c['ejecucion_pared_rust_ms']:10.2f} | {c['ejecucion_pared_ratio']:5.2f}x | {c['resultado']}")
        Path(args.json).parent.mkdir(parents=True, exist_ok=True)
        Path(args.json).write_text(json.dumps(salida, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        print(f"\nJSON: {args.json}")
        return 0
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
