#!/usr/bin/env bash
# scripts/probar-ui-x11.sh — ventana X11 real con entrada de ratón (Xvfb+xdotool).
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
if ! command -v Xvfb >/dev/null 2>&1 || ! command -v xdotool >/dev/null 2>&1; then
    echo "⚠️  Xvfb/xdotool no disponibles: se omite la prueba de ventana X11"
    exit 0
fi
TMP="$(mktemp -d)"
XVFB_PID=""
APP_PID=""
cleanup() {
    [ -n "$APP_PID" ] && kill "$APP_PID" 2>/dev/null || true
    [ -n "$XVFB_PID" ] && kill "$XVFB_PID" 2>/dev/null || true
    rm -rf "$TMP"
}
trap cleanup EXIT

cat > "$TMP/ui.fa" <<'FORJA_UI_EOF'
importar "std/ui"
funcion main() {
    si (!ui.iniciar("Forja X11 Test", 420, 320)) {
        escribir("ERROR")
        retornar
    }
    variable listo = falso
    mientras (ui.abierta() && !listo) {
        ui.cuadro()
        ui.titulo_ventana("Forja X11 Test")
        ui.etiqueta("probando X11")
        si (ui.boton_clic("Probar X11")) {
            escribir("click-x11")
            listo = verdadero
        }
        ui.fin_cuadro()
    }
    ui.cerrar()
}
main()
FORJA_UI_EOF

"$FORJA" aot "$TMP/ui.fa" "$TMP/ui.exe" >/dev/null
DISPLAY_NUM=":$(( 90 + ($$ % 20) ))"
Xvfb "$DISPLAY_NUM" -screen 0 800x600x24 >/dev/null 2>&1 &
XVFB_PID=$!
sleep 0.6
OUT="$TMP/salida.txt"
DISPLAY="$DISPLAY_NUM" timeout 20 "$TMP/ui.exe" > "$OUT" 2>&1 &
APP_PID=$!
WID=""
for _ in $(seq 1 40); do
    WID=$(DISPLAY="$DISPLAY_NUM" xdotool search --onlyvisible --name "Forja X11 Test" 2>/dev/null | head -1 || true)
    [ -n "$WID" ] && break
    sleep 0.1
done
if [ -z "$WID" ]; then
    echo "❌ no se abrió la ventana X11"
    cat "$OUT" || true
    exit 1
fi
got=0
for y in 30 55 80 105 135 170 205 240; do
    for x in 25 60 100 140 180 230 280 330; do
        DISPLAY="$DISPLAY_NUM" xdotool mousemove --window "$WID" "$x" "$y" click 1 >/dev/null 2>&1 || true
        sleep 0.04
        if grep -q "click-x11" "$OUT" 2>/dev/null; then
            got=1
            break 2
        fi
    done
done
wait "$APP_PID" || true
APP_PID=""
if [ "$got" = 1 ] && grep -q "click-x11" "$OUT"; then
    echo "✅ ventana X11 real: clic entregado y manejado"
else
    echo "❌ no llegó el clic por X11"
    cat "$OUT" || true
    exit 1
fi
