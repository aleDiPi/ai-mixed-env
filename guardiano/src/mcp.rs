//! Strumenti offerti a Claude: un messaggio JSON per riga su stdin e stdout.
use crate::config::Config;
use crate::decision::{self, Decision, Choice};
use crate::model::{self, TaskRequest};
use crate::usage_level::{self, Usage};
use crate::{updates, drafts, queue, shortcut, config, counting, catalog, hardware, tray_icon, images, sandbox, limits, engine, paths, dashboard, log_store, roles, version};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn tools() -> Value {
    let text = |d: &str| json!({"type": "string", "description": d});
    let mut common = json!({
        "compito": text("Un solo compito, con vincoli e formato della risposta"),
        "contesto": text("Interfaccia, tipi, test: tutto ciò che serve, completo"),
        "ruolo": text("Una frase, con linguaggio e versione"),
        "file_contesto": {"type": "array", "items": {"type": "string"}, "description": "File letti dal programma: percorsi completi, o relativi a una cartella di lettura, per esempio src/a.py. Così non devi copiarne il testo"},
        "max_token": {"type": "integer", "minimum": 1},
        "temperatura": {"type": "number", "minimum": 0, "maximum": 1.5},
        "modello": text("Nome di un modello elencato da stato. Predefinito: quello scelto dall'utente. Cambiare modello costa un riavvio di 10-30 secondi"),
        "ragiona": {"type": "boolean", "description": "Attiva il ragionamento: più lento, predefinito no"},
    });
    let answer = json!({"type": "object", "properties": common, "required": ["compito"]});
    common["file"] = text("Nome del file da creare, che finisce nella cartella delle bozze, o percorso completo in una cartella consentita");
    common["sovrascrivi"] = json!({"type": "boolean", "description": "Predefinito no"});
    let mut in_queue = common.clone();
    in_queue["tipo"] = json!({"type": "string", "enum": ["testo", "immagine"]});
    in_queue["priorita"] = json!({"type": "integer", "description": "Più alta passa prima, predefinita 0. Le immagini passano comunque avanti ai testi."});
    in_queue["larghezza"] = json!({"type": "integer", "description": "Solo immagini: da 256 a 2048, multiplo di 16, predefinita 1024. In tutto al massimo i pixel di 1536x1536; oltre 1024x1024 servono diversi minuti"});
    in_queue["altezza"] = in_queue["larghezza"].clone();
    in_queue["seme"] = json!({"type": "integer", "minimum": 0, "description": "Solo immagini: lo stesso seme ripete la stessa immagine"});
    json!([
        {"name": "metti_in_coda", "inputSchema": {"type": "object", "properties": in_queue, "required": ["tipo", "compito", "file"]},
         "description": "Accoda un compito per il modello locale e risponde subito. Il risultato va nel file. In locale ne gira uno solo alla volta. Per le immagini il compito è la descrizione, lunga e precisa, e il file è un .png."},
        {"name": "coda", "inputSchema": {"type": "object", "properties": {
            "aspetta_secondi": {"type": "integer", "minimum": 0, "maximum": 300, "description": "Aspetta che finisca un lavoro di questo progetto"},
            "annulla": {"type": "integer", "description": "Numero del lavoro da togliere"},
         }},
         "description": "Mostra i lavori in coda, il motivo dell'attesa e gli esiti."},
        {"name": "stato", "inputSchema": {"type": "object", "properties": {}},
         "description": "Consiglia se usare cloud o modello locale, in base a hardware e limiti del piano. Dice anche quali cartelle sono consentite."},
        {"name": "rispondi", "inputSchema": answer,
         "description": "Affida un compito al modello locale e restituisce il testo. Per riassunti, estrazioni da file lunghi, revisioni, conversioni."},
        {"name": "genera_su_file", "inputSchema": {"type": "object", "properties": common, "required": ["compito", "file"]},
         "description": "Affida al modello locale la scrittura di un file e lo salva in una cartella consentita, senza restituirne il contenuto. Leggi il file prima di eseguirlo, poi spostalo nel progetto o cancellalo."},
        {"name": "esegui_isolato", "inputSchema": {"type": "object", "required": ["immagine", "comando"], "properties": {
            "immagine": text("Immagine Docker già presente sul PC, per esempio python:3.13-slim"),
            "comando": {"type": "array", "items": {"type": "string"}, "minItems": 1, "description": "Programma e argomenti, per esempio [\"python\", \"test_a.py\"]"},
            "cartella": text("Predefinita: la prima cartella in cui il modello locale può scrivere"),
         }},
         "description": "Esegue codice o test scritti dal modello locale in un contenitore senza rete. Vede solo la cartella delle bozze, in sola lettura, montata in /bozze; può scrivere in /tmp. È l'unico modo per eseguire quel codice senza chiedere all'utente."},
        {"name": "apri_plancia", "inputSchema": {"type": "object", "properties": {}},
         "description": "Apre sul PC dell'utente la pagina con lo stato e tutti i parametri. Solo se l'utente lo chiede."},
    ])
}

fn advice(d: &Decision) -> String {
    let c = match d.choice {
        Choice::Balance => "EQUILIBRIO: usa le regole normali",
        Choice::Local => "PREFERISCI LOCALE: affida al modello locale tutto ciò che si può dividere in parti di un solo file. Finché è libero non avviare agenti Sonnet: ciò che non può gestire fallo tu",
        Choice::Cloud => "PREFERISCI CLOUD: non usare il modello locale",
        Choice::Wait => "ASPETTA: rimanda i compiti non urgenti e avvisa l'utente",
    };
    if d.reasons.is_empty() { format!("{c}.") } else { format!("{c}. Motivo: {}.", d.reasons.join("; ")) }
}

fn window(name: &str, f: &Option<limits::Window>) -> String {
    match f {
        Some(f) => {
            let time_now = limits::unix_now();
            let min = f.reset_at.saturating_sub(time_now) / 60;
            format!("{name} {:.0}% (si azzera tra {}h{:02}, letto {} min fa)", f.percent, min / 60, min % 60, time_now.saturating_sub(f.read_at) / 60)
        }
        None => format!("{name} sconosciuto"),
    }
}

/// Solo se il Regista ha davvero una scelta da fare.
fn text_models(c: &Config) -> String {
    let names: Vec<String> = c
        .of_category(catalog::Category::Text)
        .map(|m| {
            let role = match &m.file {
                f if *f == c.normal_model => ", principale",
                f if *f == c.light_model => ", leggero",
                _ => "",
            };
            format!("{}{role}{}", m.name, if m.uncensored() { ", uncensored" } else { "" })
        })
        .collect();
    if names.len() < 2 || !engine::managed(c) {
        String::new()
    } else if c.local_role == catalog::AUTOMATIC {
        format!("Modelli di testo, puoi sceglierne uno con \"modello\": {}.\n", names.join("; "))
    } else {
        format!("Modello di testo fissato dall'utente: {}.\n", c.find_model(&c.local_role).map_or("", |m| &m.name))
    }
}

/// Le bozze non sono ancora parte del progetto: chi le ha chieste le unisce o le cancella.
fn waiting_drafts() -> String {
    let names = drafts::waiting();
    if names.is_empty() {
        return String::new();
    }
    format!("Bozze non ancora unite: {}. Sposta nel progetto quelle approvate e cancella le altre; i testi mai toccati spariscono dopo 7 giorni.\n", names.join(", "))
}

fn state() -> Result<String, String> {
    let c = config::read_current()?;
    let in_use = model::take_turn()?.is_none();
    let mut l = hardware::read_average();
    let lim = limits::read_current();
    let is_on = model::ready(&c);
    engine::complete(&mut l, is_on.is_ok());
    let mut d = decision::decide(&c, &l, &lim, in_use);
    let (level, usage_level) = engine::next_level(&c, &d);
    let c = usage_level::apply(&c, usage_level, c.for_level(level));
    let model = match is_on {
        Ok((name, n)) => {
            let warning = match n {
                // Un modello del Guardiano si riavvia da solo con il contesto giusto.
                Some(n) if n < c.context.into() && engine::loaded().is_none() => format!(" ATTENZIONE: il server ha solo {n} token di contesto."),
                _ => String::new(),
            };
            format!("Modello locale: {name}, {}.{warning}", if in_use { "OCCUPATO" } else { "libero" })
        }
        Err(_) if in_use => "Modello locale: OCCUPATO, sta cambiando modello o generando un'immagine.".to_string(),
        Err(_) if engine::managed(&c) => "Modello locale: a riposo, si avvia da solo al primo compito.".to_string(),
        Err(e) => {
            d.without_model(&e);
            format!("Modello locale: NON DISPONIBILE. {e}")
        }
    };
    let v = |x: Option<u32>, u: &str| x.map_or("n.d.".into(), |x| format!("{x}{u}"));
    Ok(format!(
        "{}{}\n{model}{}\nHardware: GPU {} (punto caldo {}), carico GPU {}, CPU {}, RAM libera {}.\nPiano Claude: {}; {}.\nCartelle: scrive in {}; legge da {}.\nLimiti: {} token in tutto, {} di risposta{}.\nPull request: {}.\nImmagini: {}.\n{}{}{}",
        version::newest_installed().map_or(String::new(), |v| format!(
            "AGGIORNAMENTO: è installata la versione {v}, questa sessione usa ancora la {}. Dillo all'utente: vale dalla prossima sessione, o subito con /reload-plugins.\n",
            version::CURRENT
        )),
        advice(&d),
        if usage_level == Usage::Light || engine::managed(&c) && c.for_level(level) == c.light_model {
            " LIVELLO LEGGERO: affida solo testi e codice semplice, il resto a Sonnet."
        } else if usage_level == Usage::Maximum && d.allows_local() {
            " LIVELLO MASSIMO: dividi il lavoro in compiti ben definiti per affidarne di più al modello locale."
        } else {
            ""
        },
        v(l.gpu_temp, " °C"),
        v(l.gpu_hotspot, " °C"),
        v(l.gpu_load, "%"),
        v(l.cpu_load, "%"),
        l.free_ram_gb.map_or("n.d.".into(), |x| format!("{x} GB")),
        window("5 ore", &lim.five_hours),
        window("settimana", &lim.week),
        c.for_writing().join("; "),
        c.for_reading().join("; "),
        c.context,
        c.max_token,
        if usage_level == Usage::Custom { String::new() } else { format!(", uso del PC {}", usage_level.name()) },
        match c.pr_merge {
            config::PrMerge::Automatically => "unione automatica a main, quando i controlli sono superati",
            config::PrMerge::Ask => "chiedi all'utente prima di unire a main",
        },
        if images::installed(&c) {
            "modello locale pronto, usa metti_in_coda con tipo immagine"
        } else {
            "nessun modello installato"
        },
        waiting_drafts(),
        text_models(&c),
        roles::recap(&c),
    ))
}

fn delegate(name: &str, arguments: Value, cancel: &AtomicBool, advance: impl FnMut(u64)) -> Result<String, String> {
    let c = config::read_current()?;
    let a: TaskRequest = serde_json::from_value(arguments).map_err(|e| format!("Argomenti non validi: {e}"))?;
    if a.task.trim().is_empty() {
        return Err("Manca il compito.".into());
    }
    config::prepare_drafts(&c)?;
    let file = if name == "genera_su_file" {
        let f = paths::verify(a.file.as_deref().unwrap_or(""), &c.for_writing(), "la scrittura")?;
        if f.exists() && !a.overwrite {
            return Err(format!("Il file esiste già: {}", paths::show(&f)));
        }
        Some(f)
    } else {
        None
    };
    let turn = if queue::precedence() { None } else { model::wait_for_turn()? };
    let Some(_turn) = turn else {
        return Err("OCCUPATO: il modello locale sta già lavorando. Usa metti_in_coda se il compito può aspettare, se l'utente preferisce il locale o se il piano Claude è oltre soglia; altrimenti affida a Sonnet le parti indipendenti.".into());
    };
    let d = suitable(&c)?;
    generate(name, &c, &a, file, &d, cancel, advance)
}

/// A turno preso: il PC e le scelte dell'utente permettono di usare il modello locale?
fn suitable(c: &Config) -> Result<Decision, String> {
    engine::no_generator()?;
    let mut l = hardware::read_average();
    engine::complete(&mut l, model::ready(c).is_ok());
    let d = decision::decide(c, &l, &limits::read_current(), false);
    if d.allows_local() { Ok(d) } else { Err(advice(&d)) }
}

/// Un lavoro della coda, a turno già preso.
fn from_queue(category: queue::Category, arguments: Value, cancel: &AtomicBool) -> Result<String, String> {
    let c = config::read_current()?;
    if category == queue::Category::Image {
        let a = serde_json::from_value(arguments).map_err(|e| format!("Argomenti non validi: {e}"))?;
        return images::generate(&c, &a, cancel);
    }
    let a: TaskRequest = serde_json::from_value(arguments).map_err(|e| format!("Argomenti non validi: {e}"))?;
    let file = paths::verify(a.file.as_deref().unwrap_or(""), &c.for_writing(), "la scrittura")?;
    if file.exists() && !a.overwrite {
        return Err(format!("Il file esiste già: {}", paths::show(&file)));
    }
    generate("genera_su_file", &c, &a, Some(file), &suitable(&c)?, cancel, |_| ())
}

fn generate(
    name: &str,
    c: &Config,
    a: &TaskRequest,
    file: Option<PathBuf>,
    d: &Decision,
    cancel: &AtomicBool,
    mut advance: impl FnMut(u64),
) -> Result<String, String> {
    // Se l'utente ha fissato il modello di questo ruolo, vale la sua scelta.
    let chosen = match a.model.as_str() {
        m if !m.is_empty() && c.local_role == catalog::AUTOMATIC => Some(c.choose(m, catalog::Category::Text)?),
        _ => None,
    };
    let (used_one, c) = engine::prepare(c, d, chosen, cancel).inspect_err(|_| log_store::note_down(name, "errore", 0, 0.0, None))?;
    let c = &c;
    let r = model::generate(c, a, cancel, |n, _| if n.is_multiple_of(100) { advance(n) }).inspect_err(|_| log_store::note_down(name, "errore", 0, 0.0, None));
    engine::used_one(c);
    let r = r?;
    counting::local(&r.consumption);
    let used_name = used_one.and_then(|f| c.find_model(&f).map(|m| format!(", {}", m.name))).unwrap_or_default();
    let speed = r.tokens_per_s.map_or(String::new(), |v| format!(", {v:.0} token/s"));
    let recap = format!("{} token in {:.1} s{speed}{used_name}", r.token, r.seconds);
    if let Some(f) = r.stopped {
        log_store::note_down(name, f.category, r.token, r.seconds, r.tokens_per_s);
        let started = r.text.char_indices().rev().nth(299).map_or(0, |(i, _)| i);
        let advice = match f.category {
            "hardware" => "Passa il compito a Sonnet e lascia riposare il PC.",
            "utente" => "L'utente vuole fermare il modello locale: passa il compito a Sonnet.",
            _ => "Non chiedere di continuare: riparti con un compito più piccolo. Dopo due tentativi fallo tu, o passalo a Sonnet se l'utente non preferisce il locale.",
        };
        return Err(format!(
            "FERMATO ({}): {}. {recap}. Non è stato salvato nulla.\n{advice}\nUltimi caratteri:\n{}",
            f.category, f.text, &r.text[started..]
        ));
    }
    let Some(file) = file else {
        log_store::note_down(name, "riuscito", r.token, r.seconds, r.tokens_per_s);
        return Ok(format!("{}\n\n[modello locale: {recap}]", r.text.trim()));
    };
    let Some(code) = model::code_only(&r.text) else {
        log_store::note_down(name, "non salvato", r.token, r.seconds, r.tokens_per_s);
        return Err(format!("NON SALVATO: la risposta contiene più blocchi di codice. Chiedi un solo file, senza spiegazioni. {recap}."));
    };
    if let Some(p) = file.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    // Ricontrolla: durante la generazione le cartelle possono essere cambiate.
    let final_path = paths::verify(&paths::show(&file), &c.for_writing(), "la scrittura")?;
    let mut o = fs::File::options();
    o.write(true).create_new(!a.overwrite).create(true).truncate(true);
    o.open(&final_path)
        .and_then(|mut f| f.write_all(code.as_bytes()))
        .map_err(|e| format!("Non riesco a scrivere {}: {e}", paths::show(&final_path)))?;
    drafts::record(c, &final_path, code.as_bytes(), false);
    log_store::note_down(name, "riuscito", r.token, r.seconds, r.tokens_per_s);
    Ok(format!(
        "Salvato {}: {} righe, {recap}. È una bozza: leggila prima di eseguirla, poi prova i test.",
        paths::show(&final_path),
        code.lines().count()
    ))
}

fn send_now(mut m: Value) {
    m["jsonrpc"] = json!("2.0");
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{m}");
    let _ = o.flush();
}

/// L'icona e la plancia vivono più a lungo di questa sessione: non devono ereditarne
/// i canali, altrimenti Claude aspetterebbe la loro fine.
#[cfg(windows)]
fn channels_only_ours() {
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
    for h in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: cambia solo un'opzione dei canali di questo processo.
        unsafe { SetHandleInformation(GetStdHandle(h), HANDLE_FLAG_INHERIT, 0) };
    }
}

pub fn run() {
    #[cfg(windows)]
    channels_only_ours();
    let session = tray_icon::mark_session();
    std::thread::spawn(engine::watch);
    std::thread::spawn(limits::follow);
    std::thread::spawn(updates::follow);
    // Anche senza aprire la plancia, prima che Claude Code cancelli i registri vecchi.
    std::thread::spawn(counting::refresh);
    std::thread::spawn(shortcut::refresh);
    std::thread::spawn(|| {
        images::clean_leftovers();
        drafts::waiting();
        queue::tidy();
    });
    if cfg!(windows) && std::env::var_os("GUARDIANO_SENZA_ICONA").is_none() {
        let _ = dashboard::detached(&["icona", "--con-claude"]);
    }
    let closing = Arc::new(AtomicBool::new(false));
    let queue = {
        let closing = closing.clone();
        let ready = |category| {
            let c = config::read_current()?;
            if category == queue::Category::Image { images::ready(&c) } else { suitable(&c).map(drop) }
        };
        std::thread::spawn(move || queue::work(ready, from_queue, &closing))
    };
    let in_progress: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>> = Arc::default();
    for line_text in std::io::stdin().lock().lines() {
        let Ok(line_text) = line_text else { break };
        if line_text.trim().is_empty() {
            continue;
        }
        let Ok(m) = serde_json::from_str::<Value>(&line_text) else {
            send_now(json!({"id": null, "error": {"code": -32700, "message": "JSON non valido"}}));
            continue;
        };
        let (id, p) = (m["id"].clone(), m["params"].clone());
        match m["method"].as_str().unwrap_or("") {
            "notifications/cancelled" => {
                if let Some(a) = in_progress.lock().unwrap().get(&p["requestId"].to_string()) {
                    a.store(true, Ordering::Relaxed);
                }
            }
            _ if id.is_null() => {}
            "initialize" => send_now(json!({"id": id, "result": {
                "protocolVersion": p["protocolVersion"].as_str().unwrap_or("2025-06-18"),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "guardiano", "version": env!("CARGO_PKG_VERSION")},
            }})),
            "ping" => send_now(json!({"id": id, "result": {}})),
            "tools/list" => send_now(json!({"id": id, "result": {"tools": tools()}})),
            "tools/call" => {
                let cancel = Arc::new(AtomicBool::new(false));
                in_progress.lock().unwrap().insert(id.to_string(), cancel.clone());
                let in_progress = in_progress.clone();
                std::thread::spawn(move || {
                    let access_token = &p["_meta"]["progressToken"];
                    let advance = |n| {
                        if !access_token.is_null() {
                            send_now(json!({"method": "notifications/progress", "params": {"progressToken": access_token, "progress": n}}));
                        }
                    };
                    let arguments = if p["arguments"].is_null() { json!({}) } else { p["arguments"].clone() };
                    let r = match p["name"].as_str().unwrap_or("") {
                        "stato" => state(),
                        "metti_in_coda" => queue::add_item(arguments),
                        "coda" => queue::show(&arguments, &cancel),
                        "apri_plancia" => dashboard::open_detached(),
                        "esegui_isolato" => config::read_current().and_then(|c| {
                            let p = serde_json::from_value(arguments).map_err(|e| format!("Argomenti non validi: {e}"))?;
                            sandbox::execute(&c, &p, &cancel)
                        }),
                        n @ ("rispondi" | "genera_su_file") => delegate(n, arguments, &cancel, advance),
                        n => Err(format!("Strumento sconosciuto: {n}")),
                    };
                    in_progress.lock().unwrap().remove(&id.to_string());
                    if !cancel.load(Ordering::Relaxed) {
                        let error = r.is_err();
                        let text = r.unwrap_or_else(|e| e);
                        send_now(json!({"id": id, "result": {"content": [{"type": "text", "text": text}], "isError": error}}));
                    }
                });
            }
            n => send_now(json!({"id": id, "error": {"code": -32601, "message": format!("Metodo sconosciuto: {n}")}})),
        }
    }
    // Claude ha chiuso la sessione: ferma la generazione. I lavori in coda restano per la prossima.
    closing.store(true, Ordering::Relaxed);
    for a in in_progress.lock().unwrap().values() {
        a.store(true, Ordering::Relaxed);
    }
    for _ in 0..20 {
        if in_progress.lock().unwrap().is_empty() && queue.is_finished() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    drop(session);
    tray_icon::if_last_session(engine::close);
}
