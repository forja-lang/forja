#!/usr/bin/env bash
# scripts/probar-web-build.sh — `forja web build` arma un paquete que corre.
#
# Genera la plantilla web con `forja nuevo`, empaqueta con `forja web build` en
# un directorio temporal y arranca el ejecutable del paquete para verificar que
# sirve la página, el CSS y /salud, como haría `ejecutar.sh`.
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

FORJA="${FORJA:-}"
if [ -z "$FORJA" ]; then
    echo "▶ compilando forja-cli y forja-rt…"
    cargo build -q -p forja-cli --bin forja -p forja-rt --bin forja-rt || exit 1
    FORJA="$ROOT/target/debug/forja"
fi
case "$FORJA" in
    /*|[A-Za-z]:[\\/]*) ;;
    *) FORJA="$ROOT/$FORJA" ;;
esac

if ! command -v curl >/dev/null 2>&1; then
    echo "· sin curl: e2e de 'forja web build' salteado"
    exit 0
fi

PUERTO=$(( 21600 + ($$ % 200) ))
TMP="$(mktemp -d)"
APPDIR="$TMP/app"
SALIDA="$TMP/dist"
trap 'if [ -n "${APP_PID:-}" ]; then kill "$APP_PID" 2>/dev/null; sleep 0.3; fi; rm -rf "$TMP"' EXIT

fallo() {
    echo "❌ $1"
    [ -f "$TMP/build.log" ] && tail -n 15 "$TMP/build.log" | sed 's/^/   /'
    [ -f "$TMP/app.log" ] && tail -n 15 "$TMP/app.log" | sed 's/^/   /'
    exit 1
}

echo "▶ generando app web de prueba"
(cd "$ROOT" && FORJA_PLANTILLA=web "$FORJA" nuevo "$APPDIR" > "$TMP/nuevo.log" 2>&1) || fallo "'forja nuevo' falló"

echo "▶ generando paquete en $SALIDA"
(cd "$APPDIR" && "$FORJA" web build "$SALIDA" > "$TMP/build.log" 2>&1) || fallo "'forja web build' falló"

for archivo in main.fa forja.json Dockerfile ejecutar.sh .env.example README.md publico/estilo.css; do
    [ -e "$SALIDA/$archivo" ] || fallo "el paquete no incluye $archivo"
done

BINARIO="$SALIDA/app"
[ -x "$BINARIO" ] || BINARIO="$SALIDA/app.exe"
[ -f "$BINARIO" ] || fallo "el paquete no incluye el ejecutable autónomo (app)"

echo "▶ arrancando el paquete en 127.0.0.1:$PUERTO"
cd "$SALIDA" || exit 1
FORJA_WEB_PUERTO="$PUERTO" "$BINARIO" > "$TMP/app.log" 2>&1 &
APP_PID=$!

for _ in $(seq 1 200); do
    if grep -q "iniciado en http" "$TMP/app.log" 2>/dev/null; then
        break
    fi
    if ! kill -0 "$APP_PID" 2>/dev/null; then
        fallo "el paquete no arrancó"
    fi
    sleep 0.1
done
grep -q "iniciado en http" "$TMP/app.log" 2>/dev/null || fallo "el paquete no llegó a escuchar"

BASE="http://127.0.0.1:$PUERTO"
pagina="$(curl -s "$BASE/")"
echo "$pagina" | grep -q "<h1>Hola desde" || fallo "la página no se renderizó"
echo "$pagina" | grep -q "<li>editar main.fa</li>" || fallo "el bucle de la plantilla no se renderizó"

mime="$(curl -s -D - -o /dev/null "$BASE/publico/estilo.css" | tr -d '\r' | grep -i '^content-type:' | head -n 1)"
echo "$mime" | grep -qi 'text/css' || fallo "el CSS no se sirve como text/css ($mime)"

curl -s "$BASE/salud" | grep -q '"estado":"ok"' || fallo "/salud no responde ok"

echo "   paquete con ejecutable autónomo + fuentes + estáticos + Dockerfile"
echo "   GET / con SSR y bucle · CSS text/css · /salud ok"
echo "✅ forja web build OK"
