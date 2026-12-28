#!/usr/bin/env bash
# Empaqueta forja-gui-rt como AAR (NativeActivity + libs Android + ForjaPuente).
# Uso:
#   bash scripts/build-aar.sh                 # compila 4 ABIs y empaqueta
#   bash scripts/build-aar.sh --package-only  # reempaqueta dist/android/
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

PACKAGE_ONLY=0
if [ "${1:-}" = "--package-only" ]; then PACKAGE_ONLY=1; fi
if [ "$PACKAGE_ONLY" -eq 0 ]; then
    bash scripts/build-android.sh
fi

VERSION="$(bash scripts/version.sh)"
OUT="dist/forja-gui-rt-${VERSION}.aar"
MANIFEST="library/gui-rt/android/aar-AndroidManifest.xml"
JAVA_DIR="library/gui-rt/android/app/src/main/java"
[ -f "$MANIFEST" ] || { echo "❌ falta $MANIFEST" >&2; exit 1; }
[ -d "$JAVA_DIR" ] || { echo "❌ falta $JAVA_DIR" >&2; exit 1; }
for abi in arm64-v8a armeabi-v7a x86_64 x86; do
    [ -f "dist/android/$abi/libforja_gui_rt.so" ] || {
        echo "❌ falta dist/android/$abi/libforja_gui_rt.so" >&2; exit 1; }
done
command -v javac >/dev/null 2>&1 || { echo "❌ falta javac (JDK) para compilar ForjaPuente.java" >&2; exit 1; }
ANDROID_JAR="${ANDROID_JAR:-}"
if [ -z "$ANDROID_JAR" ]; then
    _sdk=""
    for cand in "${ANDROID_HOME:-}" "${ANDROID_SDK_ROOT:-}"; do
        [ -n "$cand" ] && [ -d "$cand/platforms" ] && { _sdk="$cand"; break; }
    done
    if [ -z "$_sdk" ] && command -v cygpath >/dev/null 2>&1 && [ -n "${LOCALAPPDATA:-}" ]; then
        _sdk="$(cygpath -m "$LOCALAPPDATA")/Android/Sdk"
    fi
    for cand in "/usr/local/lib/android/sdk" "$HOME/Android/Sdk" "$HOME/Library/Android/Sdk"; do
        if [ -z "$_sdk" ] && [ -d "$cand/platforms" ]; then _sdk="$cand"; fi
    done
    [ -n "$_sdk" ] || { echo "❌ no se encontró Android SDK (definí ANDROID_HOME)" >&2; exit 1; }
    for d in "$_sdk/platforms"/*/; do
        [ -f "${d}android.jar" ] && ANDROID_JAR="${d}android.jar"
    done
fi
[ -f "$ANDROID_JAR" ] || { echo "❌ no se encontró android.jar (ANDROID_JAR=$ANDROID_JAR)" >&2; exit 1; }

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
mkdir -p "$TMP/classes"
find "$JAVA_DIR" -name '*.java' | sort > "$TMP/fuentes.txt"
javac -source 8 -target 8 -Xlint:-options -classpath "$ANDROID_JAR" -d "$TMP/classes" @"$TMP/fuentes.txt"
jar cf "$TMP/classes.jar" -C "$TMP/classes" .
mkdir -p dist
python3 - "$MANIFEST" "$TMP/classes.jar" "$OUT" "$VERSION" <<'PY'
import sys, zipfile
manifest, classes_jar, out, version = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    z.write(manifest, "AndroidManifest.xml")
    z.writestr("R.txt", "")
    z.write(classes_jar, "classes.jar")
    for abi in ("arm64-v8a", "armeabi-v7a", "x86_64", "x86"):
        z.write(f"dist/android/{abi}/libforja_gui_rt.so", f"jni/{abi}/libforja_gui_rt.so")
    z.writestr("META-INF/forja-version.txt", version + "\n")
PY
echo "✅ AAR: $OUT"
