//! Coda dei compiti locali. Ne gira uno solo alla volta, di testo o di immagini, e
//! l'ordine lo decide il Regista. Le immagini passano avanti: Claude non le genera.
use crate::{config, catalog, images, limits, model, paths};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Ogni sessione dà segno di vita ogni 5 secondi: dopo questi è considerata chiusa.
const SILENCE: u64 = 20;
const MARK: u64 = 5;
/// Se il PC non è adatto si riprova dopo questi secondi. Intanto passano gli altri lavori.
const RETRY: u64 = 5;
const REMEMBERED_FINISHED: usize = 20;
/// La nota di un lavoro fallito contiene le ultime parole del modello: dopo un giorno si dimentica.
const FORGET_FINISHED: u64 = 86400;
const MAX_WAITING: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    #[serde(rename = "testo")]
    Text,
    #[serde(rename = "immagine")]
    Image,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    #[serde(rename = "attesa")]
    Waiting,
    #[serde(rename = "in_corso")]
    InProgress,
    #[serde(rename = "riuscito")]
    Succeeded,
    #[serde(rename = "fallito")]
    Failed,
    #[serde(rename = "annullato")]
    Cancelled,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Job {
    id: u64,
    #[serde(rename = "tipo")]
    category: Category,
    /// Il nome del file da creare.
    #[serde(rename = "titolo")]
    title: String,
    #[serde(rename = "progetto")]
    project: String,
    #[serde(rename = "priorita")]
    priority: i64,
    #[serde(rename = "stato")]
    state: Status,
    /// Perché aspetta, oppure com'è finito.
    #[serde(rename = "nota")]
    note: String,
    /// Ultimo segno di vita di chi lo sta eseguendo.
    #[serde(rename = "vivo")]
    alive_at: u64,
    /// Non prima di quest'ora.
    #[serde(rename = "dopo")]
    #[serde(default)]
    after: u64,
    /// La richiesta: si cancella appena il lavoro finisce.
    #[serde(rename = "argomenti")]
    arguments: Option<Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Queue {
    #[serde(rename = "ultimo")]
    last_item: u64,
    #[serde(rename = "lavori")]
    jobs: Vec<Job>,
    /// I progetti con una sessione di Claude aperta e la sua ultima notizia.
    #[serde(rename = "aperti")]
    open_projects: BTreeMap<String, u64>,
}

/// Che cosa impedisce di eseguire questo tipo di compito, a prescindere dal PC.
fn missing(category: Category) -> Option<&'static str> {
    match category {
        Category::Text => None,
        Category::Image if config::read_current().is_ok_and(|c| images::installed(&c)) => None,
        Category::Image => Some("nessun modello per le immagini installato"),
    }
}

impl Queue {
    /// Prima le immagini, poi la priorità scelta dal Regista, poi l'ordine di arrivo.
    /// Tenere insieme i compiti dello stesso tipo riduce anche i cambi di modello.
    fn next_level(&self, time_now: u64, missing: fn(Category) -> Option<&'static str>) -> Option<&Job> {
        self.jobs
            .iter()
            .filter(|l| l.state == Status::Waiting && l.after <= time_now && missing(l.category).is_none())
            .filter(|l| self.open_projects.get(&l.project).is_some_and(|v| time_now.saturating_sub(*v) <= SILENCE))
            .min_by_key(|l| (l.category != Category::Image, -l.priority, l.id))
    }

    /// Un lavoro rimasto a metà torna in attesa, quelli finiti da tempo si dimenticano.
    fn reorder(&mut self, time_now: u64) {
        for l in &mut self.jobs {
            if l.state == Status::InProgress && time_now.saturating_sub(l.alive_at) > SILENCE {
                l.state = Status::Waiting;
                l.note = "la sessione che lo eseguiva si è chiusa".into();
            }
        }
        let is_open = |l: &Job| matches!(l.state, Status::Waiting | Status::InProgress);
        self.jobs.retain(|l| is_open(l) || time_now.saturating_sub(l.alive_at) < FORGET_FINISHED);
        let mut finished = self.jobs.iter().filter(|l| !is_open(l)).count();
        self.jobs.retain(|l| {
            let via = !is_open(l) && finished > REMEMBERED_FINISHED;
            finished -= usize::from(via);
            !via
        });
        self.open_projects.retain(|_, v| time_now.saturating_sub(*v) <= SILENCE);
    }

    fn search(&mut self, id: u64) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|l| l.id == id)
    }
}

fn file() -> PathBuf {
    config::folder().join("coda.json")
}

fn read_current() -> Queue {
    fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Una modifica alla volta, anche tra sessioni diverse.
fn edit<T>(f: impl FnOnce(&mut Queue, u64) -> T) -> Result<T, String> {
    let d = config::folder();
    fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let block = File::options().create(true).truncate(false).write(true).open(d.join("coda.lock")).map_err(|e| e.to_string())?;
    block.lock().map_err(|e| e.to_string())?;
    let mut c = read_current();
    let time_now = limits::unix_now();
    c.reorder(time_now);
    let r = f(&mut c, time_now);
    let text = serde_json::to_string(&c).map_err(|e| e.to_string())?;
    config::write_whole(&file(), &text).map_err(|e| format!("Non riesco a salvare la coda: {e}"))?;
    Ok(r)
}

/// Dimentica i lavori finiti da tempo anche se nessuno usa più la coda.
pub fn tidy() {
    if !read_current().jobs.is_empty() {
        let _ = edit(|_, _| ());
    }
}

fn project() -> String {
    paths::show(&config::project())
}

pub fn add_item(mut arguments: Value) -> Result<String, String> {
    let c = config::read_current()?;
    config::prepare_drafts(&c)?;
    let category: Category = serde_json::from_value(arguments["tipo"].take()).map_err(|_| "Il tipo è testo o immagine.")?;
    let priority = arguments["priorita"].as_i64().unwrap_or(0).clamp(-100, 100);
    if arguments["compito"].as_str().is_none_or(|c| c.trim().is_empty()) {
        return Err("Manca il compito.".into());
    }
    let f = paths::verify(arguments["file"].as_str().unwrap_or(""), &c.for_writing(), "la scrittura")?;
    if f.exists() && arguments["sovrascrivi"] != true {
        return Err(format!("Il file esiste già: {}", paths::show(&f)));
    }
    if category == Category::Image {
        let r: images::TaskRequest = serde_json::from_value(arguments.clone()).map_err(|e| format!("Argomenti non validi: {e}"))?;
        r.verify()?;
        if !r.model.is_empty() {
            c.choose(&r.model, catalog::Category::Images)?;
        }
    } else if let Some(m) = arguments["modello"].as_str().filter(|m| !m.is_empty()) {
        c.choose(m, catalog::Category::Text)?;
    }
    if let Some(o) = arguments.as_object_mut() {
        o.remove("tipo");
        o.remove("priorita");
    }
    let title = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let note = missing(category).unwrap_or("").to_string();
    let project = project();
    edit(|c, _| {
        if c.jobs.iter().filter(|l| l.state == Status::Waiting).count() >= MAX_WAITING {
            return Err("La coda è piena.".to_string());
        }
        c.last_item += 1;
        let id = c.last_item;
        let warning = if note.is_empty() { String::new() } else { format!(" Per ora aspetta: {note}.") };
        c.jobs.push(Job { id, category, title, project, priority, state: Status::Waiting, note, alive_at: 0, after: 0, arguments: Some(arguments) });
        Ok(format!("In coda con il numero {id}.{warning} Segui l'esito con lo strumento coda."))
    })?
}

pub fn cancel(id: u64) -> Result<(), String> {
    edit(|c, time_now| match c.search(id).filter(|l| matches!(l.state, Status::Waiting | Status::InProgress)) {
        Some(l) => {
            l.state = Status::Cancelled;
            l.note = "tolto dalla coda".into();
            l.alive_at = time_now;
            l.arguments = None;
            Ok(())
        }
        None => Err(format!("Il numero {id} non è in coda.")),
    })?
}

fn catalog() -> String {
    let (c, here) = (read_current(), project());
    let mut rows: Vec<String> = c
        .jobs
        .iter()
        .filter(|l| l.project == here)
        .map(|l| {
            let state = match l.state {
                Status::Waiting => "in attesa",
                Status::InProgress => "in corso",
                Status::Succeeded => "riuscito",
                Status::Failed => "FALLITO",
                Status::Cancelled => "annullato",
            };
            let note = if l.note.is_empty() { String::new() } else { format!(": {}", l.note) };
            format!("{} {}, {state}{note}", l.id, l.title)
        })
        .collect();
    let others = c.jobs.iter().filter(|l| l.project != here && matches!(l.state, Status::Waiting | Status::InProgress)).count();
    if others > 0 {
        rows.push(format!("Altri progetti: {others} in coda."));
    }
    if rows.is_empty() { "La coda è vuota.".into() } else { rows.join("\n") }
}

/// Mostra la coda. Con `aspetta_secondi` risponde appena finisce un lavoro di questo progetto.
pub fn show(arguments: &Value, stop: &AtomicBool) -> Result<String, String> {
    if let Some(id) = arguments["annulla"].as_u64() {
        cancel(id)?;
    }
    let waiting = Duration::from_secs(arguments["aspetta_secondi"].as_u64().unwrap_or(0).min(300));
    let (started, here) = (Instant::now(), project());
    let open_projects = || {
        let is_mine = |l: &&Job| l.project == here && matches!(l.state, Status::Waiting | Status::InProgress) && missing(l.category).is_none();
        read_current().jobs.iter().filter(is_mine).map(|l| l.id).collect::<Vec<_>>()
    };
    let before = open_projects();
    while !before.is_empty() && started.elapsed() < waiting && !stop.load(Ordering::Relaxed) {
        let unix_now = open_projects();
        if before.iter().any(|id| !unix_now.contains(id)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    Ok(catalog())
}

/// Quello che serve alla plancia: mai il contenuto delle richieste.
pub fn state() -> Value {
    let c = read_current();
    let time_now = limits::unix_now();
    let mut open_projects: Vec<&Job> = c.jobs.iter().filter(|l| matches!(l.state, Status::Waiting | Status::InProgress)).collect();
    open_projects.sort_by_key(|l| (l.state != Status::InProgress, l.category != Category::Image, -l.priority, l.id));
    let entry_item = |l: &&Job| {
        let closed = l.state == Status::Waiting && c.open_projects.get(&l.project).is_none_or(|v| time_now.saturating_sub(*v) > SILENCE);
        let note = if closed { "riparte quando riapri Claude nel suo progetto" } else { &l.note };
        json!({"id": l.id, "titolo": l.title, "tipo": l.category, "in_corso": l.state == Status::InProgress, "nota": note})
    };
    open_projects.iter().map(entry_item).collect()
}

/// Un'immagine pronta a partire passa avanti anche ai compiti affidati fuori dalla coda.
pub fn precedence() -> bool {
    read_current().next_level(limits::unix_now(), missing).is_some_and(|l| l.category == Category::Image)
}

/// C'è un lavoro pronto a partire: il modello locale sta per essere occupato.
pub fn has_work() -> bool {
    read_current().next_level(limits::unix_now(), missing).is_some()
}

/// Esegue i lavori di questo progetto quando arriva il loro turno. `pronto` dice perché
/// il modello locale non può lavorare adesso; `esegui` fa il lavoro, a turno già preso.
pub fn work(
    ready: impl Fn(Category) -> Result<(), String>,
    execute: impl Fn(Category, Value, &AtomicBool) -> Result<String, String> + Sync,
    closing: &AtomicBool,
) {
    let here = project();
    while !closing.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(500));
        let time_now = limits::unix_now();
        let c = read_current();
        if !c.jobs.iter().any(|l| l.project == here && matches!(l.state, Status::Waiting | Status::InProgress)) {
            continue;
        }
        if c.open_projects.get(&here).is_none_or(|v| time_now.saturating_sub(*v) >= MARK) {
            let _ = edit(|c, time_now| c.open_projects.insert(here.clone(), time_now));
        }
        let Some(id) = read_current().next_level(time_now, missing).filter(|l| l.project == here).cloned() else { continue };
        let (id, category) = (id.id, id.category);
        if model::reserved() {
            continue;
        }
        let Ok(Some(_turn)) = model::take_turn() else { continue };
        if let Err(reason) = ready(category) {
            let _ = edit(|c, time_now| c.search(id).filter(|l| l.state == Status::Waiting).map(|l| (l.note, l.after) = (reason, time_now + RETRY)));
            continue;
        }
        // Nel frattempo può essere stato tolto, o può essere arrivata un'immagine.
        let taken = edit(|c, time_now| {
            c.next_level(time_now, missing).filter(|l| l.id == id)?;
            let l = c.search(id)?;
            (l.state, l.alive_at, l.note) = (Status::InProgress, time_now, String::new());
            l.arguments.clone()
        });
        let Ok(Some(arguments)) = taken else { continue };
        let (stop, finished_one) = (AtomicBool::new(false), AtomicBool::new(false));
        let outcome = std::thread::scope(|s| {
            s.spawn(|| {
                let (mut mark, mut last_step) = (Instant::now(), String::new());
                while !finished_one.load(Ordering::Relaxed) {
                    let removed = !read_current().jobs.iter().any(|l| l.id == id && l.state == Status::InProgress);
                    if removed || closing.load(Ordering::Relaxed) {
                        stop.store(true, Ordering::Relaxed);
                    }
                    let step = images::progress();
                    if mark.elapsed().as_secs() >= MARK || step != last_step {
                        last_step.clone_from(&step);
                        mark = Instant::now();
                        let _ = edit(|c, time_now| {
                            c.open_projects.insert(here.clone(), time_now);
                            c.search(id).filter(|l| l.state == Status::InProgress).map(|l| (l.alive_at, l.note) = (time_now, step))
                        });
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
            });
            let r = execute(category, arguments, &stop);
            finished_one.store(true, Ordering::Relaxed);
            r
        });
        let _ = edit(|c, time_now| {
            let Some(l) = c.search(id).filter(|l| l.state == Status::InProgress) else { return };
            l.alive_at = time_now;
            // Interrotto dal PC, dall'utente o dalla chiusura: non è colpa del compito, riproverà.
            let retry_at = closing.load(Ordering::Relaxed)
                || outcome.as_ref().is_err_and(|e| e.starts_with("FERMATO (hardware)") || e.starts_with("FERMATO (utente)"));
            l.state = match outcome {
                _ if retry_at => Status::Waiting,
                Ok(_) => Status::Succeeded,
                Err(_) => Status::Failed,
            };
            l.note = if retry_at { "interrotto, riproverà".into() } else { outcome.unwrap_or_else(|e| e) };
            if !retry_at {
                l.arguments = None;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(id: u64, category: Category, priority: i64, project: &str) -> Job {
        Job { id, category, title: String::new(), project: project.into(), priority, state: Status::Waiting, note: String::new(), alive_at: 0, after: 0, arguments: None }
    }

    fn queue(jobs: Vec<Job>) -> Queue {
        Queue { last_item: 9, jobs, open_projects: [("a".to_string(), 1000), ("b".to_string(), 1000)].into() }
    }

    #[test]
    fn order() {
        let mut c = queue(vec![
            l(1, Category::Text, 0, "a"),
            l(2, Category::Text, 5, "b"),
            l(3, Category::Image, 0, "a"),
            l(4, Category::Image, 0, "chiuso"),
            l(5, Category::Image, 1, "b"),
        ]);
        let mut done_ones = vec![];
        while let Some(id) = c.next_level(1005, |_| None).map(|l| l.id) {
            done_ones.push(id);
            c.search(id).unwrap().state = Status::Succeeded;
        }
        assert_eq!(done_ones, [5, 3, 2, 1]);
    }

    #[test]
    fn an_image_that_cannot_start_does_not_block_texts() {
        let mut c = queue(vec![l(1, Category::Image, 0, "a"), l(2, Category::Text, 0, "a")]);
        assert_eq!(c.next_level(1000, |t| (t == Category::Image).then_some("")).map(|l| l.id), Some(2));
        // Con un gioco aperto l'immagine riprova più tardi.
        c.jobs[0].after = 1005;
        assert_eq!(c.next_level(1000, |_| None).map(|l| l.id), Some(2));
        assert_eq!(c.next_level(1005, |_| None).map(|l| l.id), Some(1));
    }

    #[test]
    fn half_done_jobs_go_back_to_waiting() {
        let mut c = queue((1..=30).map(|i| l(i, Category::Text, 0, "a")).collect());
        for l in &mut c.jobs[..28] {
            l.state = Status::Succeeded;
        }
        (c.jobs[28].state, c.jobs[28].alive_at) = (Status::InProgress, 900);
        c.reorder(1000);
        assert_eq!(c.jobs.len(), REMEMBERED_FINISHED + 2);
        assert_eq!(c.jobs[0].id, 9);
        assert!(c.search(29).unwrap().state == Status::Waiting);
        // Il giorno dopo restano solo quelli da fare.
        c.reorder(1000 + FORGET_FINISHED);
        assert_eq!(c.jobs.iter().map(|l| l.id).collect::<Vec<_>>(), [29, 30]);
    }
}
