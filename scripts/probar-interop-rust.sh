#!/usr/bin/env bash
# scripts/probar-interop-rust.sh — consumo de una cdylib Rust desde Forja.
#
# Compila una librería Rust con ABI C (sumar/multiplicar/saludar), la carga
# con `importar externa` y llama sus símbolos desde `std/ffi` tanto en la VM
# como en AOT nativo. Falla si las salidas difieren o no coinciden.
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
RUSTC="${RUSTC:-rustc}"
if ! command -v "$RUSTC" >/dev/null 2>&1; then
    echo "⚠️  rustc no disponible: se omite la prueba de interop Rust"
    exit 0
fi
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

cat > "$TMP/lib.rs" <<'RS'
use std::ffi::{CStr, CString};
use std::os::raw::c_char;

#[no_mangle]
pub extern "C" fn sumar(a: i64, b: i64) -> i64 { a + b }

#[no_mangle]
pub extern "C" fn multiplicar(a: i64, b: i64, c: i64) -> i64 { a * b * c }

#[no_mangle]
pub extern "C" fn saludar(nombre: *const c_char) -> *mut c_char {
    let n = unsafe { CStr::from_ptr(nombre) }.to_string_lossy();
    CString::new(format!("hola {}", n)).unwrap().into_raw()
}
RS

case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*) LIB="$TMP/forja_interop.dll" ;;
    Darwin) LIB="$TMP/libforja_interop.dylib" ;;
    *) LIB="$TMP/libforja_interop.so" ;;
esac
"$RUSTC" --crate-type cdylib -O "$TMP/lib.rs" -o "$LIB"
LIB_FORJA="$LIB"
if command -v cygpath >/dev/null 2>&1; then LIB_FORJA="$(cygpath -m "$LIB")"; fi
echo "✅ cdylib Rust: $LIB_FORJA"

cat > "$TMP/main.fa" <<FORJA_EOF
importar externa "$LIB_FORJA"
importar "std/ffi"
importar "std/resultado"

funcion main() {
    variable ruta = "$LIB_FORJA"
    escribir("cargada=" + a_texto(ffi.esta_cargada(ruta)))
    variable f_sumar = resultado.desenvolver(ffi.obtener_funcion(ruta, "sumar"))
    variable r1 = resultado.desenvolver(ffi.llamar_entero(f_sumar, [20, 22]))
    escribir("sumar=" + a_texto(r1))
    variable f_mul = resultado.desenvolver(ffi.obtener_funcion(ruta, "multiplicar"))
    variable r2 = resultado.desenvolver(ffi.llamar_entero(f_mul, [2, 3, 4]))
    escribir("multiplicar=" + a_texto(r2))
    variable f_sal = resultado.desenvolver(ffi.obtener_funcion(ruta, "saludar"))
    variable r3 = resultado.desenvolver(ffi.llamar_texto(f_sal, ["Forja"]))
    escribir("saludar=" + a_texto(r3))
    variable malo = ffi.obtener_funcion(ruta, "no_existe")
    escribir("simbolo_invalido=" + a_texto(resultado.es_error(malo)))
}
main()
FORJA_EOF

cat > "$TMP/esperado.txt" <<'OUT_EOF'
cargada=verdadero
sumar=42
multiplicar=24
saludar=hola Forja
simbolo_invalido=verdadero
OUT_EOF

echo "== VM =="
"$FORJA" ejecutar "$TMP/main.fa" | tr -d '\r' > "$TMP/vm.out"
echo "== AOT =="
"$FORJA" aot "$TMP/main.fa" "$TMP/main.exe" >/dev/null
"$TMP/main.exe" | tr -d '\r' > "$TMP/aot.out"

ok=1
for lado in vm aot; do
    if ! diff -u "$TMP/esperado.txt" "$TMP/$lado.out" > "$TMP/$lado.diff"; then
        echo "❌ interop Rust ($lado) difiere:"
        cat "$TMP/$lado.diff"
        ok=0
    fi
done

echo "== importar externa + funcion externa (directo) =="
cat > "$TMP/direct.fa" <<FORJA_DIRECT_EOF
importar externa "$LIB_FORJA"
funcion externa sumar(a: Entero, b: Entero) -> Entero;
funcion externa multiplicar(a: Entero, b: Entero, c: Entero) -> Entero;
funcion externa saludar(nombre: Texto) -> Texto;

escribir("sumar=" + a_texto(sumar(20, 22)))
escribir("multiplicar=" + a_texto(multiplicar(2, 3, 4)))
escribir("saludar=" + saludar("Forja"))
FORJA_DIRECT_EOF
cat > "$TMP/esperado_direct.txt" <<'OUT_DIRECT_EOF'
sumar=42
multiplicar=24
saludar=hola Forja
OUT_DIRECT_EOF
"$FORJA" ejecutar "$TMP/direct.fa" | tr -d '\r' > "$TMP/direct_vm.out"
"$FORJA" aot "$TMP/direct.fa" "$TMP/direct.exe" >/dev/null
"$TMP/direct.exe" | tr -d '\r' > "$TMP/direct_aot.out"
for lado in vm aot; do
    if ! diff -u "$TMP/esperado_direct.txt" "$TMP/direct_$lado.out" > "$TMP/direct_$lado.diff"; then
        echo "❌ funcion externa directa ($lado) difiere:"
        cat "$TMP/direct_$lado.diff"
        ok=0
    fi
done

if [ "$ok" = 1 ]; then
    echo "✅ interop Rust cdylib (std/ffi + funcion externa): VM y AOT coinciden"
else
    exit 1
fi
