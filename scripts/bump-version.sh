#!/usr/bin/env bash
# scripts/bump-version.sh — sube la versión de Forja.
#
# La versión vive en UN solo lugar, `[workspace.package] version` del `Cargo.toml`
# de la raíz. Los crates de este repo la heredan (`version.workspace = true`), el
# código la lee con `env!("CARGO_PKG_VERSION")` y los scripts/workflows con
# `scripts/version.sh`.
#
# Los crates de los submódulos (`library/*`, `compiler/forja-syntax|types`) viven
# en repos propios y declaran su versión en SU `Cargo.toml`; con `--submodulos`
# el script también los bumpea y, si el modo git lo pide, commitea y pushea cada
# repo antes de cerrar el del padre.
#
# Uso:
#   ./scripts/bump-version.sh 0.12.0                  # este repo (+ lock)
#   ./scripts/bump-version.sh 0.12.0 --submodulos     # + cada repo de submódulo
#   ./scripts/bump-version.sh 0.12.0 --commit         # + commit
#   ./scripts/bump-version.sh 0.12.0 --tag            # + commit + tag
#   ./scripts/bump-version.sh 0.12.0 --push           # + commit + tag + push
#   ./scripts/bump-version.sh 0.12.0 --all            # igual que --push
#   ./scripts/bump-version.sh --check                 # verifica, no escribe
#
# `--check` corre en CI: falla si un crate de este repo vuelve a declarar su
# versión, si un Cargo.toml exige una `forja-*` que ya no resuelve, o si un
# workflow la hardcodea.
#
# Notas:
#   - El pre-vuelo valida la versión nueva ANTES de escribir nada: si un
#     submódulo exige otra versión de `forja-*` y no se pasó `--submodulos`, no
#     queda nada a medio aplicar.
#   - En los submódulos nunca se commitea un Cargo.toml sin `--commit|--tag|
#     --push|--all`. Sin modo git sólo se editan los archivos.
#   - Un submódulo en HEAD detached o con su `Cargo.toml` sucio aborta el bump:
#     mejor eso que pushear a una rama que no es o mezclar cambios ajenos.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

ok()   { echo -e "   \033[32m✅\033[0m $1"; }
info() { echo -e "  \033[36mℹ️\033[0m  $1"; }
warn() { echo -e "  \033[33m⚠️\033[0m  $1"; }
fail() { echo -e "\n❌ $1\n" >&2; exit 1; }
usage() { awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$0"; }

# ─── Argumentos ────────────────────────────────────────────────────────────
NEW_VERSION=""
GIT_MODE="none"
CHECK=false
SUBMODULOS=false

if [ $# -lt 1 ]; then
    usage
    exit 1
fi

while [ $# -gt 0 ]; do
    case "$1" in
        --check) CHECK=true ;;
        --submodulos|--submódulos) SUBMODULOS=true ;;
        --commit|--tag|--push|--all) GIT_MODE="$1" ;;
        --from)
            fail "--from ya no hace falta: la versión no se copia a ningún texto.\n   Si algún archivo quedó desfasado, corregilo a mano o borralo." ;;
        -h|--help)
            usage
            exit 0 ;;
        *)
            [ -n "$NEW_VERSION" ] && fail "argumento desconocido: $1"
            NEW_VERSION="$1" ;;
    esac
    shift
done

if [ "$CHECK" = false ]; then
    [ -n "$NEW_VERSION" ] || fail "falta la versión: bump-version.sh <X.Y.Z> [--submodulos] [--commit|--tag|--push|--all]"
    echo "$NEW_VERSION" | grep -qE '^[0-9]+\.[0-9]+\.[0-9]+(-[a-zA-Z0-9.]+)?$' \
        || fail "'$NEW_VERSION' no es semver (esperado: X.Y.Z)"
fi
[ "$CHECK" = true ] && [ "$SUBMODULOS" = true ] \
    && fail "--check no modifica nada: no lo combines con --submodulos"

[ -f "Cargo.toml" ] || fail "ejecutá desde la raíz del repo de Forja"

# Miembros del workspace: `members` + `default-members` (Cargo acepta crates que
# sólo están en default-members, p. ej. compiler/forja y src/tools/forja-repl).
MIEMBROS=$(sed -n '/^\[workspace\]/,/^\[workspace\./p' Cargo.toml \
    | sed -n '/^[[:space:]]*\(default-\)*members[[:space:]]*=[[:space:]]*\[/,/\]/p' \
    | grep -o '"[^"]*"' | tr -d '"' | sort -u)

# Un miembro es de otro repo si es un submódulo. Se mira `.gitmodules` (y no
# `git ls-files`) para que el chequeo también sirva con git fuera del PATH.
es_submodulo() {
    awk -F'= *' '/^[[:space:]]*path = /{print $2}' .gitmodules 2>/dev/null \
        | grep -qx -- "$1"
}

# Escribe la versión del paquete (primera `version =` del archivo) y reescribe
# las restricciones `forja-* = { version = "…" }` internas.
# Devuelve 0 si cambió el archivo y 1 si ya estaba (no lo toca: reescribirlo
# cambiaría finales de línea CRLF/LF y ensuciaría el diff sin motivo).
escribir_versiones() {
    local archivo="$1" version="$2" tmp="$1.bump.tmp"
    awk -v v="$version" '
        !hecho && /^version *= *"/ { sub(/^version *= *".*"/, "version = \"" v "\""); hecho = 1 }
        { print }
    ' "$archivo" > "$tmp"
    sed -i -E "s/^(forja-[a-z0-9-]+ *= *\{ *version *= *)\"[^\"]*\"/\1\"$version\"/" "$tmp"
    if cmp -s "$tmp" "$archivo"; then
        rm -f "$tmp"
        return 1
    fi
    mv "$tmp" "$archivo"
    return 0
}

# ─── --check: invariantes del modelo de versión única ──────────────────────
verificar() {
    local fuente problemas=0
    # 1er argumento: versión a validar (por defecto, la escrita en el repo).
    # 2do argumento: `si` = no exigir que los submódulos ya estén bumpeados (lo
    #                usa el pre-vuelo cuando se pasó --submodulos).
    fuente="${1:-$(bash scripts/version.sh)}"

    # 1. Crates de ESTE repo: heredan, no declaran.
    while IFS= read -r dir; do
        [ -n "$dir" ] && [ "$dir" != "." ] || continue
        local toml="$dir/Cargo.toml"
        [ -f "$toml" ] || continue
        es_submodulo "$dir" && continue
        if grep -qE '^version *= *"' "$toml"; then
            echo "   - $toml declara su propia version (usá version.workspace = true)" >&2
            problemas=$((problemas + 1))
        fi
    done <<< "$MIEMBROS"
    [ "$problemas" -eq 0 ] \
        || fail "hay crates de este repo con la versión hardcodeada (fuente: $fuente)"

    # 2. Ningún Cargo.toml puede exigir una versión de `forja-*` distinta a la
    #    fuente: eso es lo que rompe la resolución del workspace.
    local desfasados=""
    while IFS= read -r toml; do
        [ -f "$toml" ] || continue
        if [ "${2:-}" = "si" ] && es_submodulo "$(dirname "${toml#./}")"; then
            continue
        fi
        while IFS= read -r linea; do
            local dep req
            dep=$(printf '%s' "$linea" | sed -E 's/^(forja-[a-z0-9-]+).*/\1/')
            req=$(printf '%s' "$linea" | sed -E 's/.*version *= *"([^"]+)".*/\1/')
            [ "$req" = "$fuente" ] || desfasados="$desfasados\n   - $toml: $dep = $req"
        done < <(grep -E '^[[:space:]]*forja-[a-z0-9-]+ *= *\{ *version' "$toml" || true)
    done <<< "$(find . -name Cargo.toml -not -path './target/*' -not -path '*/node_modules/*' | sort)"
    if [ -n "$desfasados" ]; then
        echo -e "   Exigen una versión de forja-* que ya no es $fuente:$desfasados" >&2
        fail "actualizá esas dependencias (si el crate es un submódulo, agregá --submodulos)"
    fi

    # 3. Ningún workflow vuelve a hardcodear la versión (que use version.sh).
    if grep -nE '(tag_name|name): v[0-9]+\.[0-9]+\.[0-9]+|-d Version=[0-9]' \
        .github/workflows/*.yml 2>/dev/null | grep -v '#'; then
        fail "un workflow hardcodea la versión: usá bash scripts/version.sh"
    fi

    ok "versión única: $fuente (Cargo.toml raíz)"
}

# ─── Submódulos ────────────────────────────────────────────────────────────
# Lista los crate-submódulos que quedaron en otra versión que la fuente.
reportar_submodulos() {
    local fuente="$1" atrasados=""
    while IFS= read -r dir; do
        [ -n "$dir" ] && [ "$dir" != "." ] || continue
        local toml="$dir/Cargo.toml"
        [ -f "$toml" ] || continue
        es_submodulo "$dir" || continue
        local v
        v=$(grep -m1 -oE '^version *= *"[^"]+"' "$toml" | cut -d'"' -f2 || true)
        [ -n "$v" ] && [ "$v" != "$fuente" ] && atrasados="$atrasados $dir($v)"
    done <<< "$MIEMBROS"
    if [ -n "$atrasados" ]; then
        warn "submódulos en otra versión:$atrasados"
        info "se bumpean en su propio repo: volvé a correr con --submodulos"
    fi
}

# Bumpea cada crate-submódulo en SU repo. Si el modo git lo pide, commitea y
# pushea ahí ANTES de que el padre registre el puntero nuevo: si el padre se
# publica apuntando a un commit que no está en el remoto, el CI clona y falla.
bumpear_submodulos() {
    local version="$1" tocados=0 rama
    local commitear=false pushear=false
    case "$GIT_MODE" in
        --commit|--tag) commitear=true ;;
        --push|--all) commitear=true; pushear=true ;;
    esac

    while IFS= read -r dir; do
        [ -n "$dir" ] && [ "$dir" != "." ] || continue
        local toml="$dir/Cargo.toml"
        [ -f "$toml" ] || continue
        es_submodulo "$dir" || continue

        # El Cargo.toml del submódulo se reescribe: si tiene cambios propios sin
        # commitear se mezclarían con el bump.
        if git -C "$dir" rev-parse --git-dir >/dev/null 2>&1 \
            && ! git -C "$dir" diff --quiet -- Cargo.toml; then
            fail "$dir tiene Cargo.toml con cambios sin commitear.\n   Commitealos o descartalos en ese repo y reintentá."
        fi

        if [ "$commitear" = true ]; then
            rama=$(git -C "$dir" rev-parse --abbrev-ref HEAD 2>/dev/null || true)
            [ "$rama" != "HEAD" ] && [ -n "$rama" ] \
                || fail "$dir está en HEAD detached: no se puede commitear ahí.\n   Cambiá a una rama en ese repo y reintentá."
        fi

        # ¿Cambió algo? `escribir_versiones` no toca el archivo si ya estaba, así
        # que un submódulo al día no genera diff (ni churn de CRLF).
        if escribir_versiones "$toml" "$version"; then
            tocados=$((tocados + 1))
        else
            ok "$dir ya estaba en $version"
            continue
        fi

        # Aviso: ese repo commitea su Cargo.lock y ahora queda desactualizado.
        # No se regenera acá porque, al ser miembro del workspace padre, `cargo`
        # dentro de ese directorio escribe el lock del PADRE.
        if git -C "$dir" ls-files --error-unmatch Cargo.lock >/dev/null 2>&1; then
            warn "$dir commitea Cargo.lock: regeneralo en ese repo antes de pushear"
        fi
        if [ "$commitear" = true ]; then
            git -C "$dir" add Cargo.toml
            git -C "$dir" commit -q -m "chore: bump version to $version" -- Cargo.toml
            ok "$dir → $version (commit)"
            if [ "$pushear" = true ]; then
                git -C "$dir" push -q origin "HEAD:$rama"
                ok "$dir → push (origin/$rama)"
            fi
        else
            ok "$dir → $version (sin commit: no hay modo git)"
        fi
    done <<< "$MIEMBROS"

    if [ "$tocados" -eq 0 ]; then
        info "los submódulos ya estaban en $version"
    elif [ "$commitear" = false ]; then
        info "commiteá y pusheá cada repo de submódulo antes del commit del padre."
    elif [ "$pushear" = false ]; then
        info "los commits de submódulos son locales: pushealos antes de publicar el padre."
    fi
}

# Rutas de los crate-submódulos (para `git add` del puntero en el padre).
submodulos_crate() {
    while IFS= read -r dir; do
        [ -n "$dir" ] && [ "$dir" != "." ] || continue
        [ -f "$dir/Cargo.toml" ] || continue
        es_submodulo "$dir" || continue
        printf '%s\n' "$dir"
    done <<< "$MIEMBROS"
}

# ─── Chequeo sin escritura ─────────────────────────────────────────────────
if [ "$CHECK" = true ]; then
    verificar
    reportar_submodulos "$(bash scripts/version.sh)"
    exit 0
fi

# ─── 0. Pre-vuelo: que $NEW_VERSION resuelva ANTES de escribir nada ───────
# Sin esto el bump escribía Cargo.toml y recién después abortaba por un
# submódulo que todavía exige la versión vieja: quedaba a medio aplicar.
if [ "$SUBMODULOS" = true ]; then
    verificar "$NEW_VERSION" si
else
    verificar "$NEW_VERSION"
fi

# ─── 1. Fuente única ───────────────────────────────────────────────────────
VIEJA=$(bash scripts/version.sh)
awk -v v="$NEW_VERSION" '
    /^\[workspace\.package\]/ { en_seccion = 1; print; next }
    /^\[/ { en_seccion = 0 }
    { if (en_seccion && !hecho && /^version *=/) { sub(/"[^"]*"/, "\"" v "\""); hecho = 1 } print }
' Cargo.toml > Cargo.toml.bump.tmp
if cmp -s Cargo.toml.bump.tmp Cargo.toml; then
    rm -f Cargo.toml.bump.tmp
    [ "$VIEJA" = "$NEW_VERSION" ] && info "la fuente ya estaba en $NEW_VERSION"
else
    mv Cargo.toml.bump.tmp Cargo.toml
fi

[ "$(bash scripts/version.sh)" = "$NEW_VERSION" ] \
    || fail "no se pudo escribir [workspace.package] version en Cargo.toml"
ok "Cargo.toml → [workspace.package] version = \"$NEW_VERSION\""

# ─── 2. Submódulos (opcional) ──────────────────────────────────────────────
PUNTEROS=""
if [ "$SUBMODULOS" = true ]; then
    bumpear_submodulos "$NEW_VERSION"
    PUNTEROS="$(submodulos_crate | tr '\n' ' ')"
else
    reportar_submodulos "$NEW_VERSION"
fi

# ─── 3. Refrescar Cargo.lock ───────────────────────────────────────────────
if command -v cargo >/dev/null 2>&1; then
    info "actualizando Cargo.lock..."
    cargo check --quiet || fail "el workspace no resuelve con la versión nueva"
    ok "Cargo.lock actualizado y workspace resuelto"
else
    warn "cargo no está en el PATH: Cargo.lock queda desactualizado hasta el próximo build"
fi

# ─── 4. Invariantes ────────────────────────────────────────────────────────
verificar

echo ""
echo "  📂  Este repo: Cargo.toml + Cargo.lock ($VIEJA → $NEW_VERSION)"
[ -n "$PUNTEROS" ] && echo "  📂  Punteros de submódulos: $PUNTEROS"
echo ""

# ─── 5. Git del padre ──────────────────────────────────────────────────────
case "$GIT_MODE" in
    --commit|--tag|--push|--all) ;;
    *)
        info "para cerrar el release:"
        echo "     git add Cargo.toml Cargo.lock $PUNTEROS"
        echo "     git commit -m \"chore: bump version to $NEW_VERSION\""
        echo "     git tag -a v$NEW_VERSION -m \"Release v$NEW_VERSION\" && git push origin && git push origin --tags"
        exit 0 ;;
esac

# Los punteros nuevos de los submódulos entran en el mismo commit del padre.
# `-- <rutas>`: un `git commit` pelado se llevaría cualquier otra cosa que
# estuviera en el índice (trabajo ajeno dentro del commit de release).
# shellcheck disable=SC2086
git add Cargo.toml Cargo.lock $PUNTEROS
if git diff --cached --quiet -- Cargo.toml Cargo.lock $PUNTEROS; then
    warn "no hay cambios para commitear"
    exit 0
fi
git commit -m "chore: bump version to $NEW_VERSION" -- Cargo.toml Cargo.lock $PUNTEROS
ok "commit: chore: bump version to $NEW_VERSION"

[ "$GIT_MODE" = "--commit" ] && exit 0

if git tag -l "v$NEW_VERSION" | grep -q .; then
    warn "el tag v$NEW_VERSION ya existe"
else
    git tag -a "v$NEW_VERSION" -m "Release v$NEW_VERSION"
    ok "tag v$NEW_VERSION"
fi

[ "$GIT_MODE" = "--tag" ] && exit 0

git push origin
git push origin --tags
ok "push de commits y tags"
