# Compila una demo de std/ui y saca la captura del cuadro (headless, sin
# ventana) para revisar cómo quedaron los widgets. Uso:
#   .\ui.ps1                       # widgets.fa -> widgets.png
#   .\ui.ps1 .\formulario.fa       # formulario.fa -> formulario.png
param(
    [string]$Demo = "widgets.fa",
    [int]$Frames = 5
)

$ErrorActionPreference = "Stop"
$aqui = Split-Path -Parent $MyInvocation.MyCommand.Path
$repo = Resolve-Path (Join-Path $aqui "..\..")
$nombre = [System.IO.Path]::GetFileNameWithoutExtension($Demo)
$src = if (Test-Path $Demo) { (Resolve-Path $Demo).Path } else { Join-Path $aqui $Demo }

# `forja` del PATH si es el del repo; si no, el release recién compilado.
# Preferir el build del repo: debug si es más nuevo, si no release, y si no el
# `forja` del PATH.
$candidatos = @(
    (Join-Path $repo "target\debug\forja.exe"),
    (Join-Path $repo "target\release\forja.exe")
) | Where-Object { Test-Path $_ } | Sort-Object { (Get-Item $_).LastWriteTime } -Descending
$forja = if ($candidatos) { @($candidatos)[0] } else { (Get-Command forja -ErrorAction SilentlyContinue).Source }

$exe = Join-Path $aqui "$nombre.exe"
$bmp = Join-Path $aqui "$nombre.bmp"
$png = Join-Path $aqui "$nombre.png"

Push-Location $aqui
try {
    $env:FORJA_AOT_NATIVO_OBLIGATORIO = "1"
    Remove-Item -ErrorAction SilentlyContinue $exe
    & $forja aot $src $exe | Out-Host
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path $exe)) { throw "no compiló $Demo (AOT nativo)" }
    $env:FORJA_UI_HEADLESS = "1"
    $env:FORJA_UI_FRAMES = "$Frames"
    $env:FORJA_UI_CAPTURA = $bmp
    Remove-Item -ErrorAction SilentlyContinue $bmp
    & $exe | Out-Host
    if (-not (Test-Path $bmp)) { throw "no se generó la captura $bmp" }
    Add-Type -AssemblyName System.Drawing
    $imagen = [System.Drawing.Bitmap]::FromFile($bmp)
    $imagen.Save($png, [System.Drawing.Imaging.ImageFormat]::Png)
    $imagen.Dispose()
    Write-Host "captura: $png"
} finally {
    Pop-Location
}
