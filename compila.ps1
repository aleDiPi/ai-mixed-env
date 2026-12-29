# Compila il Guardiano. Non esegue prove e non tocca il plugin installato.
# Uso: .\compila.ps1
$ErrorActionPreference = 'Stop'

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Error "Rust non trovato: manca il comando cargo."
}

$source = Join-Path $PSScriptRoot 'guardiano'
Push-Location $source
try {
    cargo build --release --locked --bin guardiano
    $code = $LASTEXITCODE
}
finally {
    Pop-Location
}
if ($code -ne 0) {
    Write-Host "Compilazione fallita." -ForegroundColor Red
    exit $code
}

$program = Join-Path $source 'target\release\guardiano.exe'
Write-Host "Pronto: $program" -ForegroundColor Green
