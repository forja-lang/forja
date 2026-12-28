#!/usr/bin/env bash
# scripts/validate-release-workflow.sh — valida la configuración de release
# sin depender de GitHub Actions.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WF="$ROOT/.github/workflows/cd.yml"

fail() { echo "❌ $1" >&2; exit 1; }
ok() { echo "✅ $1"; }

grep -q "windows-11-arm" "$WF" || fail "falta windows-arm64 en la matriz"
grep -q "aarch64-pc-windows-msvc" "$WF" || fail "falta el target aarch64-pc-windows-msvc"
ok "Windows ARM64 presente en la matriz"

grep -q "sigstore/cosign-installer" "$WF" || fail "falta cosign-installer"
grep -q "cosign sign-blob" "$WF" || fail "falta cosign sign-blob"
grep -q "attest-build-provenance" "$WF" || fail "falta artifact attestation"
ok "firma cosign y atestación configuradas"

# El par glue/wasm del playground tiene que salir del MISMO wasm-bindgen que
# compiló el .wasm. wasm-pack traía el suyo y el par quedó desalineado: la init
# moría en el navegador y el playground se publicaba sin VM ni GUI (v0.9.5).
grep -q "probar-contratos.sh" "$WF" || fail "el release no ejecuta la puerta de contratos Forja"
ok "el release ejecuta la puerta de contratos Forja"

grep -q "check-wasm-playground.mjs" "$WF" || fail "el release no valida el WASM del playground"
if grep -q "wasm-pack build" "$WF"; then
    fail "el release usa wasm-pack: genera el par con wasm-bindgen pinneado desde Cargo.lock"
fi
ok "par glue/wasm del playground generado y validado"

for script in scripts/install.sh scripts/install.ps1; do
    [ -f "$ROOT/$script" ] || fail "falta $script"
done
grep -q "cosign verify-blob" "$ROOT/scripts/install.sh" || fail "install.sh no verifica cosign"
grep -qi "cosign verify-blob" "$ROOT/scripts/install.ps1" || fail "install.ps1 no verifica cosign"
ok "instaladores verifican cosign"

grep -q "SHA256SUMS" "$ROOT/scripts/install.sh" || fail "install.sh no verifica SHA256"
grep -q "SHA256SUMS" "$ROOT/scripts/install.ps1" || fail "install.ps1 no verifica SHA256"
ok "instaladores verifican SHA256SUMS"

bash -n "$ROOT/scripts/install.sh" || fail "install.sh tiene errores de sintaxis"
ok "install.sh sintaxis válida"

# Separación CI/CD: el CD no se activa en PRs (no publica nada ahí y compilar
# 8 plataformas por PR no valida nada que `ci.yml` no valide ya).
if grep -q "^  pull_request:" "$WF"; then
    fail "cd.yml se dispara en pull_request: la entrega sólo va en push a main/master"
fi
ok "cd.yml no se dispara en pull requests"

# El tag ya publicado corta la cadena antes de compilar: cada merge a main
# recompilaba todo para reintentar publicar la misma versión.
grep -q "ls-remote --tags" "$WF" || fail "cd.yml no comprueba si el tag ya existe"
ok "cd.yml se saltea la entrega de una versión ya publicada"

# La versión sale de la fuente única, no de un one-liner que copia el valor.
# (Un workflow que hardcodee `tag_name: vX.Y.Z` lo atrapa `bump-version.sh --check`,
# que busca el patrón en cualquier columna.)
grep -q 'bash scripts/version.sh' "$WF" || fail "cd.yml no lee la versión con scripts/version.sh"
for consumidor in scripts/update-homebrew.sh; do
    grep -q "scripts/version.sh" "$ROOT/$consumidor" \
        || fail "$consumidor no lee la versión con scripts/version.sh"
done
ok "la versión se lee de scripts/version.sh (fuente: Cargo.toml raíz)"

# CI valida, no escribe: el único workflow que commitea es metricas.yml.
CI="$ROOT/.github/workflows/ci.yml"
if grep -q "contents: write" "$CI"; then
    fail "ci.yml pide contents: write: la escritura vive en metricas.yml"
fi
if grep -q "git push" "$CI"; then
    fail "ci.yml hace git push: CI sólo valida"
fi
[ -f "$ROOT/.github/workflows/metricas.yml" ] || fail "falta metricas.yml"
ok "CI no escribe en el repo (las métricas viven en metricas.yml)"

# El asistente no responde a bots: su propio comentario lo volvía a disparar.
ASIST="$ROOT/.github/workflows/forja-assistant.yml"
if ! grep -q "user.type != 'Bot'" "$ASIST"; then
    fail "forja-assistant.yml responde a bots: bucle de comentarios"
fi
ok "el asistente ignora comentarios de bots"

echo "✅ Workflow de release consistente"
