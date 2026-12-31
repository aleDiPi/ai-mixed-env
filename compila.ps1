# Compila il Guardiano, lo installa al posto di quello in uso e controlla che sia davvero quello nuovo.
# Non esegue le prove.
#   .\compila.ps1               compila e installa
#   .\compila.ps1 -SoloCompila  compila senza toccare il plugin installato
# Se il codice e' diverso da quello pubblicato la versione diventa, per esempio, 0.7.1-mod3.
# Il numero cresce a ogni compilazione riuscita con modifiche nuove e riparte da 1 quando cambia la versione.
param([switch]$SoloCompila)
$ErrorActionPreference = 'Stop'

function Stop-WithError($text) {
    Write-Host $text -ForegroundColor Red
    exit 1
}

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Stop-WithError 'Rust non trovato: manca il comando cargo.'
}

$source = Join-Path $PSScriptRoot 'guardiano'
$memory = Join-Path $PSScriptRoot '.compilazione.json'
$parts = 'guardiano/src', 'guardiano/icone', 'guardiano/Cargo.toml', 'guardiano/Cargo.lock'

# --- Versione ---
$base = [regex]::Match([IO.File]::ReadAllText((Join-Path $source 'Cargo.toml')), '(?m)^version = "([^"]+)"').Groups[1].Value
$published = $false
if (Get-Command git -ErrorAction SilentlyContinue) {
    git -C $PSScriptRoot diff --quiet origin/main -- $parts
    $published = $LASTEXITCODE -eq 0 -and -not (git -C $PSScriptRoot ls-files --others --exclude-standard -- $parts)
}
$version = $base
if (-not $published) {
    # L'impronta di tutti i file da cui nasce il programma: dice se qualcosa e' cambiato dall'ultima volta.
    $lines = $parts | ForEach-Object { Get-ChildItem (Join-Path $PSScriptRoot $_) -Recurse -File } | Sort-Object FullName |
        ForEach-Object { $_.FullName.Substring($PSScriptRoot.Length) + ' ' + (Get-FileHash $_.FullName).Hash }
    $bytes = [Text.Encoding]::UTF8.GetBytes($lines -join "`n")
    $fingerprint = [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash($bytes))
    $last = $null
    if (Test-Path $memory) { try { $last = Get-Content $memory -Raw | ConvertFrom-Json } catch { } }
    $number = 1
    if ($last -and $last.versione -eq $base) {
        $number = [int]$last.numero
        if ($last.impronta -ne $fingerprint) { $number++ }
    }
    $version = "$base-mod$number"
}
Write-Host "Versione da compilare: $version"

# --- Compilazione ---
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $source 'target' }
$release = Join-Path $target 'release'
# Se il Guardiano e' aperto da questa cartella, Windows non lascia riscrivere il file ma lascia
# cambiargli nome. cargo ne tiene due copie collegate: vanno spostate entrambe.
foreach ($folder in $release, (Join-Path $release 'deps')) {
    if (-not (Test-Path $folder)) { continue }
    Get-ChildItem $folder -Filter 'vecchio-*.exe' | Remove-Item -Force -ErrorAction SilentlyContinue
    $file = Join-Path $folder 'guardiano.exe'
    if (-not (Test-Path $file)) { continue }
    try { [IO.File]::Open($file, 'Open', 'ReadWrite', 'None').Close() }
    catch { Rename-Item $file ('vecchio-{0:yyyyMMddHHmmss}.exe' -f (Get-Date)) }
}
$previous = $env:GUARDIANO_VERSIONE
$env:GUARDIANO_VERSIONE = $version
Push-Location $source
try {
    cargo build --release --locked --bin guardiano
    $code = $LASTEXITCODE
}
finally {
    Pop-Location
    $env:GUARDIANO_VERSIONE = $previous
}
if ($code -ne 0) {
    Stop-WithError 'Compilazione fallita: il programma installato non e'' cambiato.'
}
$program = Join-Path $release 'guardiano.exe'
$built = & $program versione
if ($built -ne $version) {
    Stop-WithError "Il programma compilato dice di essere la $built, non la $version."
}
if (-not $published) {
    @{ versione = $base; numero = $number; impronta = $fingerprint } | ConvertTo-Json | Set-Content $memory -Encoding utf8
}
Write-Host "Compilata la $version." -ForegroundColor Green
if ($SoloCompila) {
    Write-Host "Si trova qui: $program"
    exit 0
}

# --- Installazione, nella cartella che Claude Code usa adesso ---
$claude = if ($env:CLAUDE_CONFIG_DIR) { $env:CLAUDE_CONFIG_DIR } else { Join-Path $env:USERPROFILE '.claude' }
$list = Join-Path $claude 'plugins\installed_plugins.json'
$place = $null
if (Test-Path $list) {
    $plugins = (Get-Content $list -Raw | ConvertFrom-Json).plugins
    $entry = $plugins.PSObject.Properties | Where-Object { $_.Name -like 'team-ai@*' } | Select-Object -First 1
    if ($entry) { $place = Join-Path @($entry.Value)[0].installPath 'server' }
}
if (-not $place -or -not (Test-Path $place)) {
    Stop-WithError 'Il plugin team-ai non risulta installato in Claude Code: il programma e'' compilato ma non installato.'
}
$installed = Join-Path $place 'guardiano.exe'
$new = Join-Path $place 'nuovo.exe'
# Un programma in uso non si puo' sovrascrivere, ma si puo' rinominare. I vecchi si tolgono appena liberi.
Get-ChildItem $place -Filter 'vecchio*.exe' | Remove-Item -Force -ErrorAction SilentlyContinue
Copy-Item $program $new -Force
if (Test-Path $installed) { Rename-Item $installed ('vecchio-{0:yyyyMMddHHmmss}.exe' -f (Get-Date)) }
Rename-Item $new 'guardiano.exe'
Get-ChildItem $place -Filter 'vecchio*.exe' | Remove-Item -Force -ErrorAction SilentlyContinue

$now = & $installed versione
if ($now -ne $version -or (Get-FileHash $installed).Hash -ne (Get-FileHash $program).Hash) {
    Stop-WithError "Installazione non riuscita: il programma installato e' la $now, non la $version."
}
Write-Host "Installata la $version." -ForegroundColor Green

$open = @(Get-CimInstance Win32_Process -Filter "Name='guardiano.exe' or Name like 'vecchio%.exe'" | ForEach-Object { $_.CommandLine })
if ($open -match ' plancia') {
    Write-Host 'La plancia aperta e'' ancora quella di prima: chiudila e riaprila.' -ForegroundColor Yellow
    Write-Host 'I dispositivi della Rete locale passano da soli alla versione nuova: basta aggiornare la pagina.' -ForegroundColor Yellow
}
if ($open -match ' mcp') { Write-Host 'Le sessioni di Claude aperte usano ancora il programma di prima: vale dalle prossime, o con /reload-plugins.' -ForegroundColor Yellow }
Write-Host "Per aprire la plancia: & `"$installed`" plancia"
Write-Host "Nella plancia, in Impostazioni, la casella Versione deve dire $version."
exit 0
