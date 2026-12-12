# ============================================================
# scripts/bump-version.ps1 — bump de versión en Windows.
#
# La versión vive en UN solo lugar (`[workspace.package] version` del Cargo.toml
# raíz) y la implementación es `scripts/bump-version.sh`. Este archivo sólo la
# invoca con Git Bash o WSL: antes era una copia paralela del script en bash y
# se desincronizaba (bumpeaba archivos que el otro no, y al revés).
#
# Usage:
#   .\scripts\bump-version.ps1 0.12.0
#   .\scripts\bump-version.ps1 0.12.0 -GitMode all
#   .\scripts\bump-version.ps1 --check
# ============================================================
$ErrorActionPreference = "Stop"

$script = Join-Path $PSScriptRoot "bump-version.sh"

# -GitMode <modo>  →  --<modo> (compatibilidad con la interfaz vieja).
$args2 = @()
for ($i = 0; $i -lt $args.Count; $i++) {
    if ($args[$i] -in @("-GitMode", "--gitmode")) {
        $i++
        if ($i -ge $args.Count) { Write-Error "-GitMode necesita un valor (commit|tag|push|all)"; exit 1 }
        $args2 += "--$($args[$i])"
    } elseif ($args[$i] -in @("-From", "--from")) {
        $i++
        Write-Warning "-From ya no hace falta: la versión no se copia a ningún texto."
    } else {
        $args2 += $args[$i]
    }
}

$bash = Get-Command bash -ErrorAction SilentlyContinue
if (-not $bash) {
    Write-Error "Necesita bash (Git Bash o WSL) en el PATH: la implementación es scripts/bump-version.sh"
    exit 1
}

& bash $script @args2
exit $LASTEXITCODE
