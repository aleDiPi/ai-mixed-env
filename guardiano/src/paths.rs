//! Decide se un percorso sta dentro le cartelle scelte dall'utente.
use std::path::{Component, Path, PathBuf};

fn absolute_without_jumps(p: &Path) -> bool {
    p.is_absolute() && !p.components().any(|c| matches!(c, Component::ParentDir))
}

/// Una cartella consentita deve esistere e non può essere un disco intero.
pub fn valid_root(c: &str) -> Result<PathBuf, String> {
    let p = Path::new(c);
    if !absolute_without_jumps(p) {
        return Err(format!("Serve il percorso completo della cartella: {c}"));
    }
    let r = p.canonicalize().map_err(|_| format!("La cartella non esiste: {c}"))?;
    if !r.is_dir() {
        return Err(format!("Non è una cartella: {c}"));
    }
    if r.parent().is_none() {
        return Err(format!("Un disco intero non è consentito: {c}"));
    }
    Ok(r)
}

pub fn allowed_name(n: &str) -> Result<(), String> {
    if n.starts_with('.') {
        return Err(format!("File e cartelle nascosti non sono consentiti: {n}"));
    }
    let base = n.split('.').next().unwrap_or("").trim_end().to_ascii_lowercase();
    let numbered = base.len() == 4
        && (base.starts_with("com") || base.starts_with("lpt"))
        && base.as_bytes()[3].is_ascii_digit();
    let reserved_name = matches!(base.as_str(), "con" | "prn" | "aux" | "nul") || numbered;
    if reserved_name || n.ends_with(['.', ' ']) || n.contains([':', '*', '?', '"', '<', '>', '|', '\0']) {
        return Err(format!("Nome non consentito: {n}"));
    }
    Ok(())
}

/// Restituisce il percorso reale se è consentito. Il file può non esistere ancora:
/// in quel caso si risolvono i collegamenti della parte che esiste già.
pub fn verify(requested: &str, folders: &[String], purpose: &str) -> Result<PathBuf, String> {
    if folders.is_empty() {
        return Err(format!("Nessuna cartella consentita per {purpose}. L'utente può sceglierla nella plancia."));
    }
    let mut base = complete(requested, &folders[0]);
    if !absolute_without_jumps(&base) {
        return Err(format!("Serve il nome del file o un percorso completo, senza \"..\": {requested}"));
    }
    let mut rest = vec![];
    // symlink_metadata vede anche i collegamenti rotti, che quindi non passano per file nuovi.
    while base.symlink_metadata().is_err() {
        let Some(n) = base.file_name() else { break };
        rest.push(n.to_os_string());
        if !base.pop() {
            break;
        }
    }
    let mut file = base.canonicalize().map_err(|e| format!("Percorso non leggibile: {requested} ({e})"))?;
    file.extend(rest.iter().rev());

    for c in folders {
        let Ok(root) = valid_root(c) else { continue };
        let Ok(relative) = file.strip_prefix(&root) else { continue };
        if relative.as_os_str().is_empty() {
            continue;
        }
        for start_from in relative.components() {
            let n = start_from.as_os_str().to_str().ok_or("Nome non leggibile")?;
            allowed_name(n)?;
        }
        return Ok(file);
    }
    Err(format!("Fuori dalle cartelle consentite per {purpose}: {requested}. Consentite: {}. Basta anche il solo nome del file.", folders.join(", ")))
}

/// Come `verifica`, ma un percorso relativo indica il primo file che esiste tra le cartelle.
pub fn to_read(requested: &str, folders: &[String]) -> Result<PathBuf, String> {
    let found = folders.iter().map(|c| complete(requested, c)).find(|p| p.is_file());
    let chosen = found.as_deref().and_then(Path::to_str).unwrap_or(requested);
    verify(chosen, folders, "la lettura")
}

/// Un nome senza percorso finisce nella prima cartella consentita: "faro.png" e
/// "bozze/faro.png" indicano lo stesso file dentro bozze.
fn complete(requested: &str, folder: &str) -> PathBuf {
    let (p, c) = (Path::new(requested), Path::new(folder));
    if requested.is_empty() || !p.components().all(|x| matches!(x, Component::Normal(_))) {
        return p.to_path_buf();
    }
    let internal = c.file_name().and_then(|n| p.strip_prefix(n).ok()).filter(|r| !r.as_os_str().is_empty());
    c.join(internal.unwrap_or(p))
}

/// Toglie il prefisso tecnico \\?\ che Windows aggiunge ai percorsi reali.
pub fn show(p: &Path) -> String {
    let s = p.display().to_string();
    match s.strip_prefix(r"\\?\") {
        Some(r) if !r.starts_with("UNC\\") => r.to_string(),
        _ => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_without_path() {
        let c = if cfg!(windows) { r"C:\lavoro\bozze" } else { "/lavoro/bozze" };
        let inside = |n: &str| Path::new(c).join(n);
        assert_eq!(complete("faro.png", c), inside("faro.png"));
        assert_eq!(complete("bozze/faro.png", c), inside("faro.png"));
        assert_eq!(complete("src/faro.png", c), inside("src").join("faro.png"));
        assert_eq!(complete("bozze", c), inside("bozze"));
        assert_eq!(complete("../faro.png", c), Path::new("../faro.png"));
        assert_eq!(complete("", c), Path::new(""));
        #[cfg(windows)]
        assert_eq!(complete(r"C:faro.png", c), Path::new(r"C:faro.png"));
    }
}
