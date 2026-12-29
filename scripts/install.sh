#!/bin/sh
# ─────────────────────────────────────────────────────────────────────────────
# Bootstrap mínimo del instalador nativo de Forja (Linux).
#
# Baja `forja-setup-<plataforma>` de la release, verifica su SHA-256 y su firma
# cosign (si está instalado) y lo ejecuta. El asistente interactivo (colores,
# elección de componentes y barra de progreso estilo pip) vive en el binario
# nativo `forja-instalador`.
#
# Uso:
#   curl -fsSL https://raw.githubusercontent.com/forja-lang/forja/main/scripts/install.sh | sh
#   sh install.sh --version v0.10.3 --prefix "$HOME/.forja" --bin-dir "$HOME/.local/bin"
#
# Variables de entorno equivalentes: FORJA_VERSION, FORJA_PREFIX, FORJA_BIN_DIR.
# ─────────────────────────────────────────────────────────────────────────────
set -eu

if [ -t 1 ]; then
    VERDE='\033[32m'; AMARILLO='\033[33m'; ROJO='\033[31m'; GRIS='\033[90m'; RESET='\033[0m'
else
    VERDE=''; AMARILLO=''; ROJO=''; GRIS=''; RESET=''
fi
ok()    { printf '  %b[OK]%b %s\n' "$VERDE" "$RESET" "$1"; }
aviso() { printf '  %b[AVISO]%b %s\n' "$AMARILLO" "$RESET" "$1"; }
info()  { printf '  %b[INFO]%b %s\n' "$GRIS" "$RESET" "$1"; }
error() { printf '%b[ERROR]%b %s\n' "$ROJO" "$RESET" "$1" >&2; }

REPO="${FORJA_REPO:-forja-lang/forja}"
VERSION="${FORJA_VERSION:-latest}"
PREFIX="${FORJA_PREFIX:-}"
BIN_DIR="${FORJA_BIN_DIR:-}"

usage() {
    cat <<EOF
Instalador de Forja

Opciones:
  --version <vX.Y.Z|latest>  Versión a instalar (por defecto: latest)
  --prefix <dir>            Directorio de instalación (por defecto: \$HOME/.forja)
  --bin-dir <dir>           Directorio de enlaces (por defecto: \$HOME/.local/bin)
  -h, --help                Muestra esta ayuda
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --version) VERSION="$2"; shift 2 ;;
        --prefix)  PREFIX="$2";  shift 2 ;;
        --bin-dir) BIN_DIR="$2"; shift 2 ;;
        -h|--help) usage; exit 0 ;;
        *) error "Opción desconocida: $1"; usage; exit 1 ;;
    esac
done

need() {
    if ! command -v "$1" >/dev/null 2>&1; then
        error "Falta el comando '$1'. Instalalo y volvé a intentar."
        exit 1
    fi
}
need curl
need uname

OS=$(uname -s)
ARCH=$(uname -m)
case "$OS" in
    Linux)  PLAT="linux" ;;
    Darwin) error "No hay release para macOS."; exit 1 ;;
    *) error "SO no soportado: $OS. En Windows usá: irm https://raw.githubusercontent.com/forja-lang/forja/main/scripts/install.ps1 | iex"; exit 1 ;;
esac
case "$ARCH" in
    x86_64|amd64)   A="x64" ;;
    arm64|aarch64)  A="arm64" ;;
    *) error "Arquitectura no soportada: $ARCH"; exit 1 ;;
esac
NAME="${PLAT}-${A}"
SETUP="forja-setup-${NAME}"

if [ "$VERSION" = "latest" ]; then
    TAG=$(curl -fsSL "https://api.github.com/repos/$REPO/releases/latest" \
        | grep -o '"tag_name": *"[^"]*"' | head -1 \
        | sed 's/.*"tag_name": *"//; s/"//')
    [ -n "$TAG" ] || { error "No se pudo determinar la última versión en GitHub."; exit 1; }
else
    TAG="$VERSION"
    case "$TAG" in v*) ;; *) TAG="v$TAG" ;; esac
fi
BASE="https://github.com/$REPO/releases/download/$TAG"

TMP=$(mktemp -d 2>/dev/null || mktemp -d -t forja)
trap 'rm -rf "$TMP"' EXIT INT TERM

echo "Descargando el instalador nativo de Forja $TAG ($NAME)..."
curl -fsSL "$BASE/$SETUP" -o "$TMP/$SETUP" || {
    error "No se pudo descargar $BASE/$SETUP"
    exit 1
}

# ── Verificar SHA-256 del instalador ──
if curl -fsSL "$BASE/SHA256SUMS" -o "$TMP/SHA256SUMS" 2>/dev/null; then
    EXPECTED=$(grep " $SETUP\$" "$TMP/SHA256SUMS" | head -1 | awk '{print $1}')
    if [ -n "$EXPECTED" ]; then
        if command -v sha256sum >/dev/null 2>&1; then
            ACTUAL=$(sha256sum "$TMP/$SETUP" | awk '{print $1}')
        else
            ACTUAL=$(shasum -a 256 "$TMP/$SETUP" | awk '{print $1}')
        fi
        if [ "$EXPECTED" != "$ACTUAL" ]; then
            error "Checksum inválido para $SETUP"
            echo "  esperado: $EXPECTED"
            echo "  obtenido: $ACTUAL"
            exit 1
        fi
        ok "Checksum verificado"
    fi
else
    aviso "SHA256SUMS no disponible; se omite la verificación."
fi

# ── Verificar firma cosign del instalador (si está disponible) ──
if command -v cosign >/dev/null 2>&1; then
    if curl -fsSL "$BASE/$SETUP.bundle" -o "$TMP/$SETUP.bundle" 2>/dev/null; then
        if cosign verify-blob \
            --bundle "$TMP/$SETUP.bundle" \
            --certificate-identity-regexp "https://github.com/$REPO/.github/workflows/(rust|cd).yml@refs/heads/(main|master)" \
            --certificate-oidc-issuer "https://token.actions.githubusercontent.com" \
            "$TMP/$SETUP" >/dev/null 2>&1; then
            ok "Firma cosign verificada"
        else
            error "Firma cosign inválida para $SETUP"
            exit 1
        fi
    else
        aviso "$SETUP.bundle no disponible; se omite la verificación de firma."
    fi
else
    info "cosign no instalado; se omite la verificación de firma (ver SECURITY.md)."
fi

chmod +x "$TMP/$SETUP"
export FORJA_VERSION="$TAG"
if [ -n "$PREFIX" ]; then export FORJA_INSTALAR_DIR="$PREFIX"; fi
if [ -n "$BIN_DIR" ]; then export FORJA_BIN_DIR="$BIN_DIR"; fi

# Si el script vino por pipe, la terminal real suele estar en /dev/tty.
if [ -r /dev/tty ]; then
    "$TMP/$SETUP" </dev/tty
else
    "$TMP/$SETUP"
fi
