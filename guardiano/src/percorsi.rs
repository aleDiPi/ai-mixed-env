//! Decide se un percorso sta dentro le cartelle scelte dall'utente.
use std::path::{Component, Path, PathBuf};

fn assoluto_senza_salti(p: &Path) -> bool {
    p.is_absolute() && !p.components().any(|c| matches!(c, Component::ParentDir))
}

/// Una cartella consentita deve esistere e non può essere un disco intero.
pub fn radice_valida(c: &str) -> Result<PathBuf, String> {
    let p = Path::new(c);
    if !assoluto_senza_salti(p) {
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

pub fn nome_consentito(n: &str) -> Result<(), String> {
    if n.starts_with('.') {
        return Err(format!("File e cartelle nascosti non sono consentiti: {n}"));
    }
    let base = n.split('.').next().unwrap_or("").trim_end().to_ascii_lowercase();
    let numerato = base.len() == 4
        && (base.starts_with("com") || base.starts_with("lpt"))
        && base.as_bytes()[3].is_ascii_digit();
    let riservato = matches!(base.as_str(), "con" | "prn" | "aux" | "nul") || numerato;
    if riservato || n.ends_with(['.', ' ']) || n.contains([':', '*', '?', '"', '<', '>', '|', '\0']) {
        return Err(format!("Nome non consentito: {n}"));
    }
    Ok(())
}

/// Restituisce il percorso reale se è consentito. Il file può non esistere ancora:
/// in quel caso si risolvono i collegamenti della parte che esiste già.
pub fn verifica(richiesto: &str, cartelle: &[String], scopo: &str) -> Result<PathBuf, String> {
    if cartelle.is_empty() {
        return Err(format!("Nessuna cartella consentita per {scopo}. L'utente può sceglierla nella plancia."));
    }
    let p = Path::new(richiesto);
    if !assoluto_senza_salti(p) {
        return Err(format!("Serve un percorso completo, senza \"..\": {richiesto}"));
    }
    let mut base = p.to_path_buf();
    let mut resto = vec![];
    // symlink_metadata vede anche i collegamenti rotti, che quindi non passano per file nuovi.
    while base.symlink_metadata().is_err() {
        let Some(n) = base.file_name() else { break };
        resto.push(n.to_os_string());
        if !base.pop() {
            break;
        }
    }
    let mut file = base.canonicalize().map_err(|e| format!("Percorso non leggibile: {richiesto} ({e})"))?;
    file.extend(resto.iter().rev());

    for c in cartelle {
        let Ok(radice) = radice_valida(c) else { continue };
        let Ok(rel) = file.strip_prefix(&radice) else { continue };
        if rel.as_os_str().is_empty() {
            continue;
        }
        for parte in rel.components() {
            let n = parte.as_os_str().to_str().ok_or("Nome non leggibile")?;
            nome_consentito(n)?;
        }
        return Ok(file);
    }
    Err(format!("Fuori dalle cartelle consentite per {scopo}: {richiesto}"))
}

/// Toglie il prefisso tecnico \\?\ che Windows aggiunge ai percorsi reali.
pub fn mostra(p: &Path) -> String {
    let s = p.display().to_string();
    match s.strip_prefix(r"\\?\") {
        Some(r) if !r.starts_with("UNC\\") => r.to_string(),
        _ => s,
    }
}
