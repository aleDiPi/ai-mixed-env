//! Token usati da Claude Code su questo PC e dal modello locale, ora per ora.
//! Per il cloud legge i registri di Claude Code: ne estrae solo identificativo, data e
//! consumo di ogni risposta. Il testo delle conversazioni viene saltato e mai salvato.
use crate::{config, limiti};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

const ORA: u64 = 3600;
/// Riprendendo una sessione Claude Code copia le risposte vecchie in un registro nuovo.
/// Dopo questi giorni si dimenticano gli identificativi e si ignorano le risposte più vecchie.
const GIORNI_RICORDATI: u64 = 60;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Token {
    /// Nuovi, cioè non presi dalla cache.
    pub entrata: u64,
    pub uscita: u64,
    pub cache_letta: u64,
    pub cache_scritta: u64,
}

impl Token {
    fn somma(&mut self, t: &Token) {
        self.entrata += t.entrata;
        self.uscita += t.uscita;
        self.cache_letta += t.cache_letta;
        self.cache_scritta += t.cache_scritta;
    }
}

/// La chiave è il numero di ore dal 1970: i giorni li decide la plancia, con il suo fuso orario.
type Ore = BTreeMap<u64, Token>;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Cloud {
    ore: Ore,
    /// Fin dove è già stato letto ogni registro.
    letti: BTreeMap<String, u64>,
    /// Per ogni risposta, l'ora e i token in uscita già contati.
    viste: BTreeMap<u64, (u64, u64)>,
}

#[derive(Deserialize)]
struct Riga {
    timestamp: Option<String>,
    message: Option<Messaggio>,
}

#[derive(Deserialize)]
struct Messaggio {
    id: Option<String>,
    model: Option<String>,
    usage: Option<Uso>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Uso {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
}

fn file_cloud() -> PathBuf {
    config::cartella().join("token-cloud.json")
}

fn file_locale() -> PathBuf {
    config::cartella().join("token-locale.json")
}

fn leggi<T: Default + for<'a> Deserialize<'a>>(f: &Path) -> T {
    fs::read_to_string(f).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Un solo programma alla volta aggiorna i conteggi.
fn blocco() -> Option<File> {
    fs::create_dir_all(config::cartella()).ok()?;
    File::options().create(true).truncate(false).write(true).open(config::cartella().join("token.lock")).ok()
}

/// Ora di una data come 2026-12-28T11:58:08.346Z, sempre in UTC.
fn ora_di(data: &str) -> Option<u64> {
    let n = |a: usize, b: usize| data.get(a..b)?.parse::<u64>().ok();
    let (anno, mese, giorno, ora) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?);
    if anno < 1970 || !(1..=12).contains(&mese) || !(1..=31).contains(&giorno) || ora > 23 || !data.ends_with('Z') {
        return None;
    }
    Some(giorni(anno, mese, giorno) * 24 + ora)
}

/// Giorni dal 1° gennaio 1970, per date valide da quell'anno in poi.
pub fn giorni(anno: u64, mese: u64, giorno: u64) -> u64 {
    // L'anno comincia a marzo: così il giorno in più cade alla fine.
    let (a, m) = if mese > 2 { (anno, mese - 3) } else { (anno - 1, mese + 9) };
    365 * a + a / 4 - a / 100 + a / 400 + (153 * m + 2) / 5 + giorno - 1 - 719_468
}

/// Sempre uguale per lo stesso testo, anche tra versioni diverse (FNV-1a).
fn impronta(t: &str) -> u64 {
    t.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

impl Cloud {
    fn riga(&mut self, r: Riga, minima: u64) {
        let (Some(ora), Some(m)) = (r.timestamp.as_deref().and_then(ora_di), r.message) else { return };
        let (Some(id), Some(u)) = (m.id, m.usage) else { return };
        if m.model.as_deref() == Some("<synthetic>") || ora < minima {
            return;
        }
        let uscita = u.output_tokens.unwrap_or(0);
        // La stessa risposta occupa più righe e le prime possono avere un'uscita parziale.
        let nuovi = match self.viste.get_mut(&impronta(&id)) {
            Some((_, contata)) => {
                let resto = uscita.saturating_sub(*contata);
                *contata += resto;
                Token { uscita: resto, ..Token::default() }
            }
            None => {
                self.viste.insert(impronta(&id), (ora, uscita));
                Token {
                    entrata: u.input_tokens.unwrap_or(0),
                    uscita,
                    cache_letta: u.cache_read_input_tokens.unwrap_or(0),
                    cache_scritta: u.cache_creation_input_tokens.unwrap_or(0),
                }
            }
        };
        self.ore.entry(ora).or_default().somma(&nuovi);
    }

    /// Legge le righe complete aggiunte dall'ultima volta.
    fn registro(&mut self, f: &Path, minima: u64) -> std::io::Result<()> {
        let nome = f.to_string_lossy().into_owned();
        let lungo = fs::metadata(f)?.len();
        let mut fatto = self.letti.get(&nome).copied().filter(|n| *n <= lungo).unwrap_or(0);
        if fatto < lungo {
            let mut file = File::open(f)?;
            file.seek(SeekFrom::Start(fatto))?;
            let mut r = BufReader::with_capacity(1 << 20, file);
            let mut riga = vec![];
            loop {
                riga.clear();
                let n = r.read_until(b'\n', &mut riga)?;
                if riga.last() != Some(&b'\n') {
                    break;
                }
                fatto += n as u64;
                if let Ok(v) = serde_json::from_slice(&riga) {
                    self.riga(v, minima);
                }
            }
        }
        self.letti.insert(nome, fatto);
        Ok(())
    }
}

fn registri(d: &Path, trovati: &mut Vec<PathBuf>) {
    for e in fs::read_dir(d).into_iter().flatten().flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => registri(&e.path(), trovati),
            Ok(t) if t.is_file() && e.path().extension().is_some_and(|x| x == "jsonl") => trovati.push(e.path()),
            _ => {}
        }
    }
}

fn cartella_claude() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(|| Some(std::env::home_dir()?.join(".claude")))
}

static CLOUD: Mutex<Option<Ore>> = Mutex::new(None);

/// Claude Code cancella i registri vecchi: ciò che è già contato resta nel totale.
pub fn aggiorna() {
    let Some(b) = blocco() else { return };
    let libero = b.try_lock().is_ok();
    let mut c: Cloud = leggi(&file_cloud());
    if libero {
        let mut trovati = vec![];
        if let Some(d) = cartella_claude() {
            registri(&d.join("projects"), &mut trovati);
        }
        let minima = if c.letti.is_empty() { 0 } else { (limiti::adesso() / ORA).saturating_sub(GIORNI_RICORDATI * 24) };
        let prima = c.letti.clone();
        for f in &trovati {
            let _ = c.registro(f, minima);
        }
        if c.letti != prima {
            c.letti.retain(|f, _| Path::new(f).exists());
            c.viste.retain(|_, (ora, _)| *ora >= minima);
            if let Ok(t) = serde_json::to_string(&c) {
                let _ = config::scrivi_intero(&file_cloud(), &t);
            }
        }
    }
    *CLOUD.lock().unwrap_or_else(|e| e.into_inner()) = Some(c.ore);
}

/// Finché la plancia è aperta.
pub fn segui() {
    loop {
        aggiorna();
        std::thread::sleep(Duration::from_secs(20));
    }
}

/// Aggiunge un compito del modello locale.
pub fn locale(t: &Token) {
    let Some(b) = blocco() else { return };
    if b.lock().is_ok() {
        let mut ore: Ore = leggi(&file_locale());
        ore.entry(limiti::adesso() / ORA).or_default().somma(t);
        if let Ok(t) = serde_json::to_string(&ore) {
            let _ = config::scrivi_intero(&file_locale(), &t);
        }
    }
}

fn riassunto(ore: &Ore, oggi: u64, settimana: u64) -> Value {
    let da = |inizio: u64| {
        let mut t = Token::default();
        ore.range(inizio / ORA..).for_each(|(_, x)| t.somma(x));
        t
    };
    json!({"oggi": da(oggi), "settimana": da(settimana), "totale": da(0), "dal": ore.keys().next().map(|o| o * ORA)})
}

/// `oggi` e `settimana` sono i secondi in cui comincia ogni periodo per chi guarda.
pub fn stato(oggi: u64, settimana: u64) -> Value {
    let cloud = CLOUD.lock().unwrap_or_else(|e| e.into_inner());
    json!({
        "cloud": cloud.as_ref().map(|o| riassunto(o, oggi, settimana)),
        "locale": riassunto(&leggi(&file_locale()), oggi, settimana),
    })
}

#[cfg(test)]
mod prove {
    use super::*;

    #[test]
    fn date() {
        assert_eq!(ora_di("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(ora_di("2024-02-29T23:59:59Z"), Some(1_709_251_199 / ORA));
        assert_eq!(ora_di("2026-12-28T11:58:08.346Z"), Some(1_798_459_088 / ORA));
        for x in ["", "ieri", "2026-13-01T00:00:00Z", "2026-12-28T11:58:08+01:00", "é026-12-28T11:58:08Z"] {
            assert_eq!(ora_di(x), None, "{x}");
        }
    }

    #[test]
    fn ogni_risposta_conta_una_volta() {
        let mut c = Cloud::default();
        let mut riga = |id: &str, uscita: u64, modello: &str| {
            let v = json!({"type": "assistant", "timestamp": "2026-12-28T11:58:08.346Z", "message": {"id": id, "model": modello,
                "content": [{"type": "text", "text": "privato"}],
                "usage": {"input_tokens": 3, "output_tokens": uscita, "cache_read_input_tokens": 100, "cache_creation_input_tokens": null}}});
            c.riga(serde_json::from_value(v).unwrap(), 0);
        };
        riga("a", 1, "claude");
        riga("a", 50, "claude");
        riga("a", 50, "claude");
        riga("b", 7, "claude");
        riga("c", 9, "<synthetic>");
        let atteso = Token { entrata: 6, uscita: 57, cache_letta: 200, cache_scritta: 0 };
        assert_eq!(c.ore.values().copied().collect::<Vec<_>>(), [atteso]);
        assert!(!serde_json::to_string(&c).unwrap().contains("privato"));
    }
}
