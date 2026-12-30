//! Confronto: la stessa descrizione e lo stesso seme a due modelli di immagini, uno dopo l'altro
//! perché insieme non entrano nella memoria video. Resta tutto in memoria.
use crate::catalog::Category;
use crate::measures::Measures;
use crate::{config, direct, images, story};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Mutex;
use std::sync::atomic::Ordering;

#[derive(Deserialize)]
struct Request {
    #[serde(rename = "descrizione")]
    description: String,
    #[serde(rename = "larghezza")]
    width: u32,
    #[serde(rename = "altezza")]
    height: u32,
    #[serde(rename = "modelli")]
    models: [String; 2],
}

#[derive(Default)]
struct Entry {
    file: String,
    name: String,
    in_progress: bool,
    payload: Vec<u8>,
    measures: Option<Measures>,
    error: Option<String>,
}

struct Comparison {
    /// Cambia a ogni confronto nuovo.
    number: u64,
    description: String,
    width: u32,
    height: u32,
    seed: u32,
    entries: [Entry; 2],
}

static CURRENT: Mutex<Option<Comparison>> = Mutex::new(None);

fn with_current<T>(f: impl FnOnce(&mut Option<Comparison>) -> T) -> T {
    f(&mut CURRENT.lock().unwrap_or_else(|e| e.into_inner()))
}

fn with_entry(i: usize, f: impl FnOnce(&mut Entry)) {
    with_current(|c| {
        if let Some(c) = c {
            f(&mut c.entries[i]);
        }
    });
}

pub fn state() -> Value {
    with_current(|c| {
        let Some(c) = c else { return json!({"confronto": null}) };
        let entry = |e: &Entry| json!({"file": e.file, "nome": e.name, "in_corso": e.in_progress, "pronta": !e.payload.is_empty(), "misure": e.measures, "errore": e.error});
        json!({"confronto": {"numero": c.number, "descrizione": c.description, "larghezza": c.width, "altezza": c.height, "seme": c.seed, "modelli": c.entries.iter().map(entry).collect::<Vec<_>>()}})
    })
}

/// Una delle due immagini, da 1 a 2.
pub fn image(n: &str) -> Result<Vec<u8>, String> {
    let i = n.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
    with_current(|c| Some(c.as_ref()?.entries.get(i?)?.payload.clone())).filter(|b| !b.is_empty()).ok_or("Immagine non disponibile.".into())
}

pub fn create_new_item(v: Value) -> Result<Value, String> {
    let a: Request = serde_json::from_value(v).map_err(|e| format!("Dati non validi: {e}"))?;
    if a.description.trim().is_empty() {
        return Err("Scrivi una descrizione.".into());
    }
    let c = config::read_current()?;
    if !images::installed(&c) {
        return Err("Nessun modello per le immagini: aggiungilo dalla casella Modelli.".into());
    }
    let models = [c.choose(&a.models[0], Category::Images)?, c.choose(&a.models[1], Category::Images)?];
    if models[0].file == models[1].file {
        return Err("Scegli due modelli diversi.".into());
    }
    let seed = images::random_seed();
    let requests = models.map(|m| images::TaskRequest {
        task: a.description.clone(),
        file: "immagine.png".into(), // Non si usa: resta in memoria.
        width: a.width,
        height: a.height,
        seed: Some(seed),
        overwrite: false,
        model: m.file.clone(),
        starting_images: vec![],
    });
    requests[0].verify()?;
    let entries = models.map(|m| Entry { file: m.file.clone(), name: m.name.clone(), ..Default::default() });
    direct::RELEASE.store(true, Ordering::Relaxed);
    direct::begin("confronto", move |c| {
        let _turn = direct::turn()?;
        direct::note("Preparazione della scheda video.");
        images::ready(c).map_err(|e| format!("Ora non si può: {e}."))?;
        // Solo adesso: se non si può partire, il confronto precedente resta.
        with_current(|x| {
            let number = x.as_ref().map_or(1, |x| x.number + 1);
            *x = Some(Comparison { number, description: a.description, width: a.width, height: a.height, seed, entries });
        });
        for (i, r) in requests.iter().enumerate() {
            // Il primo può aver scaldato la scheda: il secondo aspetta che si raffreddi.
            if i > 0 {
                story::wait_for_pc(c)?;
            }
            direct::note(&format!("modello {} di 2", i + 1));
            with_entry(i, |e| e.in_progress = true);
            let outcome = images::measured(c, r, &direct::STOP);
            let stopped = direct::STOP.load(Ordering::Relaxed);
            let error = outcome.as_ref().err().cloned();
            with_entry(i, |e| {
                e.in_progress = false;
                match outcome {
                    Ok((payload, measures)) => (e.payload, e.measures) = (payload, Some(measures)),
                    Err(x) => e.error = Some(x),
                }
            });
            if let Some(e) = error.filter(|_| stopped) {
                return Err(e);
            }
        }
        // Se uno solo non riesce, l'errore si legge accanto all'altra immagine.
        let failed = with_current(|x| x.as_ref().is_some_and(|x| x.entries.iter().all(|e| e.payload.is_empty())));
        if failed { Err("Nessuno dei due modelli ha creato l'immagine.".into()) } else { Ok(()) }
    })
}
