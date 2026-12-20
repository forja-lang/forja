# Benchmarks de Forja

`benches/` es la ubicación canónica del repo:

- `perf_regresion.rs` — puerta de CI; ratios normalizados contra calibración,
  comparados con `baseline.json` por `scripts/check-perf-regression.sh`.
- `compilar_vm.rs` — benchmarks absolutos con `criterion`:
  `cargo bench --bench compilar-vm`.

Regla nueva: cualquier benchmark propio va en `benches/` y usa
`harness = false`.

## fib(42) ASM vs Rust

```bash
python scripts/bench-fib-asm.py --runs 5
```

Compila una vez, ejecuta binarios y reporta mediana. Baseline en
`benches/fib-asm-baseline.json`.

## AOT nativo

```bash
python scripts/bench-aot.py --runs 5
```

Compila con LLVM + clang, ejecuta binarios y reporta mediana. Baseline en
`benches/aot-baseline.json`.

La memoización se controla con `memoizacion: verdadero|falso` en `forja.yaml`
(por defecto `verdadero`).

## Perfil de producto (AOT, JSON, UI, HTTP)

```bash
python scripts/bench-producto.py                 # tabla + target/bench-producto/producto.json
RUSTUP_TOOLCHAIN=1.100.0 python scripts/bench-producto.py --update   # baseline
```

Mide compilación AOT vs `rustc`, tamaño de binario, arranque y RSS, JSON
(serializar+parsear), latencia de cuadros de `std/ui` headless y p50/p95/req/s
de un servidor HTTP AOT real. `perf-regression.yml` lo corre en CI y publica el
JSON como artefacto `perfil-producto`.

## Mismo código: Forja AOT vs Rust

```bash
python scripts/bench-identico.py --compilar-reps 3 --reps 5
```

Fixtures en `benches/identico/` (`pesado.fa/.rs`: 80M iteraciones con módulo;
`fib.fa/.rs`: Fibonacci recursivo `fib(40)` sin memoización). Mide compilación en frío y en caliente (`forja aot`, con caché de runtime, vs
`rustc -O`), binario, ejecución interna y pared, y verifica que el resultado sea
idéntico. El script desactiva `memoizacion` para medir la recursión cruda; con
el default (`memoizacion: verdadero`) `fib` de Forja se memoiza.
