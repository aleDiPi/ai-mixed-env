//! Voce "Guardiano" nel menu Start, per aprire la plancia anche senza Claude.
use crate::{config, version};
use std::path::{Path, PathBuf};

/// Il programma a cui punta la voce: cambia cartella a ogni aggiornamento del plugin.
fn mark() -> PathBuf {
    config::folder().join("collegamento.txt")
}

/// La voce potrebbe essere stata eliminata da Windows: allora si può aggiungere di nuovo.
pub fn present() -> bool {
    mark().exists() && item().is_none_or(|f| f.exists())
}

fn item() -> Option<PathBuf> {
    let d = PathBuf::from(std::env::var_os("APPDATA")?);
    Some(d.join("Microsoft").join("Windows").join("Start Menu").join("Programs").join("Guardiano.lnk"))
}

#[derive(Debug, PartialEq)]
enum Refresh {
    Leave,
    /// Corregge la voce solo se c'è ancora.
    Update,
    /// Il programma di prima non c'è più. Aprendo una voce rotta, Windows propone di
    /// eliminarla: se manca non è detto che l'utente non la voglia, quindi si rimette.
    Restore,
}

/// Una copia di prova non deve prendersi la voce del plugin installato: quando la copia
/// viene cancellata, la voce resterebbe rotta.
fn what_to_do(before: &Path, now: &Path) -> Refresh {
    let Some(plugin) = version::plugin_folder(now) else { return Refresh::Leave };
    if before == now {
        Refresh::Leave
    } else if !before.exists() {
        Refresh::Restore
    } else if version::plugin_folder(before).is_none_or(|p| p == plugin) {
        Refresh::Update
    } else {
        Refresh::Leave
    }
}

#[cfg(not(windows))]
pub fn create_new_item(_only_if_exists: bool) -> Result<(), String> {
    Err("La voce nel menu Start esiste solo su Windows.".into())
}

/// Dopo un aggiornamento corregge la voce. Se l'utente l'ha eliminata quando funzionava non la ricrea.
pub fn refresh() {
    let Ok(before) = std::fs::read_to_string(mark()) else { return };
    let Ok(now) = std::env::current_exe() else { return };
    match what_to_do(Path::new(&before), &now) {
        Refresh::Leave => {}
        Refresh::Update => drop(create_new_item(true)),
        Refresh::Restore => drop(create_new_item(false)),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_installed_plugin_takes_the_item() {
        let d = std::env::temp_dir().join(format!("guardiano-voce-{}", std::process::id()));
        let program = |root: &str, v: &str| d.join(root).join("plugins").join("cache").join("m").join("team").join(v).join("server").join("g.exe");
        let (old, new, trial) = (program("vero", "0.6.5"), program("vero", "0.7.0"), program("prova", "0.7.0"));
        let compiled = d.join("target").join("release").join("g.exe");
        for f in [&old, &new, &trial, &compiled] {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "").unwrap();
        }
        assert_eq!(what_to_do(&old, &old), Refresh::Leave);
        assert_eq!(what_to_do(&old, &new), Refresh::Update);
        assert_eq!(what_to_do(&compiled, &new), Refresh::Update);
        // Una copia altrove e un programma appena compilato non si prendono la voce.
        assert_eq!(what_to_do(&old, &trial), Refresh::Leave);
        assert_eq!(what_to_do(&old, &compiled), Refresh::Leave);
        // La voce puntava a una copia cancellata: il plugin installato la rimette.
        std::fs::remove_file(&trial).unwrap();
        assert_eq!(what_to_do(&trial, &new), Refresh::Restore);
        assert_eq!(what_to_do(&trial, &compiled), Refresh::Leave);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
