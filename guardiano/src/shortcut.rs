//! Voce "Guardiano" nel menu Start, per aprire la plancia anche senza Claude.
use crate::config;
use std::path::PathBuf;

/// Il programma a cui punta la voce: cambia cartella a ogni aggiornamento del plugin.
fn mark() -> PathBuf {
    config::folder().join("collegamento.txt")
}

pub fn present() -> bool {
    mark().exists()
}

#[cfg(not(windows))]
pub fn create_new_item(_only_if_exists: bool) -> Result<(), String> {
    Err("La voce nel menu Start esiste solo su Windows.".into())
}

/// Dopo un aggiornamento corregge la voce. Se l'utente l'ha eliminata non la ricrea.
pub fn refresh() {
    let Ok(before) = std::fs::read_to_string(mark()) else { return };
    let unix_now = std::env::current_exe().unwrap_or_default();
    if before != unix_now.to_string_lossy() {
        let _ = create_new_item(true);
    }
}

#[cfg(windows)]
pub fn create_new_item(only_if_exists: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const DRAWING: &[u8] = include_bytes!("../icone/equilibrio-256.png");
    const CREATE: &str = r#"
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
    let home = config::folder();
    std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    // Un'icona con un solo disegno: intestazione, voce di 16 byte, PNG da 256 pixel (scritto come 0).
    let mut ico = vec![0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0];
    ico.extend((DRAWING.len() as u32).to_le_bytes());
    ico.extend(22u32.to_le_bytes());
    ico.extend(DRAWING);
    std::fs::write(home.join("guardiano.ico"), ico).map_err(|e| e.to_string())?;
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let o = Command::new(crate::firewall::powershell())
        .args(["-NoProfile", "-NonInteractive", "-Command", CREATE])
        .env("GUARDIANO_PROGRAMMA", &program)
        .env("GUARDIANO_CASA", &home)
        .env("GUARDIANO_SOLO_SE_ESISTE", only_if_exists.to_string())
        .stdin(Stdio::null())
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .map_err(|e| format!("Non riesco a creare la voce nel menu Start: {e}"))?;
    match o.status.code() {
        Some(0) => config::write_whole(&mark(), &program.to_string_lossy()).map_err(|e| e.to_string()),
        Some(3) => std::fs::remove_file(mark()).map_err(|e| e.to_string()),
        _ => Err(format!("Non riesco a creare la voce nel menu Start: {}", String::from_utf8_lossy(&o.stderr).trim())),
    }
}
