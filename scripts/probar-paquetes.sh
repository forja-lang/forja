#!/usr/bin/env bash
# scripts/probar-paquetes.sh — registro local, publicación, caché y forja.lock.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
FORJA="${FORJA:-$ROOT/target/release/forja}"
[ -x "$FORJA" ] || FORJA="$ROOT/target/release/forja.exe"
if [ ! -x "$FORJA" ]; then
    echo "▶ compilando forja-cli release…"
    cargo build -q --release -p forja-cli
    FORJA="$ROOT/target/release/forja"
    [ -x "$FORJA" ] || FORJA="$ROOT/target/release/forja.exe"
fi
if [ -x "$FORJA" ]; then
    FORJA="$(cd "$(dirname "$FORJA")" && pwd)/$(basename "$FORJA")"
fi
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
export HOME="$TMP/home"
export USERPROFILE="$TMP/home"
mkdir -p "$HOME"
export FORJA_SIGNING_KEY="clave-prueba-paquetes"

LIB="$TMP/lib"
mkdir -p "$LIB"
cat > "$LIB/forja.json" <<'JSON'
{
  "nombre": "mate",
  "version": "1.0.0",
  "autor": "prueba",
  "descripcion": "librería de prueba",
  "entrada": "mate.fa",
  "dependencias": {}
}
JSON
cat > "$LIB/mate.fa" <<'FA'
funcion cebar() -> Texto {
    retornar "mate listo"
}
FA

( cd "$LIB" && "$FORJA" publish > "$TMP/publish.log" )
grep -q "mate@1.0.0" "$TMP/publish.log" || { echo "❌ publish no publicó mate@1.0.0"; cat "$TMP/publish.log"; exit 1; }
[ -f "$HOME/.forja/registry/index.json" ] || { echo "❌ no se creó index.json en el registry local"; exit 1; }

APP="$TMP/app"
mkdir -p "$APP"
cat > "$APP/forja.json" <<'JSON'
{
  "nombre": "app",
  "version": "0.1.0",
  "entrada": "main.fa",
  "dependencias": { "mate": "1.0.0" }
}
JSON
cat > "$APP/main.fa" <<'FA'
importar "mate"
escribir(cebar())
FA

( cd "$APP" && "$FORJA" install > "$TMP/install1.log" )
[ -f "$APP/forja.lock" ] || { echo "❌ no se generó forja.lock"; cat "$TMP/install1.log"; exit 1; }
grep -q '"mate"' "$APP/forja.lock" || { echo "❌ forja.lock no tiene mate"; cat "$APP/forja.lock"; exit 1; }
grep -q '1.0.0' "$APP/forja.lock" || { echo "❌ forja.lock no fija 1.0.0"; cat "$APP/forja.lock"; exit 1; }
grep -q '"sha256": "[0-9a-f]\{64\}"' "$APP/forja.lock" || { echo "❌ forja.lock sin sha256"; cat "$APP/forja.lock"; exit 1; }
[ -d "$HOME/.forja/paquetes/mate/1.0.0" ] || { echo "❌ no quedó en la caché global"; exit 1; }

# Segunda instalación: usa caché y respeta el lock.
( cd "$APP" && FORJA_LOCKED=1 "$FORJA" install > "$TMP/install2.log" )
grep -q "mate@1.0.0" "$TMP/install2.log" || { echo "❌ no usó la versión fijada"; cat "$TMP/install2.log"; exit 1; }

# --locked sin lock debe fallar.
rm "$APP/forja.lock"
if ( cd "$APP" && FORJA_LOCKED=1 "$FORJA" install >/dev/null 2>&1 ); then
    echo "❌ FORJA_LOCKED sin forja.lock debió fallar"
    exit 1
fi

# El paquete importado se ejecuta desde la caché.
( cd "$APP" && "$FORJA" ejecutar main.fa > "$TMP/run.log" )
grep -q "mate listo" "$TMP/run.log" || { echo "❌ no se pudo importar el paquete instalado"; cat "$TMP/run.log"; exit 1; }

echo "✅ paquetes: publish + install + caché + forja.lock + FORJA_LOCKED OK"
