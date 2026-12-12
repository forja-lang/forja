#!/usr/bin/env bash
# scripts/version.sh — imprime la versión de Forja.
#
# Única lectura de la fuente de verdad: `[workspace.package] version` del
# `Cargo.toml` de la raíz. Lo usan los workflows y los scripts que necesitan la
# versión (cd.yml, build-aar.sh, update-homebrew.sh, bump-version.sh) para no
# copiarla a mano en ningún otro archivo.
#
#   bash scripts/version.sh        # 0.11.0
#   bash scripts/version.sh --tag  # v0.11.0
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

VERSION=$(awk -F'"' '
    /^\[workspace\.package\]/ { en_seccion = 1; next }
    /^\[/ { en_seccion = 0 }
    en_seccion && /^version *=/ { print $2; exit }
' "$ROOT/Cargo.toml")

if [ -z "${VERSION}" ]; then
    echo "❌ No se pudo leer [workspace.package] version de $ROOT/Cargo.toml" >&2
    exit 1
fi

case "${1:-}" in
    --tag) echo "v$VERSION" ;;
    "")    echo "$VERSION" ;;
    *)
        echo "Uso: $0 [--tag]" >&2
        exit 1
        ;;
esac
