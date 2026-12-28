//! Voce "Guardiano" nel menu Start, per aprire la plancia anche senza Claude.
use crate::config;
use std::path::PathBuf;

/// Il programma a cui punta la voce: cambia cartella a ogni aggiornamento del plugin.
fn segno() -> PathBuf {
    config::cartella().join("collegamento.txt")
}

pub fn presente() -> bool {
    segno().exists()
}

#[cfg(not(windows))]
pub fn crea(_solo_se_esiste: bool) -> Result<(), String> {
    Err("La voce nel menu Start esiste solo su Windows.".into())
}

/// Dopo un aggiornamento corregge la voce. Se l'utente l'ha eliminata non la ricrea.
pub fn aggiorna() {
    let Ok(prima) = std::fs::read_to_string(segno()) else { return };
    let adesso = std::env::current_exe().unwrap_or_default();
    if prima != adesso.to_string_lossy() {
        let _ = crea(true);
    }
}

#[cfg(windows)]
pub fn crea(solo_se_esiste: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const DISEGNO: &[u8] = include_bytes!("../icone/equilibrio-256.png");
    const CREA: &str = r#"
$ErrorActionPreference='Stop'
$f=Join-Path ([Environment]::GetFolderPath('Programs')) 'Guardiano.lnk'
if($env:GUARDIANO_SOLO_SE_ESISTE -eq 'true' -and -not (Test-Path -LiteralPath $f)){ exit 3 }
$l=(New-Object -ComObject WScript.Shell).CreateShortcut($f)
$l.TargetPath=$env:GUARDIANO_PROGRAMMA
$l.Arguments='apri'
$l.WorkingDirectory=$env:GUARDIANO_CASA
$l.IconLocation="$env:GUARDIANO_CASA\guardiano.ico,0"
$l.WindowStyle=7
$l.Description='Chat, immagini e limiti dei modelli locali'
$l.Save()
"#;
    let casa = config::cartella();
    std::fs::create_dir_all(&casa).map_err(|e| e.to_string())?;
    // Un'icona con un solo disegno: intestazione, voce di 16 byte, PNG da 256 pixel (scritto come 0).
    let mut ico = vec![0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0];
    ico.extend((DISEGNO.len() as u32).to_le_bytes());
    ico.extend(22u32.to_le_bytes());
    ico.extend(DISEGNO);
    std::fs::write(casa.join("guardiano.ico"), ico).map_err(|e| e.to_string())?;
    let programma = std::env::current_exe().map_err(|e| e.to_string())?;
    let o = Command::new(crate::firewall::powershell())
        .args(["-NoProfile", "-NonInteractive", "-Command", CREA])
        .env("GUARDIANO_PROGRAMMA", &programma)
        .env("GUARDIANO_CASA", &casa)
        .env("GUARDIANO_SOLO_SE_ESISTE", solo_se_esiste.to_string())
        .stdin(Stdio::null())
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .map_err(|e| format!("Non riesco a creare la voce nel menu Start: {e}"))?;
    match o.status.code() {
        Some(0) => config::scrivi_intero(&segno(), &programma.to_string_lossy()).map_err(|e| e.to_string()),
        Some(3) => std::fs::remove_file(segno()).map_err(|e| e.to_string()),
        _ => Err(format!("Non riesco a creare la voce nel menu Start: {}", String::from_utf8_lossy(&o.stderr).trim())),
    }
}
