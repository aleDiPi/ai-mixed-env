//! Coda dei compiti locali. Ne gira uno solo alla volta, di testo o di immagini, e
//! l'ordine lo decide il Regista. Le immagini passano avanti: Claude non le genera.
use crate::{config, elenco, immagini, limiti, modello, percorsi};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Ogni sessione dà segno di vita ogni 5 secondi: dopo questi è considerata chiusa.
const SILENZIO: u64 = 20;
const SEGNO: u64 = 5;
/// Se il PC non è adatto si riprova dopo questi secondi. Intanto passano gli altri lavori.
const RIPROVA: u64 = 5;
const FINITI_RICORDATI: usize = 20;
const IN_ATTESA_MASSIMO: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tipo {
    Testo,
    Immagine,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Stato {
    Attesa,
    InCorso,
    Riuscito,
    Fallito,
    Annullato,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Lavoro {
    id: u64,
    tipo: Tipo,
    /// Il nome del file da creare.
    titolo: String,
    progetto: String,
    priorita: i64,
    stato: Stato,
    /// Perché aspetta, oppure com'è finito.
    nota: String,
    /// Ultimo segno di vita di chi lo sta eseguendo.
    vivo: u64,
    /// Non prima di quest'ora.
    #[serde(default)]
    dopo: u64,
    /// La richiesta: si cancella appena il lavoro finisce.
    argomenti: Option<Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Coda {
    ultimo: u64,
    lavori: Vec<Lavoro>,
    /// I progetti con una sessione di Claude aperta e la sua ultima notizia.
    aperti: BTreeMap<String, u64>,
}

/// Che cosa impedisce di eseguire questo tipo di compito, a prescindere dal PC.
fn manca(tipo: Tipo) -> Option<&'static str> {
    match tipo {
        Tipo::Testo => None,
        Tipo::Immagine if config::leggi().is_ok_and(|c| immagini::installato(&c)) => None,
        Tipo::Immagine => Some("nessun modello per le immagini installato"),
    }
}

impl Coda {
    /// Prima le immagini, poi la priorità scelta dal Regista, poi l'ordine di arrivo.
    /// Tenere insieme i compiti dello stesso tipo riduce anche i cambi di modello.
    fn prossimo(&self, ora: u64, manca: fn(Tipo) -> Option<&'static str>) -> Option<&Lavoro> {
        self.lavori
            .iter()
            .filter(|l| l.stato == Stato::Attesa && l.dopo <= ora && manca(l.tipo).is_none())
            .filter(|l| self.aperti.get(&l.progetto).is_some_and(|v| ora.saturating_sub(*v) <= SILENZIO))
            .min_by_key(|l| (l.tipo != Tipo::Immagine, -l.priorita, l.id))
    }

    /// Un lavoro rimasto a metà torna in attesa, quelli finiti da tempo si dimenticano.
    fn riordina(&mut self, ora: u64) {
        for l in &mut self.lavori {
            if l.stato == Stato::InCorso && ora.saturating_sub(l.vivo) > SILENZIO {
                l.stato = Stato::Attesa;
                l.nota = "la sessione che lo eseguiva si è chiusa".into();
            }
        }
        let aperto = |l: &Lavoro| matches!(l.stato, Stato::Attesa | Stato::InCorso);
        let mut finiti = self.lavori.iter().filter(|l| !aperto(l)).count();
        self.lavori.retain(|l| {
            let via = !aperto(l) && finiti > FINITI_RICORDATI;
            finiti -= usize::from(via);
            !via
        });
        self.aperti.retain(|_, v| ora.saturating_sub(*v) <= SILENZIO);
    }

    fn cerca(&mut self, id: u64) -> Option<&mut Lavoro> {
        self.lavori.iter_mut().find(|l| l.id == id)
    }
}

fn file() -> PathBuf {
    config::cartella().join("coda.json")
}

fn leggi() -> Coda {
    fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Una modifica alla volta, anche tra sessioni diverse.
fn modifica<T>(f: impl FnOnce(&mut Coda, u64) -> T) -> Result<T, String> {
    let d = config::cartella();
    fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let blocco = File::options().create(true).truncate(false).write(true).open(d.join("coda.lock")).map_err(|e| e.to_string())?;
    blocco.lock().map_err(|e| e.to_string())?;
    let mut c = leggi();
    let ora = limiti::adesso();
    c.riordina(ora);
    let r = f(&mut c, ora);
    let testo = serde_json::to_string(&c).map_err(|e| e.to_string())?;
    config::scrivi_intero(&file(), &testo).map_err(|e| format!("Non riesco a salvare la coda: {e}"))?;
    Ok(r)
}

fn progetto() -> String {
    percorsi::mostra(&config::progetto())
}

pub fn aggiungi(mut argomenti: Value) -> Result<String, String> {
    let c = config::leggi()?;
    config::prepara_bozze(&c)?;
    let tipo: Tipo = serde_json::from_value(argomenti["tipo"].take()).map_err(|_| "Il tipo è testo o immagine.")?;
    let priorita = argomenti["priorita"].as_i64().unwrap_or(0).clamp(-100, 100);
    if argomenti["compito"].as_str().is_none_or(|c| c.trim().is_empty()) {
        return Err("Manca il compito.".into());
    }
    let f = percorsi::verifica(argomenti["file"].as_str().unwrap_or(""), &c.per_scrivere(), "la scrittura")?;
    if f.exists() && argomenti["sovrascrivi"] != true {
        return Err(format!("Il file esiste già: {}", percorsi::mostra(&f)));
    }
    if tipo == Tipo::Immagine {
        let r: immagini::Richiesta = serde_json::from_value(argomenti.clone()).map_err(|e| format!("Argomenti non validi: {e}"))?;
        r.verifica()?;
        if !r.modello.is_empty() {
            c.scegli(&r.modello, elenco::Tipo::Immagini)?;
        }
    } else if let Some(m) = argomenti["modello"].as_str().filter(|m| !m.is_empty()) {
        c.scegli(m, elenco::Tipo::Testo)?;
    }
    if let Some(o) = argomenti.as_object_mut() {
        o.remove("tipo");
        o.remove("priorita");
    }
    let titolo = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let nota = manca(tipo).unwrap_or("").to_string();
    let progetto = progetto();
    modifica(|c, _| {
        if c.lavori.iter().filter(|l| l.stato == Stato::Attesa).count() >= IN_ATTESA_MASSIMO {
            return Err("La coda è piena.".to_string());
        }
        c.ultimo += 1;
        let id = c.ultimo;
        let avviso = if nota.is_empty() { String::new() } else { format!(" Per ora aspetta: {nota}.") };
        c.lavori.push(Lavoro { id, tipo, titolo, progetto, priorita, stato: Stato::Attesa, nota, vivo: 0, dopo: 0, argomenti: Some(argomenti) });
        Ok(format!("In coda con il numero {id}.{avviso} Segui l'esito con lo strumento coda."))
    })?
}

pub fn annulla(id: u64) -> Result<(), String> {
    modifica(|c, _| match c.cerca(id).filter(|l| matches!(l.stato, Stato::Attesa | Stato::InCorso)) {
        Some(l) => {
            l.stato = Stato::Annullato;
            l.nota = "tolto dalla coda".into();
            l.argomenti = None;
            Ok(())
        }
        None => Err(format!("Il numero {id} non è in coda.")),
    })?
}

fn elenco() -> String {
    let (c, qui) = (leggi(), progetto());
    let mut righe: Vec<String> = c
        .lavori
        .iter()
        .filter(|l| l.progetto == qui)
        .map(|l| {
            let stato = match l.stato {
                Stato::Attesa => "in attesa",
                Stato::InCorso => "in corso",
                Stato::Riuscito => "riuscito",
                Stato::Fallito => "FALLITO",
                Stato::Annullato => "annullato",
            };
            let nota = if l.nota.is_empty() { String::new() } else { format!(": {}", l.nota) };
            format!("{} {}, {stato}{nota}", l.id, l.titolo)
        })
        .collect();
    let altri = c.lavori.iter().filter(|l| l.progetto != qui && matches!(l.stato, Stato::Attesa | Stato::InCorso)).count();
    if altri > 0 {
        righe.push(format!("Altri progetti: {altri} in coda."));
    }
    if righe.is_empty() { "La coda è vuota.".into() } else { righe.join("\n") }
}

/// Mostra la coda. Con `aspetta_secondi` risponde appena finisce un lavoro di questo progetto.
pub fn mostra(argomenti: &Value, ferma: &AtomicBool) -> Result<String, String> {
    if let Some(id) = argomenti["annulla"].as_u64() {
        annulla(id)?;
    }
    let attesa = Duration::from_secs(argomenti["aspetta_secondi"].as_u64().unwrap_or(0).min(300));
    let (inizio, qui) = (Instant::now(), progetto());
    let aperti = || {
        let mio = |l: &&Lavoro| l.progetto == qui && matches!(l.stato, Stato::Attesa | Stato::InCorso) && manca(l.tipo).is_none();
        leggi().lavori.iter().filter(mio).map(|l| l.id).collect::<Vec<_>>()
    };
    let prima = aperti();
    while !prima.is_empty() && inizio.elapsed() < attesa && !ferma.load(Ordering::Relaxed) {
        let adesso = aperti();
        if prima.iter().any(|id| !adesso.contains(id)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    Ok(elenco())
}

/// Quello che serve alla plancia: mai il contenuto delle richieste.
pub fn stato() -> Value {
    let c = leggi();
    let ora = limiti::adesso();
    let mut aperti: Vec<&Lavoro> = c.lavori.iter().filter(|l| matches!(l.stato, Stato::Attesa | Stato::InCorso)).collect();
    aperti.sort_by_key(|l| (l.stato != Stato::InCorso, l.tipo != Tipo::Immagine, -l.priorita, l.id));
    let voce = |l: &&Lavoro| {
        let chiuso = l.stato == Stato::Attesa && c.aperti.get(&l.progetto).is_none_or(|v| ora.saturating_sub(*v) > SILENZIO);
        let nota = if chiuso { "riparte quando riapri Claude nel suo progetto" } else { &l.nota };
        json!({"id": l.id, "titolo": l.titolo, "tipo": l.tipo, "in_corso": l.stato == Stato::InCorso, "nota": nota})
    };
    aperti.iter().map(voce).collect()
}

/// Un'immagine pronta a partire passa avanti anche ai compiti affidati fuori dalla coda.
pub fn precedenza() -> bool {
    leggi().prossimo(limiti::adesso(), manca).is_some_and(|l| l.tipo == Tipo::Immagine)
}

/// Esegue i lavori di questo progetto quando arriva il loro turno. `pronto` dice perché
/// il modello locale non può lavorare adesso; `esegui` fa il lavoro, a turno già preso.
pub fn lavora(
    pronto: impl Fn(Tipo) -> Result<(), String>,
    esegui: impl Fn(Tipo, Value, &AtomicBool) -> Result<String, String> + Sync,
    chiusura: &AtomicBool,
) {
    let qui = progetto();
    while !chiusura.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(500));
        let ora = limiti::adesso();
        let c = leggi();
        if !c.lavori.iter().any(|l| l.progetto == qui && matches!(l.stato, Stato::Attesa | Stato::InCorso)) {
            continue;
        }
        if c.aperti.get(&qui).is_none_or(|v| ora.saturating_sub(*v) >= SEGNO) {
            let _ = modifica(|c, ora| c.aperti.insert(qui.clone(), ora));
        }
        let Some(id) = leggi().prossimo(ora, manca).filter(|l| l.progetto == qui).cloned() else { continue };
        let (id, tipo) = (id.id, id.tipo);
        if modello::prenotato() {
            continue;
        }
        let Ok(Some(_turno)) = modello::prendi_turno() else { continue };
        if let Err(motivo) = pronto(tipo) {
            let _ = modifica(|c, ora| c.cerca(id).filter(|l| l.stato == Stato::Attesa).map(|l| (l.nota, l.dopo) = (motivo, ora + RIPROVA)));
            continue;
        }
        // Nel frattempo può essere stato tolto, o può essere arrivata un'immagine.
        let preso = modifica(|c, ora| {
            c.prossimo(ora, manca).filter(|l| l.id == id)?;
            let l = c.cerca(id)?;
            (l.stato, l.vivo, l.nota) = (Stato::InCorso, ora, String::new());
            l.argomenti.clone()
        });
        let Ok(Some(argomenti)) = preso else { continue };
        let (ferma, finito) = (AtomicBool::new(false), AtomicBool::new(false));
        let esito = std::thread::scope(|s| {
            s.spawn(|| {
                let (mut segno, mut ultimo_passo) = (Instant::now(), String::new());
                while !finito.load(Ordering::Relaxed) {
                    let tolto = !leggi().lavori.iter().any(|l| l.id == id && l.stato == Stato::InCorso);
                    if tolto || chiusura.load(Ordering::Relaxed) {
                        ferma.store(true, Ordering::Relaxed);
                    }
                    let passo = immagini::avanzamento();
                    if segno.elapsed().as_secs() >= SEGNO || passo != ultimo_passo {
                        ultimo_passo.clone_from(&passo);
                        segno = Instant::now();
                        let _ = modifica(|c, ora| {
                            c.aperti.insert(qui.clone(), ora);
                            c.cerca(id).filter(|l| l.stato == Stato::InCorso).map(|l| (l.vivo, l.nota) = (ora, passo))
                        });
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
            });
            let r = esegui(tipo, argomenti, &ferma);
            finito.store(true, Ordering::Relaxed);
            r
        });
        let _ = modifica(|c, _| {
            let Some(l) = c.cerca(id).filter(|l| l.stato == Stato::InCorso) else { return };
            // Interrotto dal PC, dall'utente o dalla chiusura: non è colpa del compito, riproverà.
            let riprova = chiusura.load(Ordering::Relaxed)
                || esito.as_ref().is_err_and(|e| e.starts_with("FERMATO (hardware)") || e.starts_with("FERMATO (utente)"));
            l.stato = match esito {
                _ if riprova => Stato::Attesa,
                Ok(_) => Stato::Riuscito,
                Err(_) => Stato::Fallito,
            };
            l.nota = if riprova { "interrotto, riproverà".into() } else { esito.unwrap_or_else(|e| e) };
            if !riprova {
                l.argomenti = None;
            }
        });
    }
}

#[cfg(test)]
mod prove {
    use super::*;

    fn l(id: u64, tipo: Tipo, priorita: i64, progetto: &str) -> Lavoro {
        Lavoro { id, tipo, titolo: String::new(), progetto: progetto.into(), priorita, stato: Stato::Attesa, nota: String::new(), vivo: 0, dopo: 0, argomenti: None }
    }

    fn coda(lavori: Vec<Lavoro>) -> Coda {
        Coda { ultimo: 9, lavori, aperti: [("a".to_string(), 1000), ("b".to_string(), 1000)].into() }
    }

    #[test]
    fn ordine() {
        let mut c = coda(vec![
            l(1, Tipo::Testo, 0, "a"),
            l(2, Tipo::Testo, 5, "b"),
            l(3, Tipo::Immagine, 0, "a"),
            l(4, Tipo::Immagine, 0, "chiuso"),
            l(5, Tipo::Immagine, 1, "b"),
        ]);
        let mut fatti = vec![];
        while let Some(id) = c.prossimo(1005, |_| None).map(|l| l.id) {
            fatti.push(id);
            c.cerca(id).unwrap().stato = Stato::Riuscito;
        }
        assert_eq!(fatti, [5, 3, 2, 1]);
    }

    #[test]
    fn un_immagine_che_non_puo_partire_non_blocca_i_testi() {
        let mut c = coda(vec![l(1, Tipo::Immagine, 0, "a"), l(2, Tipo::Testo, 0, "a")]);
        assert_eq!(c.prossimo(1000, |t| (t == Tipo::Immagine).then_some("")).map(|l| l.id), Some(2));
        // Con un gioco aperto l'immagine riprova più tardi.
        c.lavori[0].dopo = 1005;
        assert_eq!(c.prossimo(1000, |_| None).map(|l| l.id), Some(2));
        assert_eq!(c.prossimo(1005, |_| None).map(|l| l.id), Some(1));
    }

    #[test]
    fn i_lavori_a_meta_tornano_in_attesa() {
        let mut c = coda((1..=30).map(|i| l(i, Tipo::Testo, 0, "a")).collect());
        for l in &mut c.lavori[..28] {
            l.stato = Stato::Riuscito;
        }
        (c.lavori[28].stato, c.lavori[28].vivo) = (Stato::InCorso, 900);
        c.riordina(1000);
        assert_eq!(c.lavori.len(), FINITI_RICORDATI + 2);
        assert_eq!(c.lavori[0].id, 9);
        assert!(c.cerca(29).unwrap().stato == Stato::Attesa);
    }
}
