#!/usr/bin/env bash
# Detecta el Android NDK y exporta los linker/CC de Cargo para los 4 ABIs.
# Uso: source scripts/toolchain-android.sh
set -euo pipefail

_norm() {
    if command -v cygpath >/dev/null 2>&1; then
        cygpath -m "$1"
    else
        printf '%s' "$1" | tr '\\' '/'
    fi
}

_detect_ndk() {
    local cand
    for cand in "${ANDROID_NDK_HOME:-}" "${ANDROID_NDK_ROOT:-}"; do
        [ -n "$cand" ] || continue
        cand="$(_norm "$cand")"
        [ -d "$cand" ] && { echo "$cand"; return 0; }
    done
    local bases=()
    [ -n "${ANDROID_HOME:-}" ] && bases+=("$(_norm "$ANDROID_HOME")/ndk")
    [ -n "${ANDROID_SDK_ROOT:-}" ] && bases+=("$(_norm "$ANDROID_SDK_ROOT")/ndk")
    [ -n "${LOCALAPPDATA:-}" ] && bases+=("$(_norm "$LOCALAPPDATA")/Android/Sdk/ndk")
    [ -n "${HOME:-}" ] && bases+=("$HOME/Android/Sdk/ndk" "$HOME/Library/Android/Sdk/ndk")
    for base in "${bases[@]}"; do
        [ -d "$base" ] || continue
        local highest="" d
        for d in "$base"/*/; do
            [ -d "$d" ] || continue
            local name
            name="$(basename "$d")"
            case "$name" in
                [0-9]*|android-ndk-*) ;;
                *) continue ;;
            esac
            if [ -z "$highest" ] || [ "$(printf '%s\n%s\n' "$highest" "$name" | sort -V | tail -1)" = "$name" ]; then
                highest="$name"
            fi
        done
        [ -n "$highest" ] && { echo "$base/$highest"; return 0; }
    done
    return 1
}

_ndk="$(_detect_ndk)" || {
    echo "ERROR: Android NDK no encontrado (definí ANDROID_NDK_HOME)" >&2
    return 1 2>/dev/null || exit 1
}
case "$(uname -s)" in
    Linux) _host=linux-x86_64 ;;
    Darwin) _host=darwin-x86_64 ;;
    CYGWIN*|MINGW*|MSYS*) _host=windows-x86_64 ;;
    *) echo "ERROR: host no soportado: $(uname -s)" >&2; return 1 2>/dev/null || exit 1 ;;
esac
_bin="$_ndk/toolchains/llvm/prebuilt/$_host/bin"
_ext=""
if [ -f "$_bin/aarch64-linux-android23-clang.cmd" ]; then _ext=".cmd"; fi
export ANDROID_NDK_HOME="$_ndk"
export PATH="$_bin:$PATH"

_export_target() {
    local triple="$1" ccname="$2" envupper="$3"
    local clang="$_bin/${ccname}${_ext}"
    if [ ! -f "$clang" ] && [ ! -x "$clang" ]; then
        echo "ERROR: falta el compilador $clang" >&2
        return 1
    fi
    local ar="$_bin/llvm-ar"
    [ -f "$ar.exe" ] && ar="$ar.exe"
    local ranlib="$_bin/llvm-ranlib"
    [ -f "$ranlib.exe" ] && ranlib="$ranlib.exe"
    export "CC_${triple//-/_}=$clang"
    export "AR_${triple//-/_}=$ar"
    export "RANLIB_${triple//-/_}=$ranlib"
    export "CARGO_TARGET_${envupper}_LINKER=$clang"
    export "CARGO_TARGET_${envupper}_RUSTFLAGS=-C link-arg=-Wl,--no-undefined"
}

_export_target aarch64-linux-android aarch64-linux-android23-clang AARCH64_LINUX_ANDROID
_export_target x86_64-linux-android x86_64-linux-android23-clang X86_64_LINUX_ANDROID
_export_target armv7-linux-androideabi armv7a-linux-androideabi23-clang ARMV7_LINUX_ANDROIDEABI
_export_target i686-linux-android i686-linux-android23-clang I686_LINUX_ANDROID

echo "Android NDK: $_ndk ($_host)"
