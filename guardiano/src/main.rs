mod updates;
mod queue;
mod shortcut;
mod config;
mod recommendations;
mod compare;
mod counting;
mod decision;
mod direct;
mod drafts;
mod catalog;
mod firewall;
mod hardware;
mod tray_icon;
mod images;
mod sandbox;
mod instructions;
mod limits;
mod mcp;
mod measures;
mod model;
mod model_files;
mod network;
mod engine;
mod paths;
mod dashboard;
mod qr;
mod log_store;
mod repetitions;
mod scores;
mod roles;
mod story;
mod tuning;
mod usage_level;
mod version;

use std::io::Read;

const HELP: &str = "Uso: guardiano [apri | icona | plancia | collegamento | firewall | mcp | barra | ruoli | taratura | versione]
  icona    mostra l'icona vicino all'orologio e apre la plancia (predefinito)
  plancia  apre la pagina di controllo
  apri     come plancia, ma lascia libera questa finestra
  collegamento
           mette il Guardiano nel menu Start, per usarlo senza Claude
  firewall [aggiungi | togli | mostra]
           verifica la regola che toglie internet ai modelli, la aggiunge, la toglie
           o mostra i comandi senza eseguirli
  mcp      collega Claude al modello locale
  barra    barra di stato di Claude Code con i limiti del piano
  ruoli    applica agli agenti il modello scelto nella plancia
  taratura (nome del modello)
           prova il modello e ricava i limiti da consigliare
  versione dice quale versione è";

/// Claude Code invia i dati della sessione e mostra la riga stampata qui.
fn status_bar() {
    let mut t = String::new();
    let _ = std::io::stdin().read_to_string(&mut t);
    let mut l = limits::read_current();
    if let Ok(v) = serde_json::from_str(&t)
        && l.absorb_status_bar(&v, limits::unix_now())
    {
        let _ = limits::change(|new_ones| {
            new_ones.absorb_status_bar(&v, limits::unix_now());
        });
    }
    let p = |f: &Option<limits::Window>| f.as_ref().map_or("n.d.".into(), |f| format!("{:.0}%", f.percent));
    println!("Piano: 5 ore {} · settimana {}", p(&l.five_hours), p(&l.week));
}

fn report_result(r: Result<(), String>) {
    if let Err(e) = r {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("mcp") => mcp::run(),
        Some("barra") => status_bar(),
        Some("ruoli") => roles::apply(),
        Some("versione") => println!("{}", version::LABEL),
        Some("taratura") => {
            let r = tuning::run(std::env::args().nth(2).as_deref().unwrap_or(""));
            report_result(r.map(|r| {
                println!("Tetto di RAM {} GB, contesto fino a {} token, {:.0} token/s.", r.ram_gb, r.max_context, r.tokens_per_s);
            }));
        }
        Some("firewall") if std::env::args().nth(2).as_deref() == Some("mostra") => {
            report_result(firewall::show().map(|c| println!("{c}")));
        }
        Some("firewall") => {
            let v = firewall::execute(std::env::args().nth(2).as_deref().unwrap_or("verifica"));
            let text = |n: &str| v[n].as_str().unwrap_or("").to_string();
            println!("Regola del firewall: {}. {}", text("stato"), text("testo"));
            report_result(if v["errore"].is_null() { Ok(()) } else { Err(text("errore")) });
        }
        Some("apri") => report_result(dashboard::open_detached().map(drop)),
        Some("collegamento") => report_result(shortcut::create_new_item(false)),
        Some("plancia") => report_result(dashboard::run(std::env::args().any(|a| a == dashboard::SUCCEED))),
        Some("icona") => report_result(tray_icon::run(std::env::args().any(|a| a == "--con-claude"))),
        // Doppio clic: i due programmi restano aperti senza finestra nera.
        None => {
            if cfg!(windows) {
                report_result(dashboard::detached(&["icona"]));
            }
            report_result(dashboard::open_detached().map(drop));
        }
        _ => println!("{HELP}"),
    }
}
