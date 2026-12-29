mod aggiornamenti;
mod coda;
mod collegamento;
mod config;
mod consigli;
mod conteggio;
mod decisione;
mod diretto;
mod elenco;
mod firewall;
mod hardware;
mod icona;
mod immagini;
mod isolato;
mod istruzioni;
mod limiti;
mod mcp;
mod modello;
mod motore;
mod percorsi;
mod plancia;
mod registro;
mod ripetizioni;
mod ruoli;
mod storia;
mod taratura;
mod uso;
mod versione;

use std::io::Read;

const AIUTO: &str = "Uso: guardiano [apri | icona | plancia | collegamento | firewall | mcp | barra | ruoli | taratura]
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
           prova il modello e ricava i limiti da consigliare";

/// Claude Code invia i dati della sessione e mostra la riga stampata qui.
fn barra() {
    let mut t = String::new();
    let _ = std::io::stdin().read_to_string(&mut t);
    let mut l = limiti::leggi();
    if let Ok(v) = serde_json::from_str(&t)
        && l.da_barra(&v, limiti::adesso())
    {
        let _ = limiti::cambia(|nuovi| {
            nuovi.da_barra(&v, limiti::adesso());
        });
    }
    let p = |f: &Option<limiti::Finestra>| f.as_ref().map_or("n.d.".into(), |f| format!("{:.0}%", f.percento));
    println!("Piano: 5 ore {} · settimana {}", p(&l.cinque_ore), p(&l.settimana));
}

fn riferisci(r: Result<(), String>) {
    if let Err(e) = r {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("mcp") => mcp::avvia(),
        Some("barra") => barra(),
        Some("ruoli") => ruoli::applica(),
        Some("taratura") => {
            let r = taratura::avvia(std::env::args().nth(2).as_deref().unwrap_or(""));
            riferisci(r.map(|r| {
                println!("Tetto di RAM {} GB, contesto fino a {} token, {:.0} token/s.", r.ram_gb, r.contesto_massimo, r.token_s);
            }));
        }
        Some("firewall") if std::env::args().nth(2).as_deref() == Some("mostra") => {
            riferisci(firewall::mostra().map(|c| println!("{c}")));
        }
        Some("firewall") => {
            let v = firewall::esegui(std::env::args().nth(2).as_deref().unwrap_or("verifica"));
            let testo = |n: &str| v[n].as_str().unwrap_or("").to_string();
            println!("Regola del firewall: {}. {}", testo("stato"), testo("testo"));
            riferisci(if v["errore"].is_null() { Ok(()) } else { Err(testo("errore")) });
        }
        Some("apri") => riferisci(plancia::apri_a_parte().map(drop)),
        Some("collegamento") => riferisci(collegamento::crea(false)),
        Some("plancia") => riferisci(plancia::avvia()),
        Some("icona") => riferisci(icona::avvia(std::env::args().any(|a| a == "--con-claude"))),
        // Doppio clic: i due programmi restano aperti senza finestra nera.
        None => {
            if cfg!(windows) {
                riferisci(plancia::a_parte(&["icona"]));
            }
            riferisci(plancia::apri_a_parte().map(drop));
        }
        _ => println!("{AIUTO}"),
    }
}
