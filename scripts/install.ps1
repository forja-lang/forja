<#
.SYNOPSIS
    Bootstrap del instalador nativo de Forja para Windows.

.DESCRIPTION
    Descarga `forja-setup-<arch>.exe` de la release, verifica su SHA-256 y su
    firma cosign (si está instalado) y lo ejecuta. El asistente interactivo
    (colores, componentes y barra de progreso estilo pip) vive en ese binario.

.EXAMPLE
    irm https://raw.githubusercontent.com/forja-lang/forja/main/scripts/install.ps1 | iex

.EXAMPLE
    .\install.ps1 -Version v0.10.3 -InstallDir "$env:LOCALAPPDATA\forja"
#>
param(
    [string]$Version = "latest",
    [string]$InstallDir = "",
    [string]$BinDir = "",
    [switch]$NoPath
)

$ErrorActionPreference = "Stop"
$Repo = if ($env:FORJA_REPO) { $env:FORJA_REPO } else { "forja-lang/forja" }

# ── Detectar arquitectura ──
$archRaw = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
switch ($archRaw) {
    "X64"   { $arch = "x64" }
    "Arm64" { $arch = "arm64" }
    default { throw "[ERROR] Arquitectura no soportada: $archRaw" }
}
$setupName = "forja-setup-$arch.exe"

# ── Resolver versión/tag ──
if ($Version -eq "latest") {
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ "User-Agent" = "forja-installer" }
    $tag = $release.tag_name
} else {
    $tag = if ($Version.StartsWith("v")) { $Version } else { "v$Version" }
}
if (-not $tag) { throw "[ERROR] No se pudo determinar la versión." }
$base = "https://github.com/$Repo/releases/download/$tag"

Write-Host "Descargando el instalador nativo de Forja $tag ($arch)..." -ForegroundColor Yellow

$tmp = Join-Path $env:TEMP ("forja-setup-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $tmp | Out-Null
$setupPath = Join-Path $tmp $setupName

try {
    Invoke-WebRequest -Uri "$base/$setupName" -OutFile $setupPath -UseBasicParsing

    # ── Verificar SHA-256 del instalador ──
    $sumsPath = Join-Path $tmp "SHA256SUMS"
    try {
        Invoke-WebRequest -Uri "$base/SHA256SUMS" -OutFile $sumsPath -UseBasicParsing
        $line = Select-String -Path $sumsPath -Pattern ([regex]::Escape(" $setupName")) | Select-Object -First 1
        if ($line) {
            $expected = ($line.Line -split '\s+')[0].ToLower()
            $actual = (Get-FileHash -Algorithm SHA256 -Path $setupPath).Hash.ToLower()
            if ($expected -ne $actual) {
                throw "[ERROR] Checksum inválido para $setupName`n  esperado: $expected`n  obtenido: $actual"
            }
            Write-Host "  [OK] Checksum verificado" -ForegroundColor Green
        }
    } catch {
        if ($_.Exception.Message -like "[ERROR] Checksum inválido*") { throw }
        Write-Host "  [AVISO] SHA256SUMS no disponible; se omite la verificación." -ForegroundColor Yellow
    }

    # ── Verificar firma cosign del instalador (si está disponible) ──
    if (Get-Command cosign -ErrorAction SilentlyContinue) {
        $bundle = Join-Path $tmp "$setupName.bundle"
        try {
            Invoke-WebRequest -Uri "$base/$setupName.bundle" -OutFile $bundle -UseBasicParsing
            & cosign verify-blob `
                --bundle $bundle `
                --certificate-identity-regexp "https://github.com/$Repo/.github/workflows/(rust|cd).yml@refs/heads/(main|master)" `
                --certificate-oidc-issuer "https://token.actions.githubusercontent.com" `
                $setupPath | Out-Null
            if ($LASTEXITCODE -ne 0) { throw "Firma cosign inválida para $setupName" }
            Write-Host "  [OK] Firma cosign verificada" -ForegroundColor Green
        } catch {
            throw "[ERROR] Firma cosign inválida para ${setupName}: $($_.Exception.Message)"
        }
    } else {
        Write-Host "  [INFO] cosign no instalado; se omite la verificación de firma (ver SECURITY.md)." -ForegroundColor DarkGray
    }

    $env:FORJA_VERSION = $tag
    if ($InstallDir) { $env:FORJA_INSTALAR_DIR = $InstallDir }
    if ($BinDir) { $env:FORJA_BIN_DIR = $BinDir }
    if ($NoPath) { $env:FORJA_SIN_PATH = "1" }

    & $setupPath
    if ($LASTEXITCODE -and $LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
