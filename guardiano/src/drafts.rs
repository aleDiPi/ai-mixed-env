//! Le bozze scritte dal modello locale restano sul PC solo finché servono. Claude le sposta nel
//! progetto; il Guardiano ricorda quelle rimaste e, dopo qualche giorno, cancella i testi mai usati.
//! Tocca solo i file che ha scritto lui nella cartella delle bozze e che nessuno ha modificato.
use crate::config::{self, Config};
use crate::{limits, paths};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::Path;

const KEEP: u64 = 7 * 86400;

#[derive(Debug, Serialize, Deserialize)]
struct Draft {
    #[serde(rename = "ora")]
    written_at: u64,
    #[serde(rename = "impronta")]
    fingerprint: u64,
    /// Un'immagine può averla chiesta l'utente per sé: resta finché non la toglie qualcuno.
    #[serde(rename = "immagine")]
    image: bool,
}

type Drafts = BTreeMap<String, Draft>;

/// FNV-1a: serve solo a capire se il file è cambiato.
fn fingerprint(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

fn edit<T>(f: impl FnOnce(&mut Drafts) -> T) -> Option<T> {
    let d = config::folder();
    fs::create_dir_all(&d).ok()?;
    let block = File::options().create(true).truncate(false).write(true).open(d.join("bozze.lock")).ok()?;
    block.lock().ok()?;
    let file = d.join("bozze.json");
    let before = fs::read_to_string(&file).unwrap_or_default();
    let mut v: Drafts = serde_json::from_str(&before).unwrap_or_default();
    let r = f(&mut v);
    let after = serde_json::to_string(&v).ok()?;
    if after != before && !(v.is_empty() && before.is_empty()) {
        config::write_whole(&file, &after).ok()?;
    }
    Some(r)
}

/// Da chiamare appena scritto il file. Le cartelle scelte dall'utente non sono bozze.
pub fn record(c: &Config, file: &Path, data: &[u8], image: bool) {
    if c.write_folders.is_empty() {
        let d = Draft { written_at: limits::unix_now(), fingerprint: fingerprint(data), image };
        edit(|v| v.insert(paths::show(file), d));
    }
}

/// Vero se la bozza va ancora ricordata.
fn keep(file: &Path, d: &Draft, time_now: u64) -> bool {
    // Spostata nel progetto, cancellata, o diventata un'altra cosa: non è più nostra.
    if !file.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return false;
    }
    if !fs::read(file).is_ok_and(|b| fingerprint(&b) == d.fingerprint) {
        return false;
    }
    d.image || time_now.saturating_sub(d.written_at) < KEEP || fs::remove_file(file).is_err()
}

/// Cancella le bozze scadute e dice quali aspettano ancora in questo progetto.
pub fn waiting() -> Vec<String> {
    let time_now = limits::unix_now();
    let here = config::project().canonicalize().map(|p| paths::show(&p)).unwrap_or_default();
    edit(|v| {
        v.retain(|f, d| keep(Path::new(f), d, time_now));
        v.keys().filter(|f| Path::new(f).starts_with(&here)).filter_map(|f| Some(Path::new(f).file_name()?.to_string_lossy().into_owned())).collect()
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_old_untouched_texts_disappear() {
        let d = std::env::temp_dir().join(format!("guardiano-bozze-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let f = d.join("a.py");
        let draft = |image| Draft { written_at: 1000, fingerprint: fingerprint(b"uno"), image };
        fs::write(&f, "uno").unwrap();
        assert!(keep(&f, &draft(false), 1000 + KEEP - 1) && f.exists());
        assert!(keep(&f, &draft(true), 1000 + KEEP) && f.exists());
        assert!(!keep(&f, &draft(false), 1000 + KEEP) && !f.exists());
        // Modificata da qualcuno: si dimentica, ma il file resta.
        fs::write(&f, "due").unwrap();
        assert!(!keep(&f, &draft(false), 1000 + KEEP) && f.exists());
        fs::remove_dir_all(&d).unwrap();
        assert!(!keep(&f, &draft(false), 1000));
    }
}
