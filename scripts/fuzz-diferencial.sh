#!/usr/bin/env bash
# Diferencial aleatorio VM/AST/IR (y AOT si hay clang): pensado para CI nocturno.
# Uso: scripts/fuzz-diferencial.sh [segundos] [casos]
# Semilla variable por defecto; pasá FORJA_DIFERENCIAL_SEMILLA para reproducir.
set -euo pipefail
segundos="${1:-60}"
casos="${2:-500}"
semilla="${FORJA_DIFERENCIAL_SEMILLA:-$(date +%s)}"
inicio=$(date +%s)
while :; do
  FORJA_DIFERENCIAL_SEMILLA="$semilla" \
  FORJA_DIFERENCIAL_CASOS="$casos" \
  FORJA_DIFERENCIAL_AOT=1 \
    cargo test --test diferencial_aleatorio -- --nocapture
  ahora=$(date +%s)
  if [ $((ahora - inicio)) -ge "$segundos" ]; then
    break
  fi
  semilla=$((semilla + 1))
done
