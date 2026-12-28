#!/usr/bin/env bash
# Compila forja-gui-rt (cdylib) para Android.
# Uso: bash scripts/build-android.sh [all|<triple>] [profile]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
source scripts/toolchain-android.sh

TARGET="${1:-all}"
PROFILE="${2:-release}"
TARGETS=(aarch64-linux-android x86_64-linux-android armv7-linux-androideabi i686-linux-android)
[ "$TARGET" = "all" ] || TARGETS=("$TARGET")

# Perfil de tamaño para Android (si existe en Cargo.toml).
if grep -q '^\[profile\.dist-android\]' Cargo.toml; then
    PROFILE_ARGS=(--profile dist-android); OUT_DIR=dist-android
elif [ "$PROFILE" = "dev" ] || [ "$PROFILE" = "debug" ]; then
    PROFILE_ARGS=(); OUT_DIR=debug
elif [ "$PROFILE" = "release" ]; then
    PROFILE_ARGS=(--release); OUT_DIR=release
else
    PROFILE_ARGS=(--profile "$PROFILE"); OUT_DIR="$PROFILE"
fi

installed="$(rustup target list --installed 2>/dev/null || true)"
for t in "${TARGETS[@]}"; do
    if ! echo "$installed" | grep -qx "$t"; then
        echo "▶ instalando target Rust $t…"
        rustup target add "$t"
    fi
done

mkdir -p dist/android
for t in "${TARGETS[@]}"; do
    case "$t" in
        aarch64-linux-android) abi=arm64-v8a ;;
        x86_64-linux-android) abi=x86_64 ;;
        armv7-linux-androideabi) abi=armeabi-v7a ;;
        i686-linux-android) abi=x86 ;;
        *) echo "❌ target no soportado: $t" >&2; exit 1 ;;
    esac
    echo "▶ forja-gui-rt → $t ($abi)"
    cargo build -p forja-gui-rt --no-default-features --target "$t" "${PROFILE_ARGS[@]}" --locked
    salida="target/$t/$OUT_DIR/libforja_gui_rt.so"
    [ -f "$salida" ] || { echo "❌ no se generó $salida" >&2; exit 1; }
    mkdir -p "dist/android/$abi"
    cp "$salida" "dist/android/$abi/libforja_gui_rt.so"
    echo "  → dist/android/$abi/libforja_gui_rt.so"
done
echo "✅ librerías Android en dist/android/"
