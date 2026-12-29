//! Token usati da Claude Code su questo PC e dal modello locale, ora per ora.
//! Per il cloud legge i registri di Claude Code: ne estrae solo identificativo, data e
//! consumo di ogni risposta. Il testo delle conversazioni viene saltato e mai salvato.
use crate::{config, limits};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

const CURRENT_HOUR: u64 = 3600;
/// Riprendendo una sessione Claude Code copia le risposte vecchie in un registro nuovo.
/// Dopo questi giorni si dimenticano gli identificativi e si ignorano le risposte più vecchie.
const REMEMBERED_DAYS: u64 = 60;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Token {
    /// Nuovi, cioè non presi dalla cache.
    #[serde(rename = "entrata")]
    pub input: u64,
    #[serde(rename = "uscita")]
    pub output_text: u64,
    #[serde(rename = "cache_letta")]
    pub cache_read: u64,
    #[serde(rename = "cache_scritta")]
    pub cache_written: u64,
}

impl Token {
    fn add_all(&mut self, t: &Token) {
        self.input += t.input;
        self.output_text += t.output_text;
        self.cache_read += t.cache_read;
        self.cache_written += t.cache_written;
    }
}

/// La chiave è il numero di ore dal 1970: i giorni li decide la plancia, con il suo fuso orario.
type Hours = BTreeMap<u64, Token>;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Cloud {
    #[serde(rename = "ore")]
    hours: Hours,
    /// Fin dove è già stato letto ogni registro.
    #[serde(rename = "letti")]
    read_items: BTreeMap<String, u64>,
    /// Per ogni risposta, l'ora e i token in uscita già contati.
    #[serde(rename = "viste")]
    seen: BTreeMap<u64, (u64, u64)>,
}

#[derive(Deserialize)]
struct Line {
    timestamp: Option<String>,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: Option<Usage>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Usage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
}

fn file_cloud() -> PathBuf {
    config::folder().join("token-cloud.json")
}

fn local_file() -> PathBuf {
    config::folder().join("token-locale.json")
}

fn read_current<T: Default + for<'a> Deserialize<'a>>(f: &Path) -> T {
    fs::read_to_string(f).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Un solo programma alla volta aggiorna i conteggi.
fn block() -> Option<File> {
    fs::create_dir_all(config::folder()).ok()?;
    File::options().create(true).truncate(false).write(true).open(config::folder().join("token.lock")).ok()
}

/// Ora di una data come 2026-12-28T11:58:08.346Z, sempre in UTC.
fn hour_of(date_text: &str) -> Option<u64> {
    let n = |a: usize, b: usize| date_text.get(a..b)?.parse::<u64>().ok();
    let (year, month, day, time_now) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?);
    if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) || time_now > 23 || !date_text.ends_with('Z') {
        return None;
    }
    Some(days(year, month, day) * 24 + time_now)
}

/// Giorni dal 1° gennaio 1970, per date valide da quell'anno in poi.
pub fn days(year: u64, month: u64, day: u64) -> u64 {
    // L'anno comincia a marzo: così il giorno in più cade alla fine.
    let (a, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    365 * a + a / 4 - a / 100 + a / 400 + (153 * m + 2) / 5 + day - 1 - 719_468
}

/// Sempre uguale per lo stesso testo, anche tra versioni diverse (FNV-1a).
fn fingerprint(t: &str) -> u64 {
    t.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

impl Cloud {
    fn line_text(&mut self, r: Line, minimum: u64) {
        let (Some(time_now), Some(m)) = (r.timestamp.as_deref().and_then(hour_of), r.message) else { return };
        let (Some(id), Some(u)) = (m.id, m.usage) else { return };
        if m.model.as_deref() == Some("<synthetic>") || time_now < minimum {
            return;
        }
        let output_text = u.output_tokens.unwrap_or(0);
        // La stessa risposta occupa più righe e le prime possono avere un'uscita parziale.
        let new_ones = match self.seen.get_mut(&fingerprint(&id)) {
            Some((_, counted)) => {
                let rest = output_text.saturating_sub(*counted);
                *counted += rest;
                Token { output_text: rest, ..Token::default() }
            }
            None => {
                self.seen.insert(fingerprint(&id), (time_now, output_text));
                Token {
                    input: u.input_tokens.unwrap_or(0),
                    output_text,
                    cache_read: u.cache_read_input_tokens.unwrap_or(0),
                    cache_written: u.cache_creation_input_tokens.unwrap_or(0),
                }
            }
        };
        self.hours.entry(time_now).or_default().add_all(&new_ones);
    }

    /// Legge le righe complete aggiunte dall'ultima volta.
    fn log_store(&mut self, f: &Path, minimum: u64) -> std::io::Result<()> {
        let name = f.to_string_lossy().into_owned();
        let long = fs::metadata(f)?.len();
        let mut is_finished_now = self.read_items.get(&name).copied().filter(|n| *n <= long).unwrap_or(0);
        if is_finished_now < long {
            let mut file = File::open(f)?;
            file.seek(SeekFrom::Start(is_finished_now))?;
            let mut r = BufReader::with_capacity(1 << 20, file);
            let mut line_text = vec![];
            loop {
                line_text.clear();
                let n = r.read_until(b'\n', &mut line_text)?;
                if line_text.last() != Some(&b'\n') {
                    break;
                }
                is_finished_now += n as u64;
                if let Ok(v) = serde_json::from_slice(&line_text) {
                    self.line_text(v, minimum);
                }
            }
        }
        self.read_items.insert(name, is_finished_now);
        Ok(())
    }
}

fn logs(d: &Path, found_items: &mut Vec<PathBuf>) {
    for e in fs::read_dir(d).into_iter().flatten().flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => logs(&e.path(), found_items),
            Ok(t) if t.is_file() && e.path().extension().is_some_and(|x| x == "jsonl") => found_items.push(e.path()),
            _ => {}
        }
    }
}

fn claude_folder() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(|| Some(std::env::home_dir()?.join(".claude")))
}

static CLOUD: Mutex<Option<Hours>> = Mutex::new(None);

/// Claude Code cancella i registri vecchi: ciò che è già contato resta nel totale.
pub fn refresh() {
    let Some(b) = block() else { return };
    let is_free = b.try_lock().is_ok();
    let mut c: Cloud = read_current(&file_cloud());
    if is_free {
        let mut found_items = vec![];
        if let Some(d) = claude_folder() {
            logs(&d.join("projects"), &mut found_items);
        }
        let minimum = if c.read_items.is_empty() { 0 } else { (limits::unix_now() / CURRENT_HOUR).saturating_sub(REMEMBERED_DAYS * 24) };
        let before = c.read_items.clone();
        for f in &found_items {
            let _ = c.log_store(f, minimum);
        }
        if c.read_items != before {
            c.read_items.retain(|f, _| Path::new(f).exists());
            c.seen.retain(|_, (time_now, _)| *time_now >= minimum);
            if let Ok(t) = serde_json::to_string(&c) {
                let _ = config::write_whole(&file_cloud(), &t);
            }
        }
    }
    *CLOUD.lock().unwrap_or_else(|e| e.into_inner()) = Some(c.hours);
}

/// Finché la plancia è aperta.
pub fn follow() {
    loop {
        refresh();
        std::thread::sleep(Duration::from_secs(20));
    }
}

/// Aggiunge un compito del modello locale.
pub fn local(t: &Token) {
    let Some(b) = block() else { return };
    if b.lock().is_ok() {
        let mut hours: Hours = read_current(&local_file());
        hours.entry(limits::unix_now() / CURRENT_HOUR).or_default().add_all(t);
        if let Ok(t) = serde_json::to_string(&hours) {
            let _ = config::write_whole(&local_file(), &t);
        }
    }
}

fn summary(hours: &Hours, today: u64, week: u64) -> Value {
    let from_pos = |started: u64| {
        let mut t = Token::default();
        hours.range(started / CURRENT_HOUR..).for_each(|(_, x)| t.add_all(x));
        t
    };
    json!({"oggi": from_pos(today), "settimana": from_pos(week), "totale": from_pos(0), "dal": hours.keys().next().map(|o| o * CURRENT_HOUR)})
}

/// `oggi` e `settimana` sono i secondi in cui comincia ogni periodo per chi guarda.
pub fn state(today: u64, week: u64) -> Value {
    let cloud = CLOUD.lock().unwrap_or_else(|e| e.into_inner());
    json!({
        "cloud": cloud.as_ref().map(|o| summary(o, today, week)),
        "locale": summary(&read_current(&local_file()), today, week),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date() {
        assert_eq!(hour_of("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(hour_of("2024-02-29T23:59:59Z"), Some(1_709_251_199 / CURRENT_HOUR));
        assert_eq!(hour_of("2026-12-28T11:58:08.346Z"), Some(1_798_459_088 / CURRENT_HOUR));
        for x in ["", "ieri", "2026-13-01T00:00:00Z", "2026-12-28T11:58:08+01:00", "é026-12-28T11:58:08Z"] {
            assert_eq!(hour_of(x), None, "{x}");
        }
    }

    #[test]
    fn every_answer_counts_once() {
        let mut c = Cloud::default();
        let mut line_text = |id: &str, output_text: u64, model: &str| {
            let v = json!({"type": "assistant", "timestamp": "2026-12-28T11:58:08.346Z", "message": {"id": id, "model": model,
                "content": [{"type": "text", "text": "privato"}],
                "usage": {"input_tokens": 3, "output_tokens": output_text, "cache_read_input_tokens": 100, "cache_creation_input_tokens": null}}});
            c.line_text(serde_json::from_value(v).unwrap(), 0);
        };
        line_text("a", 1, "claude");
        line_text("a", 50, "claude");
        line_text("a", 50, "claude");
        line_text("b", 7, "claude");
        line_text("c", 9, "<synthetic>");
        let expected = Token { input: 6, output_text: 57, cache_read: 200, cache_written: 0 };
        assert_eq!(c.hours.values().copied().collect::<Vec<_>>(), [expected]);
        assert!(!serde_json::to_string(&c).unwrap().contains("privato"));
    }
}
