#!/usr/bin/env bash
# scripts/probar-contratos.sh — puerta de contratos antes de publicar.
#
# Ejecuta:
#   1. Toda la suite Forja de `pruebas/contratos/` (tests @test o casos con
#      postcondiciones `asegura` que fallan si el resultado no es el esperado).
#   2. `forja contratos` (verificador simbólico/aleatorio) sobre cada archivo.
#   3. Un archivo que DEBE violar su postcondición para comprobar que el chequeo
#      de contratos está activo y no es decorativo.
#   4. Los ejemplos con @test del corpus (`ejemplos/`).
#
# Uso: bash scripts/probar-contratos.sh
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

FORJA="${FORJA:-}"
if [ -z "$FORJA" ]; then
    cargo build -q -p forja-cli --bin forja || exit 1
    FORJA="target/debug/forja"
fi
case "$FORJA" in
    /*) ;;
    *) FORJA="$PWD/$FORJA" ;;
esac

fallos=0
total=0

echo "==> suite de contratos Forja"
for archivo in pruebas/contratos/*.fa; do
    nombre="$(basename "$archivo" .fa)"
    case "$nombre" in
        ayuda_modulo|*_debe_fallar*) continue ;;
    esac
    total=$((total + 1))
    if grep -q '^@test' "$archivo"; then
        salida="$("$FORJA" test "$archivo" 2>&1)"
    else
        salida="$("$FORJA" ejecutar "$archivo" 2>&1)"
    fi
    estado=$?
    if [ $estado -ne 0 ]; then
        fallos=$((fallos + 1))
        echo "❌ $nombre (exit $estado)"
        echo "$salida" | sed 's/^/   /'
    else
        echo "✅ $nombre"
    fi

    # Verificador de contratos (simbólico + aleatorio) sobre el mismo archivo.
    verificacion="$("$FORJA" contratos "$archivo" 2>&1)"
    if [ $? -ne 0 ]; then
        fallos=$((fallos + 1))
        echo "❌ $nombre [forja contratos]"
        echo "$verificacion" | sed 's/^/   /'
    fi
done

if [ $total -eq 0 ]; then
    echo "❌ no se encontraron archivos en pruebas/contratos/"
    exit 2
fi

echo "==> los casos negativos deben fallar"
for archivo in pruebas/contratos/*_debe_fallar*.fa; do
    nombre="$(basename "$archivo" .fa)"
    salida="$("$FORJA" ejecutar "$archivo" 2>&1)"
    estado=$?
    if [ $estado -eq 0 ] || [ -z "$salida" ]; then
        fallos=$((fallos + 1))
        echo "❌ $nombre no fue detectado (exit $estado)"
        echo "$salida" | sed 's/^/   /'
    elif [ "$nombre" = "07_contrato_debe_fallar" ] && ! echo "$salida" | grep -q "contrato violado"; then
        fallos=$((fallos + 1))
        echo "❌ $nombre no informó contrato violado"
        echo "$salida" | sed 's/^/   /'
    else
        echo "✅ $nombre detectado"
    fi
done

echo "==> ejemplos con @test"
for archivo in ejemplos/stdlib/711_prueba.fa ejemplos/avanzado/73_atributos.fa ejemplos/avanzado/125_atributos_personalizados.fa; do
    total=$((total + 1))
    salida="$("$FORJA" test "$archivo" 2>&1)"
    estado=$?
    if [ $estado -ne 0 ]; then
        fallos=$((fallos + 1))
        echo "❌ $archivo (exit $estado)"
        echo "$salida" | sed 's/^/   /'
    else
        echo "✅ $(basename "$archivo")"
    fi
done

# Ejemplos sin golden (entrada simulada, GUI headless, red offline, etc.):
# cada uno lleva su `asegurar_salida("...")` y debe ejecutarse sin fallar.
echo "==> ejemplos sin golden (contratos propios)"
cargo build -q -p forja-gui-rt --bin forja-rt-gui 2>/dev/null || true
for archivo in $(find ejemplos -name '*.fa' | sort); do
    stem="$(basename "$archivo" .fa)"
    if [ -f "tests/golden/$stem.out" ]; then
        continue
    fi
    total=$((total + 1))
    if [ "$(dirname "$archivo")" = "ejemplos/tareas" ]; then
        # App con módulos locales (`db`, `m3`): se ejecuta desde su carpeta.
        salida="$(cd "$(dirname "$archivo")" && FORJA_UI_HEADLESS=1 FORJA_UI_FRAMES=1 "$FORJA" ejecutar "$(basename "$archivo")" 2>&1; rm -f forja.yaml)"
    else
        salida="$(FORJA_UI_HEADLESS=1 FORJA_UI_FRAMES=1 "$FORJA" ejecutar "$archivo" 2>&1)"
    fi
    estado=$?
    if [ $estado -ne 0 ]; then
        fallos=$((fallos + 1))
        echo "❌ $archivo (exit $estado)"
        echo "$salida" | sed 's/^/   /'
    fi
done
rm -f demo.xhb demo.xhb.json
if [ $fallos -eq 0 ]; then echo "✅ ejemplos sin golden ejecutados con sus contratos"; fi

echo
if [ $fallos -gt 0 ]; then
    echo "Fallaron $fallos verificaciones de contratos"
    exit 1
fi
echo "Todos los contratos Forja pasaron ($total archivos)"
