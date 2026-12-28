mod config;
mod consigli;
mod decisione;
mod hardware;
mod limiti;
mod mcp;
mod modello;
mod percorsi;
mod plancia;
mod registro;
mod ripetizioni;

use std::io::Read;

const AIUTO: &str = "Uso: guardiano [plancia | mcp | barra]
  plancia  apre la pagina di controllo (predefinito)
  mcp      collega Claude al modello locale
  barra    riceve i limiti del piano dalla barra di stato di Claude Code";

/// Claude Code invia i dati della sessione e mostra la riga stampata qui.
fn barra() {
    let mut t = String::new();
    let _ = std::io::stdin().read_to_string(&mut t);
    let mut l = limiti::leggi();
    if let Ok(v) = serde_json::from_str(&t)
        && l.da_barra(&v, limiti::adesso())
    {
        let _ = limiti::scrivi(&l);
    }
    let p = |f: &Option<limiti::Finestra>| f.as_ref().map_or("n.d.".into(), |f| format!("{:.0}%", f.percento));
    println!("Piano: 5 ore {} · settimana {}", p(&l.cinque_ore), p(&l.settimana));
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("mcp") => mcp::avvia(),
        Some("barra") => barra(),
        None | Some("plancia") => {
            if let Err(e) = plancia::avvia() {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        _ => println!("{AIUTO}"),
    }
}
