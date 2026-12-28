//! Prova un modello con tetti di RAM sempre più bassi e contesti sempre più grandi,
//! e ricava i valori da consigliare. Parte solo dalla plancia o dal comando `taratura`.
use crate::config::{self, Config, Preferenza};
use crate::decisione::{self, Livello};
use crate::modello::{self, Esito, Richiesta};
use crate::{hardware, limiti, motore};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use std::{fs, thread};

const TETTI_GB: [f64; 6] = [10.0, 8.0, 6.0, 4.0, 3.0, 2.0];
const CONTESTI: [u32; 3] = [8192, 16384, 32768];
const TOKEN_DI_PROVA: u32 = 300;
/// Sotto questa quota della velocità migliore il modello è rallentato.
const VELOCITA_MINIMA: f64 = 0.95;
/// Letture dall'SSD accettate, in MB ogni 1000 token.
const LETTURE_MASSIME: f64 = 500.0;
/// Quota del contesto occupata dal testo di prova.
const RIEMPIMENTO: f64 = 0.6;
/// Memoria video da lasciare libera, in MB.
const VRAM_DI_RISERVA: u32 = 512;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Misura {
    pub ram_gb: f64,
    pub contesto: u32,
    pub token_s: f64,
    /// MB letti dal disco del modello ogni 1000 token.
    pub letture_mb: Option<f64>,
    pub vram_mb: Option<u32>,
    pub gpu_temp: Option<u32>,
    /// Secondi per leggere la richiesta, prima di cominciare a scrivere.
    pub attesa_s: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Risultato {
    pub ram_gb: f64,
    pub contesto_massimo: u32,
    pub token_s: f64,
    pub letture_mb: Option<f64>,
    pub vram_mb: Option<u32>,
    pub quando: u64,
    /// All'inizio della prova. Con molta RAM libera Windows vi tiene una copia del modello.
    pub ram_libera_gb: Option<f64>,
    /// Dimensione del file: se cambia, il modello non è più quello provato.
    byte: u64,
    prove: Vec<Misura>,
}

fn file_stato() -> PathBuf {
    config::cartella().join("taratura.json")
}

fn file_ferma() -> PathBuf {
    config::cartella().join("taratura.ferma")
}

pub fn file_risultati() -> PathBuf {
    config::cartella().join("modelli-provati.json")
}

fn risultati() -> BTreeMap<String, Risultato> {
    fs::read_to_string(file_risultati()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn peso(modello: &str) -> u64 {
    fs::metadata(modello).map_or(0, |m| m.len())
}

pub fn risultato(modello: &str) -> Option<Risultato> {
    risultati().remove(modello).filter(|r| r.byte == peso(modello))
}

fn segna(v: Value) {
    let _ = config::scrivi_intero(&file_stato(), &v.to_string());
}

/// `in_uso` dice se qualcuno ha il turno: senza, una prova rimasta "in corso" è morta a metà.
pub fn stato(c: &Config, in_uso: bool) -> Value {
    let mut v: Value =
        fs::read_to_string(file_stato()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(json!({}));
    let ferma = |v: &Value| limiti::adesso().saturating_sub(v["ora"].as_u64().unwrap_or(0)) > 5;
    if v["in_corso"] == true && !in_uso && ferma(&v) {
        v = json!({"errore": "La prova si è interrotta."});
    }
    v["normale"] = json!(risultato(&c.modello_normale));
    v["leggero"] = json!(risultato(&c.modello_leggero));
    v
}

pub fn ferma() -> Result<(), String> {
    fs::write(file_ferma(), "").map_err(|e| e.to_string())
}

/// Byte letti dal disco che contiene il modello, da tutti i programmi: Windows non
/// attribuisce al processo le letture dei file mappati in memoria.
fn letti(modello: &Path) -> Option<u64> {
    let dischi = sysinfo::Disks::new_with_refreshed_list().ok()?;
    dischi
        .iter()
        .filter(|d| modello.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.usage().total_read_bytes)
}

fn regge(m: &Misura, migliore: f64) -> bool {
    m.token_s >= migliore * VELOCITA_MINIMA && m.letture_mb.is_none_or(|l| l <= LETTURE_MASSIME)
}

/// Il tetto più basso, scendendo dal più alto, prima del primo che rallenta.
fn tetto_consigliato(prove: &[Misura]) -> Option<Misura> {
    let migliore = prove.iter().map(|m| m.token_s).fold(0.0, f64::max);
    prove.iter().take_while(|m| regge(m, migliore)).last().copied()
}

fn richiesta(contesto: u32, riempi: bool) -> Richiesta {
    // Le cifre valgono un token ciascuna, quindi circa 13 a riga: si riempie il 60% del contesto.
    let righe = if riempi { contesto / 22 } else { 0 };
    let contesto = (0..righe).map(|i| format!("Voce {i}: {}\n", i * 7919 % 9973)).collect();
    Richiesta {
        compito: "Scrivi un racconto lungo e vario su un viaggio in montagna, senza ripeterti.".into(),
        contesto,
        max_token: Some(TOKEN_DI_PROVA),
        temperatura: Some(0.0),
        ..Richiesta::default()
    }
}

struct Prova<'a> {
    c: Config,
    livello: Livello,
    annulla: &'a AtomicBool,
}

impl Prova<'_> {
    fn modello(&self) -> &str {
        if self.livello == Livello::Leggero { &self.c.modello_leggero } else { &self.c.modello_normale }
    }

    fn genera(&self, c: &Config, riempi: bool) -> Result<Esito, String> {
        let e = modello::genera(c, &richiesta(c.contesto, riempi), self.annulla, |_, _| ())?;
        match &e.fermata {
            // La risposta è tagliata di proposito; un testo ripetitivo dà comunque la velocità.
            Some(f) if !["tagliato", "loop", "vuoto"].contains(&f.tipo) => Err(format!("Prova fermata: {}.", f.testo)),
            _ => Ok(e),
        }
    }

    /// Velocità, letture dal disco in MB ogni 1000 token e secondi di attesa.
    fn cronometra(&self, c: &Config, riempi: bool) -> Result<(f64, Option<f64>, f64), String> {
        let prima = letti(Path::new(self.modello()));
        let e = self.genera(c, riempi)?;
        let dopo = letti(Path::new(self.modello()));
        let token_s = e.token_s.filter(|v| *v > 0.0).ok_or("La velocità non è misurabile: risposta troppo breve.")?;
        let token = e.token.max(1) as f64;
        let letture = prima.zip(dopo).map(|(a, b)| b.saturating_sub(a) as f64 / 1_048_576.0 / token * 1000.0);
        Ok((token_s, letture, (e.secondi - token / token_s).max(0.0)))
    }

    /// Nessuna misura se il modello non parte con questo contesto.
    fn misura(&self, ram_gb: f64, contesto: u32) -> Result<Option<Misura>, String> {
        motore::spegni();
        thread::sleep(Duration::from_secs(1));
        let mut l = hardware::leggi_media();
        motore::completa(&mut l, false);
        let mut occupato = decisione::sofferenza(&self.c, &l);
        occupato.extend(decisione::grafica(&self.c, &l));
        if !occupato.is_empty() {
            return Err(format!("Il PC è in uso, riprova più tardi. {}.", occupato.join("; ")));
        }
        let c = Config { ram_normale_gb: ram_gb, ram_leggero_gb: ram_gb, contesto, ..self.c.clone() };
        let riempi = contesto > CONTESTI[0];
        let vram_mb = match motore::accendi_per_prova(&c, self.livello, self.annulla) {
            Err(_) if riempi && !self.annulla.load(Ordering::Relaxed) => return Ok(None),
            v => v?,
        };
        // La prima risposta carica il modello: si misura la seconda.
        self.genera(&c, false)?;
        let (mut token_s, mut letture_mb, attesa_s) = self.cronometra(&c, riempi)?;
        // Le letture possono essere di un altro programma: contano solo se si ripetono.
        if letture_mb.is_some_and(|l| l > LETTURE_MASSIME) {
            let (v, l, _) = self.cronometra(&c, riempi)?;
            token_s = token_s.max(v);
            letture_mb = l.zip(letture_mb).map(|(a, b)| a.min(b));
        }
        Ok(Some(Misura {
            ram_gb,
            contesto,
            token_s,
            letture_mb,
            vram_mb,
            gpu_temp: hardware::leggi().gpu_temp,
            attesa_s,
        }))
    }

    fn esegui(&self) -> Result<Risultato, String> {
        let ram_libera_gb = hardware::leggi().ram_libera_gb;
        let libera = ram_libera_gb.unwrap_or(f64::MAX) - self.c.ram_libera_min_gb;
        let tetti: Vec<f64> = TETTI_GB.into_iter().filter(|t| *t <= libera).collect();
        let totale = tetti.len() + CONTESTI.len() - 1;
        let nome = if self.livello == Livello::Leggero { "leggero" } else { "normale" };
        let passo = |n: usize, testo: String| {
            segna(json!({"in_corso": true, "modello": nome, "passo": n, "totale": totale, "testo": testo, "ora": limiti::adesso()}));
        };
        if tetti.is_empty() {
            return Err("Non c'è abbastanza RAM libera per la prova.".into());
        }
        let mut prove = vec![];
        for (i, ram) in tetti.iter().enumerate() {
            passo(i + 1, format!("tetto di {ram} GB"));
            prove.extend(self.misura(*ram, CONTESTI[0])?);
            // Se questo tetto rallenta, quelli più bassi non servono.
            let migliore = prove.iter().map(|m| m.token_s).fold(0.0, f64::max);
            if !regge(&prove[i], migliore) {
                break;
            }
        }
        let scelto = tetto_consigliato(&prove).ok_or_else(|| {
            let letture = prove.first().and_then(|m| m.letture_mb).unwrap_or(0.0);
            format!("Troppe letture dall'SSD: {letture:.0} MB ogni 1000 token. Chiudi i programmi che usano il disco e riprova.")
        })?;
        let mut contesto_massimo = CONTESTI[0];
        for (i, contesto) in CONTESTI.into_iter().enumerate().skip(1) {
            passo(tetti.len() + i, format!("contesto di {contesto} token"));
            let Some(m) = self.misura(scelto.ram_gb, contesto)? else { break };
            let l = hardware::leggi();
            let entra = l.vram_usata_mb.zip(l.vram_totale_mb).is_none_or(|(u, t)| u + VRAM_DI_RISERVA <= t);
            prove.push(m);
            // Con il contesto pieno l'attesa cresce: oltre il silenzio massimo il compito verrebbe fermato.
            let in_tempo = m.attesa_s / RIEMPIMENTO < self.c.secondi_senza_risposta as f64;
            if !entra || !in_tempo || m.letture_mb.is_some_and(|l| l > LETTURE_MASSIME) {
                break;
            }
            contesto_massimo = contesto;
        }
        if self.annulla.load(Ordering::Relaxed) {
            return Err("Prova annullata.".into());
        }
        motore::segna_vram(self.livello, scelto.vram_mb);
        Ok(Risultato {
            ram_gb: scelto.ram_gb,
            contesto_massimo,
            token_s: scelto.token_s,
            letture_mb: scelto.letture_mb,
            vram_mb: scelto.vram_mb,
            quando: limiti::adesso(),
            ram_libera_gb,
            byte: peso(self.modello()),
            prove,
        })
    }
}

fn prova(livello: Livello) -> Result<Risultato, String> {
    let c = config::leggi()?;
    if !motore::gestito(&c) || (livello == Livello::Leggero && c.modello_leggero.is_empty()) {
        return Err("Prima indica nella casella Qwen i percorsi di llama-server e del modello.".into());
    }
    if c.preferenza == Preferenza::Cloud {
        return Err("Hai scelto Sempre cloud: passa ad Automatico per fare la prova.".into());
    }
    let Some(_turno) = modello::aspetta_turno()? else {
        return Err("Qwen sta lavorando: riprova quando ha finito.".into());
    };
    if motore::caricato().is_none() && modello::pronto(&c).is_ok() {
        return Err("È acceso un modello avviato da un altro programma: fermalo e riprova.".into());
    }
    segna(json!({"in_corso": true, "testo": "preparazione", "ora": limiti::adesso()}));
    let _ = fs::remove_file(file_ferma());
    let annulla = Arc::new(AtomicBool::new(false));
    let a = annulla.clone();
    thread::spawn(move || {
        while !file_ferma().exists() {
            thread::sleep(Duration::from_millis(300));
        }
        a.store(true, Ordering::Relaxed);
    });
    let p = Prova { c, livello, annulla: &annulla };
    let r = p.esegui();
    motore::spegni();
    if annulla.load(Ordering::Relaxed) {
        let _ = fs::remove_file(file_ferma());
        return Err("Prova annullata.".into());
    }
    let r = r?;
    let mut tutti = risultati();
    tutti.insert(p.modello().to_string(), r.clone());
    let testo = serde_json::to_string_pretty(&tutti).map_err(|e| e.to_string())?;
    config::scrivi_intero(&file_risultati(), &testo).map_err(|e| e.to_string())?;
    Ok(r)
}

pub fn avvia(quale: &str) -> Result<Risultato, String> {
    let livello = match quale {
        "normale" => Livello::Normale,
        "leggero" => Livello::Leggero,
        _ => return Err("Indica quale modello provare: normale o leggero.".into()),
    };
    let r = prova(livello);
    segna(match &r {
        Ok(_) => json!({}),
        Err(e) => json!({"errore": e}),
    });
    r
}

#[cfg(test)]
mod prove {
    use super::*;

    fn m(ram_gb: f64, token_s: f64, letture: f64) -> Misura {
        Misura { ram_gb, contesto: 8192, token_s, letture_mb: Some(letture), vram_mb: None, gpu_temp: None, attesa_s: 0.0 }
    }

    #[test]
    fn sceglie_il_tetto_piu_basso_che_non_rallenta() {
        let t = |p: &[Misura]| tetto_consigliato(p).map(|m| m.ram_gb);
        assert_eq!(t(&[m(10.0, 47.0, 0.0), m(4.0, 46.5, 70.0), m(2.0, 30.0, 90.0)]), Some(4.0));
        // Troppe letture dall'SSD contano come un rallentamento.
        assert_eq!(t(&[m(10.0, 47.0, 0.0), m(4.0, 47.0, 2000.0), m(2.0, 47.0, 0.0)]), Some(10.0));
        assert_eq!(t(&[m(10.0, 47.0, 0.0), m(2.0, 47.0, 60.0)]), Some(2.0));
        assert_eq!(t(&[]), None);
    }

    #[test]
    fn la_richiesta_entra_nel_contesto() {
        for c in CONTESTI {
            let r = richiesta(c, true);
            // 13,1 token a riga, misurati con Qwen 4 e Qwen3.5.
            let token = r.contesto.lines().count() as f64 * 13.1 + f64::from(TOKEN_DI_PROVA);
            assert!((0.5..0.8).contains(&(token / f64::from(c))), "{c}: {token}");
        }
    }
}
