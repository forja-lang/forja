#!/usr/bin/env bash
# scripts/bench-competencias.sh
#
# Mide los 10 programas de `benches/competencias/` en Forja nativo (`forja aot`)
# y en Rust (`rustc -O`): tiempo interno, RSS pico y tamaño de binario; imprime
# la tabla de ratios y compara con `benches/competencias/baseline.json`.
#
# Uso:
#   scripts/bench-competencias.sh                 # mide y compara con la baseline
#   scripts/bench-competencias.sh --update        # regenera la baseline
#   REPETICIONES=5 scripts/bench-competencias.sh  # corridas por caso (default 5)
#
# Sale con error si un caso no compila o si un ratio empeora más del 2,5x
# respecto de `benches/competencias/baseline.json`.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PYTHON="${PYTHON:-python3}"
command -v "$PYTHON" >/dev/null 2>&1 || PYTHON=python
exec "$PYTHON" "$ROOT/scripts/bench-competencias.py" "$@"
