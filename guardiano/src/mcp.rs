//! Strumenti offerti a Claude: un messaggio JSON per riga su stdin e stdout.
use crate::config::Config;
use crate::decisione::{self, Decisione, Scelta};
use crate::modello::{self, Richiesta};
use crate::uso::{self, Uso};
use crate::{aggiornamenti, coda, collegamento, config, conteggio, elenco, hardware, icona, immagini, isolato, limiti, motore, percorsi, plancia, registro, ruoli, versione};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn strumenti() -> Value {
    let testo = |d: &str| json!({"type": "string", "description": d});
    let mut comuni = json!({
        "compito": testo("Un solo compito, con vincoli e formato della risposta"),
        "contesto": testo("Interfaccia, tipi, test: tutto ciò che serve, completo"),
        "ruolo": testo("Una frase, con linguaggio e versione"),
        "file_contesto": {"type": "array", "items": {"type": "string"}, "description": "File letti dal programma: percorsi completi, o relativi a una cartella di lettura, per esempio src/a.py. Così non devi copiarne il testo"},
        "max_token": {"type": "integer", "minimum": 1},
        "temperatura": {"type": "number", "minimum": 0, "maximum": 1.5},
        "modello": testo("Nome di un modello elencato da stato. Predefinito: quello scelto dall'utente. Cambiare modello costa un riavvio di 10-30 secondi"),
        "ragiona": {"type": "boolean", "description": "Attiva il ragionamento: più lento, predefinito no"},
    });
    let rispondi = json!({"type": "object", "properties": comuni, "required": ["compito"]});
    comuni["file"] = testo("Nome del file da creare, che finisce nella cartella delle bozze, o percorso completo in una cartella consentita");
    comuni["sovrascrivi"] = json!({"type": "boolean", "description": "Predefinito no"});
    let mut in_coda = comuni.clone();
    in_coda["tipo"] = json!({"type": "string", "enum": ["testo", "immagine"]});
    in_coda["priorita"] = json!({"type": "integer", "description": "Più alta passa prima, predefinita 0. Le immagini passano comunque avanti ai testi."});
    in_coda["larghezza"] = json!({"type": "integer", "description": "Solo immagini: da 256 a 2048, multiplo di 16, predefinita 1024. In tutto al massimo i pixel di 1536x1536; oltre 1024x1024 servono diversi minuti"});
    in_coda["altezza"] = in_coda["larghezza"].clone();
    in_coda["seme"] = json!({"type": "integer", "minimum": 0, "description": "Solo immagini: lo stesso seme ripete la stessa immagine"});
    json!([
        {"name": "metti_in_coda", "inputSchema": {"type": "object", "properties": in_coda, "required": ["tipo", "compito", "file"]},
         "description": "Accoda un compito per il modello locale e risponde subito. Il risultato va nel file. In locale ne gira uno solo alla volta. Per le immagini il compito è la descrizione, lunga e precisa, e il file è un .png."},
        {"name": "coda", "inputSchema": {"type": "object", "properties": {
            "aspetta_secondi": {"type": "integer", "minimum": 0, "maximum": 300, "description": "Aspetta che finisca un lavoro di questo progetto"},
            "annulla": {"type": "integer", "description": "Numero del lavoro da togliere"},
         }},
         "description": "Mostra i lavori in coda, il motivo dell'attesa e gli esiti."},
        {"name": "stato", "inputSchema": {"type": "object", "properties": {}},
         "description": "Consiglia se usare cloud o modello locale, in base a hardware e limiti del piano. Dice anche quali cartelle sono consentite."},
        {"name": "rispondi", "inputSchema": rispondi,
         "description": "Affida un compito al modello locale e restituisce il testo. Per riassunti, estrazioni da file lunghi, revisioni, conversioni."},
        {"name": "genera_su_file", "inputSchema": {"type": "object", "properties": comuni, "required": ["compito", "file"]},
         "description": "Affida al modello locale la scrittura di un file e lo salva in una cartella consentita, senza restituirne il contenuto. Leggi il file prima di eseguirlo."},
        {"name": "esegui_isolato", "inputSchema": {"type": "object", "required": ["immagine", "comando"], "properties": {
            "immagine": testo("Immagine Docker già presente sul PC, per esempio python:3.13-slim"),
            "comando": {"type": "array", "items": {"type": "string"}, "minItems": 1, "description": "Programma e argomenti, per esempio [\"python\", \"test_a.py\"]"},
            "cartella": testo("Predefinita: la prima cartella in cui il modello locale può scrivere"),
         }},
         "description": "Esegue codice o test scritti dal modello locale in un contenitore senza rete. Vede solo la cartella delle bozze, in sola lettura, montata in /bozze; può scrivere in /tmp. È l'unico modo per eseguire quel codice senza chiedere all'utente."},
        {"name": "apri_plancia", "inputSchema": {"type": "object", "properties": {}},
         "description": "Apre sul PC dell'utente la pagina con lo stato e tutti i parametri. Solo se l'utente lo chiede."},
    ])
}

fn consiglio(d: &Decisione) -> String {
    let c = match d.scelta {
        Scelta::Equilibrio => "EQUILIBRIO: usa le regole normali",
        Scelta::Locale => "PREFERISCI LOCALE: parti dal modello locale e passa a Claude solo ciò che non può gestire",
        Scelta::Cloud => "PREFERISCI CLOUD: non usare il modello locale",
        Scelta::Aspetta => "ASPETTA: rimanda i compiti non urgenti e avvisa l'utente",
    };
    if d.motivi.is_empty() { format!("{c}.") } else { format!("{c}. Motivo: {}.", d.motivi.join("; ")) }
}

fn finestra(nome: &str, f: &Option<limiti::Finestra>) -> String {
    match f {
        Some(f) => {
            let ora = limiti::adesso();
            let min = f.azzeramento.saturating_sub(ora) / 60;
            format!("{nome} {:.0}% (si azzera tra {}h{:02}, letto {} min fa)", f.percento, min / 60, min % 60, ora.saturating_sub(f.letto) / 60)
        }
        None => format!("{nome} sconosciuto"),
    }
}

/// Solo se il Regista ha davvero una scelta da fare.
fn modelli_di_testo(c: &Config) -> String {
    let nomi: Vec<String> = c
        .del_tipo(elenco::Tipo::Testo)
        .map(|m| {
            let ruolo = match &m.file {
                f if *f == c.modello_normale => ", principale",
                f if *f == c.modello_leggero => ", leggero",
                _ => "",
            };
            format!("{}{ruolo}{}", m.nome, if m.uncensored() { ", uncensored" } else { "" })
        })
        .collect();
    if nomi.len() < 2 || !motore::gestito(c) {
        String::new()
    } else if c.ruolo_locale == elenco::AUTOMATICO {
        format!("Modelli di testo, puoi sceglierne uno con \"modello\": {}.\n", nomi.join("; "))
    } else {
        format!("Modello di testo fissato dall'utente: {}.\n", c.trova(&c.ruolo_locale).map_or("", |m| &m.nome))
    }
}

fn stato() -> Result<String, String> {
    let c = config::leggi()?;
    let in_uso = modello::prendi_turno()?.is_none();
    let mut l = hardware::leggi_media();
    let lim = limiti::leggi();
    let acceso = modello::pronto(&c);
    motore::completa(&mut l, acceso.is_ok());
    let mut d = decisione::decidi(&c, &l, &lim, in_uso);
    let (livello, uso) = motore::prossimo(&c, &d);
    let c = uso::applica(&c, uso, c.per_livello(livello));
    let modello = match acceso {
        Ok((nome, n)) => {
            let avviso = match n {
                // Un modello del Guardiano si riavvia da solo con il contesto giusto.
                Some(n) if n < c.contesto.into() && motore::caricato().is_none() => format!(" ATTENZIONE: il server ha solo {n} token di contesto."),
                _ => String::new(),
            };
            format!("Modello locale: {nome}, {}.{avviso}", if in_uso { "OCCUPATO" } else { "libero" })
        }
        Err(_) if in_uso => "Modello locale: OCCUPATO, sta cambiando modello o generando un'immagine.".to_string(),
        Err(_) if motore::gestito(&c) => "Modello locale: a riposo, si avvia da solo al primo compito.".to_string(),
        Err(e) => {
            d.senza_modello(&e);
            format!("Modello locale: NON DISPONIBILE. {e}")
        }
    };
    let v = |x: Option<u32>, u: &str| x.map_or("n.d.".into(), |x| format!("{x}{u}"));
    Ok(format!(
        "{}{}\n{modello}{}\nHardware: GPU {} (punto caldo {}), carico GPU {}, CPU {}, RAM libera {}.\nPiano Claude: {}; {}.\nCartelle: scrive in {}; legge da {}.\nLimiti: {} token in tutto, {} di risposta{}.\nPull request: {}.\nImmagini: {}.\n{}{}",
        versione::piu_nuova_installata().map_or(String::new(), |v| format!(
            "AGGIORNAMENTO: è installata la versione {v}, questa sessione usa ancora la {}. Dillo all'utente: vale dalla prossima sessione, o subito con /reload-plugins.\n",
            versione::QUESTA
        )),
        consiglio(&d),
        if uso == Uso::Leggero || motore::gestito(&c) && c.per_livello(livello) == c.modello_leggero {
            " LIVELLO LEGGERO: affida solo testi e codice semplice, il resto a Sonnet."
        } else if uso == Uso::Massimo && d.permette_locale() {
            " LIVELLO MASSIMO: dividi il lavoro in compiti ben definiti per affidarne di più al modello locale."
        } else {
            ""
        },
        v(l.gpu_temp, " °C"),
        v(l.gpu_hotspot, " °C"),
        v(l.gpu_carico, "%"),
        v(l.cpu_carico, "%"),
        l.ram_libera_gb.map_or("n.d.".into(), |x| format!("{x} GB")),
        finestra("5 ore", &lim.cinque_ore),
        finestra("settimana", &lim.settimana),
        c.per_scrivere().join("; "),
        c.per_leggere().join("; "),
        c.contesto,
        c.max_token,
        if uso == Uso::Personalizzato { String::new() } else { format!(", uso del PC {}", uso.nome()) },
        match c.unione_pr {
            config::UnionePr::Automatica => "unione automatica a main, quando i controlli sono superati",
            config::UnionePr::Chiedi => "chiedi all'utente prima di unire a main",
        },
        if immagini::installato(&c) {
            "modello locale pronto, usa metti_in_coda con tipo immagine"
        } else {
            "nessun modello installato"
        },
        modelli_di_testo(&c),
        ruoli::riepilogo(&c),
    ))
}

fn affida(nome: &str, argomenti: Value, annulla: &AtomicBool, avanza: impl FnMut(u64)) -> Result<String, String> {
    let c = config::leggi()?;
    let a: Richiesta = serde_json::from_value(argomenti).map_err(|e| format!("Argomenti non validi: {e}"))?;
    if a.compito.trim().is_empty() {
        return Err("Manca il compito.".into());
    }
    config::prepara_bozze(&c)?;
    let file = if nome == "genera_su_file" {
        let f = percorsi::verifica(a.file.as_deref().unwrap_or(""), &c.per_scrivere(), "la scrittura")?;
        if f.exists() && !a.sovrascrivi {
            return Err(format!("Il file esiste già: {}", percorsi::mostra(&f)));
        }
        Some(f)
    } else {
        None
    };
    let turno = if coda::precedenza() { None } else { modello::aspetta_turno()? };
    let Some(_turno) = turno else {
        return Err("OCCUPATO: il modello locale sta già lavorando. Affida a Sonnet le parti indipendenti; usa metti_in_coda se possono aspettare o se il piano Claude è oltre soglia.".into());
    };
    let d = adatto(&c)?;
    genera(nome, &c, &a, file, &d, annulla, avanza)
}

/// A turno preso: il PC e le scelte dell'utente permettono di usare il modello locale?
fn adatto(c: &Config) -> Result<Decisione, String> {
    motore::nessun_generatore()?;
    let mut l = hardware::leggi_media();
    motore::completa(&mut l, modello::pronto(c).is_ok());
    let d = decisione::decidi(c, &l, &limiti::leggi(), false);
    if d.permette_locale() { Ok(d) } else { Err(consiglio(&d)) }
}

/// Un lavoro della coda, a turno già preso.
fn dalla_coda(tipo: coda::Tipo, argomenti: Value, annulla: &AtomicBool) -> Result<String, String> {
    let c = config::leggi()?;
    if tipo == coda::Tipo::Immagine {
        let a = serde_json::from_value(argomenti).map_err(|e| format!("Argomenti non validi: {e}"))?;
        return immagini::genera(&c, &a, annulla);
    }
    let a: Richiesta = serde_json::from_value(argomenti).map_err(|e| format!("Argomenti non validi: {e}"))?;
    let file = percorsi::verifica(a.file.as_deref().unwrap_or(""), &c.per_scrivere(), "la scrittura")?;
    if file.exists() && !a.sovrascrivi {
        return Err(format!("Il file esiste già: {}", percorsi::mostra(&file)));
    }
    genera("genera_su_file", &c, &a, Some(file), &adatto(&c)?, annulla, |_| ())
}

fn genera(
    nome: &str,
    c: &Config,
    a: &Richiesta,
    file: Option<PathBuf>,
    d: &Decisione,
    annulla: &AtomicBool,
    mut avanza: impl FnMut(u64),
) -> Result<String, String> {
    // Se l'utente ha fissato il modello di questo ruolo, vale la sua scelta.
    let scelto = match a.modello.as_str() {
        m if !m.is_empty() && c.ruolo_locale == elenco::AUTOMATICO => Some(c.scegli(m, elenco::Tipo::Testo)?),
        _ => None,
    };
    let (usato, c) = motore::prepara(c, d, scelto, annulla).inspect_err(|_| registro::annota(nome, "errore", 0, 0.0, None))?;
    let c = &c;
    let r = modello::genera(c, a, annulla, |n, _| if n.is_multiple_of(100) { avanza(n) }).inspect_err(|_| registro::annota(nome, "errore", 0, 0.0, None));
    motore::usato(c);
    let r = r?;
    conteggio::locale(&r.consumo);
    let nome_usato = usato.and_then(|f| c.trova(&f).map(|m| format!(", {}", m.nome))).unwrap_or_default();
    let velocita = r.token_s.map_or(String::new(), |v| format!(", {v:.0} token/s"));
    let riepilogo = format!("{} token in {:.1} s{velocita}{nome_usato}", r.token, r.secondi);
    if let Some(f) = r.fermata {
        registro::annota(nome, f.tipo, r.token, r.secondi, r.token_s);
        let inizio = r.testo.char_indices().rev().nth(299).map_or(0, |(i, _)| i);
        let consiglio = match f.tipo {
            "hardware" => "Passa il compito a Sonnet e lascia riposare il PC.",
            "utente" => "L'utente vuole fermare il modello locale: passa il compito a Sonnet.",
            _ => "Non chiedere di continuare: riparti con un compito più piccolo, oppure passalo a Sonnet dopo due tentativi.",
        };
        return Err(format!(
            "FERMATO ({}): {}. {riepilogo}. Non è stato salvato nulla.\n{consiglio}\nUltimi caratteri:\n{}",
            f.tipo, f.testo, &r.testo[inizio..]
        ));
    }
    let Some(file) = file else {
        registro::annota(nome, "riuscito", r.token, r.secondi, r.token_s);
        return Ok(format!("{}\n\n[modello locale: {riepilogo}]", r.testo.trim()));
    };
    let Some(codice) = modello::solo_codice(&r.testo) else {
        registro::annota(nome, "non salvato", r.token, r.secondi, r.token_s);
        return Err(format!("NON SALVATO: la risposta contiene più blocchi di codice. Chiedi un solo file, senza spiegazioni. {riepilogo}."));
    };
    if let Some(p) = file.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    // Ricontrolla: durante la generazione le cartelle possono essere cambiate.
    let finale = percorsi::verifica(&percorsi::mostra(&file), &c.per_scrivere(), "la scrittura")?;
    let mut o = fs::File::options();
    o.write(true).create_new(!a.sovrascrivi).create(true).truncate(true);
    o.open(&finale)
        .and_then(|mut f| f.write_all(codice.as_bytes()))
        .map_err(|e| format!("Non riesco a scrivere {}: {e}", percorsi::mostra(&finale)))?;
    registro::annota(nome, "riuscito", r.token, r.secondi, r.token_s);
    Ok(format!(
        "Salvato {}: {} righe, {riepilogo}. È una bozza: leggila prima di eseguirla, poi prova i test.",
        percorsi::mostra(&finale),
        codice.lines().count()
    ))
}

fn invia(mut m: Value) {
    m["jsonrpc"] = json!("2.0");
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{m}");
    let _ = o.flush();
}

/// L'icona e la plancia vivono più a lungo di questa sessione: non devono ereditarne
/// i canali, altrimenti Claude aspetterebbe la loro fine.
#[cfg(windows)]
fn canali_solo_nostri() {
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
    for h in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: cambia solo un'opzione dei canali di questo processo.
        unsafe { SetHandleInformation(GetStdHandle(h), HANDLE_FLAG_INHERIT, 0) };
    }
}

pub fn avvia() {
    #[cfg(windows)]
    canali_solo_nostri();
    let sessione = icona::segna_sessione();
    std::thread::spawn(motore::sorveglia);
    std::thread::spawn(limiti::segui);
    std::thread::spawn(aggiornamenti::segui);
    // Anche senza aprire la plancia, prima che Claude Code cancelli i registri vecchi.
    std::thread::spawn(conteggio::aggiorna);
    std::thread::spawn(collegamento::aggiorna);
    if cfg!(windows) && std::env::var_os("GUARDIANO_SENZA_ICONA").is_none() {
        let _ = plancia::a_parte(&["icona", "--con-claude"]);
    }
    let chiusura = Arc::new(AtomicBool::new(false));
    let coda = {
        let chiusura = chiusura.clone();
        let pronto = |tipo| {
            let c = config::leggi()?;
            if tipo == coda::Tipo::Immagine { immagini::pronto(&c) } else { adatto(&c).map(drop) }
        };
        std::thread::spawn(move || coda::lavora(pronto, dalla_coda, &chiusura))
    };
    let in_corso: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>> = Arc::default();
    for riga in std::io::stdin().lock().lines() {
        let Ok(riga) = riga else { break };
        if riga.trim().is_empty() {
            continue;
        }
        let Ok(m) = serde_json::from_str::<Value>(&riga) else {
            invia(json!({"id": null, "error": {"code": -32700, "message": "JSON non valido"}}));
            continue;
        };
        let (id, p) = (m["id"].clone(), m["params"].clone());
        match m["method"].as_str().unwrap_or("") {
            "notifications/cancelled" => {
                if let Some(a) = in_corso.lock().unwrap().get(&p["requestId"].to_string()) {
                    a.store(true, Ordering::Relaxed);
                }
            }
            _ if id.is_null() => {}
            "initialize" => invia(json!({"id": id, "result": {
                "protocolVersion": p["protocolVersion"].as_str().unwrap_or("2025-06-18"),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "guardiano", "version": env!("CARGO_PKG_VERSION")},
            }})),
            "ping" => invia(json!({"id": id, "result": {}})),
            "tools/list" => invia(json!({"id": id, "result": {"tools": strumenti()}})),
            "tools/call" => {
                let annulla = Arc::new(AtomicBool::new(false));
                in_corso.lock().unwrap().insert(id.to_string(), annulla.clone());
                let in_corso = in_corso.clone();
                std::thread::spawn(move || {
                    let gettone = &p["_meta"]["progressToken"];
                    let avanza = |n| {
                        if !gettone.is_null() {
                            invia(json!({"method": "notifications/progress", "params": {"progressToken": gettone, "progress": n}}));
                        }
                    };
                    let argomenti = if p["arguments"].is_null() { json!({}) } else { p["arguments"].clone() };
                    let r = match p["name"].as_str().unwrap_or("") {
                        "stato" => stato(),
                        "metti_in_coda" => coda::aggiungi(argomenti),
                        "coda" => coda::mostra(&argomenti, &annulla),
                        "apri_plancia" => plancia::apri_a_parte(),
                        "esegui_isolato" => config::leggi().and_then(|c| {
                            let p = serde_json::from_value(argomenti).map_err(|e| format!("Argomenti non validi: {e}"))?;
                            isolato::esegui(&c, &p, &annulla)
                        }),
                        n @ ("rispondi" | "genera_su_file") => affida(n, argomenti, &annulla, avanza),
                        n => Err(format!("Strumento sconosciuto: {n}")),
                    };
                    in_corso.lock().unwrap().remove(&id.to_string());
                    if !annulla.load(Ordering::Relaxed) {
                        let errore = r.is_err();
                        let testo = r.unwrap_or_else(|e| e);
                        invia(json!({"id": id, "result": {"content": [{"type": "text", "text": testo}], "isError": errore}}));
                    }
                });
            }
            n => invia(json!({"id": id, "error": {"code": -32601, "message": format!("Metodo sconosciuto: {n}")}})),
        }
    }
    // Claude ha chiuso la sessione: ferma la generazione. I lavori in coda restano per la prossima.
    chiusura.store(true, Ordering::Relaxed);
    for a in in_corso.lock().unwrap().values() {
        a.store(true, Ordering::Relaxed);
    }
    for _ in 0..20 {
        if in_corso.lock().unwrap().is_empty() && coda.is_finished() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    drop(sessione);
    icona::se_ultima_sessione(motore::chiudi);
}
