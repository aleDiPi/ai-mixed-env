//! L'elenco dei modelli disponibili: che cosa sa fare ognuno, i suoi file e i suoi limiti.
//! Il resto del programma chiede qui, senza conoscere nessun modello per nome.
use crate::config::Config;
use crate::decisione::Livello;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::fs;
use std::io::Read;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tipo {
    /// Con llama-server.
    Testo,
    /// Con sd-cli di stable-diffusion.cpp.
    Immagini,
}

/// Il percorso del file identifica il modello.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Modello {
    pub file: String,
    pub nome: String,
    pub tipo: Tipo,
    #[serde(default = "ram")]
    pub ram_gb: f64,
    // Solo immagini
    #[serde(default)]
    pub encoder: String,
    #[serde(default)]
    pub vae: String,
    #[serde(default = "passi")]
    pub passi: u32,
    #[serde(default = "guida")]
    pub guida: f64,
    /// La sequenza dei passi (sigmas) che certi modelli rapidi richiedono: numeri separati
    /// da virgole o un nome noto a sd-cli. Vuota: quella predefinita.
    #[serde(default)]
    pub sequenza: String,
    /// Il file con cui certi modelli guardano l'immagine da modificare. Vuoto non si scrive:
    /// le versioni che non lo conoscono leggono ancora la configurazione.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub visione: String,
}

fn ram() -> f64 {
    4.0
}

fn passi() -> u32 {
    16
}

fn guida() -> f64 {
    1.0
}

impl Modello {
    pub fn nuovo(file: &str, tipo: Tipo) -> Self {
        Modello { file: file.into(), nome: nome_da_file(file), tipo, ram_gb: ram(), encoder: String::new(), vae: String::new(), passi: passi(), guida: guida(), sequenza: String::new(), visione: String::new() }
    }

    /// Lo dichiara il nome del file: è solo un'etichetta.
    pub fn uncensored(&self) -> bool {
        let f = self.file.to_lowercase();
        ["abliterat", "uncensored", "heretic"].iter().any(|x| f.contains(x))
    }
}

/// Il nome del file senza cartella, estensione e numero della parte.
pub fn nome_da_file(file: &str) -> String {
    let f = file.rsplit(['/', '\\']).next().unwrap_or("");
    let f = f.strip_suffix(".gguf").or_else(|| f.strip_suffix(".safetensors")).unwrap_or(f);
    let parte = f.len().checked_sub(15).and_then(|n| f.split_at_checked(n)).filter(|(_, p)| p.starts_with('-') && p[6..].starts_with("-of-"));
    parte.map_or(f, |(nome, _)| nome).chars().take(80).collect()
}

impl Config {
    pub fn trova(&self, file: &str) -> Option<&Modello> {
        self.modelli.iter().find(|m| m.file == file)
    }

    /// Per nome o per file, come lo scrive Claude o la plancia.
    pub fn scegli(&self, quale: &str, tipo: Tipo) -> Result<&Modello, String> {
        self.modelli.iter().find(|m| m.tipo == tipo && (m.file == quale || m.nome.eq_ignore_ascii_case(quale))).ok_or_else(|| {
            let nomi: Vec<&str> = self.del_tipo(tipo).map(|m| m.nome.as_str()).collect();
            let quali = if nomi.is_empty() { "nessuno".to_string() } else { nomi.join(", ") };
            format!("Modello sconosciuto: {quale}. Disponibili: {quali}.")
        })
    }

    pub fn del_tipo(&self, tipo: Tipo) -> impl Iterator<Item = &Modello> {
        self.modelli.iter().filter(move |m| m.tipo == tipo)
    }

    /// Il file da usare per i compiti di Claude: quello del ruolo, se l'utente ne ha fissato uno.
    pub fn per_livello(&self, l: Livello) -> &str {
        match l {
            Livello::Leggero => &self.modello_leggero,
            Livello::Normale if self.ruolo_locale == AUTOMATICO => &self.modello_normale,
            Livello::Normale => &self.ruolo_locale,
        }
    }

    pub fn per_immagini(&self) -> Option<&Modello> {
        self.trova(&self.modello_immagini).filter(|_| !self.programma_immagini.is_empty())
    }

    pub fn verifica_modelli(&self) -> Result<(), String> {
        for (i, m) in self.modelli.iter().enumerate() {
            if m.nome.trim().is_empty() || m.nome.chars().count() > 80 || m.nome.chars().any(char::is_control) {
                return Err("Ogni modello ha un nome, al massimo di 80 caratteri.".into());
            }
            if m.file.is_empty() {
                return Err(format!("{}: manca il file.", m.nome));
            }
            if self.modelli[..i].iter().any(|x| x.file == m.file) {
                return Err(format!("{} è già nell'elenco.", m.file));
            }
            if self.modelli[..i].iter().any(|x| x.nome.eq_ignore_ascii_case(&m.nome)) {
                return Err(format!("Due modelli si chiamano {}: cambia un nome.", m.nome));
            }
            if !(1.0..=1024.0).contains(&m.ram_gb) || !(1..=50).contains(&m.passi) || !(0.0..=30.0).contains(&m.guida) {
                return Err(format!("{}: il tetto di RAM parte da 1 GB, i passi vanno da 1 a 50, la guida da 0 a 30.", m.nome));
            }
        }
        // Finisce tra gli argomenti di sd-cli: niente spazi e niente che sembri un'opzione.
        if let Some(m) = self.modelli.iter().find(|m| {
            let s = &m.sequenza;
            s.len() > 400 || s.starts_with('-') || !s.chars().all(|c| c.is_ascii_alphanumeric() || ".,-".contains(c))
        }) {
            return Err(format!("{}: la sequenza dei passi è fatta di numeri separati da virgole, senza spazi, o di un nome noto a sd-cli.", m.nome));
        }
        for (ruolo, file, tipo) in [
            ("Modello principale", &self.modello_normale, Tipo::Testo),
            ("Modello leggero", &self.modello_leggero, Tipo::Testo),
            ("Modello locale", &self.ruolo_locale, Tipo::Testo),
            ("Immagini", &self.modello_immagini, Tipo::Immagini),
        ] {
            let libero = file.is_empty() || (ruolo == "Modello locale" && file == AUTOMATICO);
            if !libero && self.trova(file).is_none_or(|m| m.tipo != tipo) {
                return Err(format!("{ruolo}: il modello scelto non è nell'elenco."));
            }
        }
        if self.ruolo_locale.is_empty() { Err("Modello locale: scegli Automatico o un modello.".into()) } else { Ok(()) }
    }
}

pub const AUTOMATICO: &str = "automatico";

const VECCHI: [&str; 7] =
    ["modello_normale", "modello_leggero", "ram_normale_gb", "ram_leggero_gb", "modello_immagini", "encoder_immagini", "ruolo_locale"];

/// La configurazione della versione 0.2.0 teneva un percorso per ogni ruolo.
pub fn da_convertire(v: &Value) -> bool {
    v.as_object().is_some_and(|o| !o.contains_key("modelli") && VECCHI.iter().any(|k| o.contains_key(*k)))
}

pub fn converti(v: &mut Value) {
    let Some(o) = v.as_object_mut() else { return };
    let testo = |o: &Map<String, Value>, k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let mut elenco: Vec<Modello> = vec![];
    for (ruolo, tetto, tipo) in [
        ("modello_normale", "ram_normale_gb", Tipo::Testo),
        ("modello_leggero", "ram_leggero_gb", Tipo::Testo),
        ("modello_immagini", "ram_immagini_gb", Tipo::Immagini),
    ] {
        let tetto = o.remove(tetto);
        let file = testo(o, ruolo);
        if file.is_empty() || elenco.iter().any(|m| m.file == file) {
            continue;
        }
        let mut m = Modello::nuovo(&file, tipo);
        m.ram_gb = tetto.and_then(|t| t.as_f64()).unwrap_or(m.ram_gb);
        if elenco.iter().any(|x| x.nome.eq_ignore_ascii_case(&m.nome)) {
            m.nome += " (2)";
        }
        if tipo == Tipo::Immagini {
            m.encoder = testo(o, "encoder_immagini");
            m.vae = testo(o, "vae_immagini");
            m.passi = o.get("passi_immagini").and_then(Value::as_u64).map_or(m.passi, |n| n as u32);
        }
        elenco.push(m);
    }
    for k in ["encoder_immagini", "vae_immagini", "passi_immagini"] {
        o.remove(k);
    }
    // "Sempre il leggero" diventa la scelta di quel modello.
    if testo(o, "ruolo_locale") == "leggero" {
        let leggero = testo(o, "modello_leggero");
        o.insert("ruolo_locale".into(), json!(if leggero.is_empty() { AUTOMATICO } else { &leggero }));
    }
    o.insert("modelli".into(), json!(elenco));
}

// --- Ricerca dei file da aggiungere ---

/// Il campo "architettura" con cui comincia un file GGUF.
fn architettura(f: &Path) -> Option<String> {
    let mut r = fs::File::open(f).ok()?.take(4096);
    let mut n = |quanti: usize| {
        let mut b = vec![0; quanti];
        r.read_exact(&mut b).ok().map(|()| b)
    };
    if n(4)? != b"GGUF" {
        return None;
    }
    n(20)?; // versione, numero dei tensori, numero dei campi
    let lungo = u64::from_le_bytes(n(8)?.try_into().ok()?);
    let nome = n(usize::try_from(lungo).ok().filter(|l| *l < 200)?)?;
    let tipo = n(4)?;
    if nome != b"general.architecture" || tipo != [8, 0, 0, 0] {
        return None;
    }
    let lungo = u64::from_le_bytes(n(8)?.try_into().ok()?);
    String::from_utf8(n(usize::try_from(lungo).ok().filter(|l| *l < 200)?)?).ok()
}

/// Una proposta: l'utente può cambiarla. Nessun tipo per i file che da soli non servono.
fn indovina(f: &Path) -> Option<Tipo> {
    const IMMAGINI: [&str; 14] =
        ["flux", "sd1", "sd2", "sd3", "sdxl", "qwen_image", "lumina2", "hidream", "auraflow", "chroma", "z_image", "pixart", "cosmos", "wan"];
    let nome = f.file_name()?.to_string_lossy().to_lowercase();
    if nome.starts_with("ae.") || ["vae", "text_encoder", "clip_", "t5xxl"].iter().any(|x| nome.contains(x)) {
        return None;
    }
    if nome.ends_with(".safetensors") || nome.starts_with("flux") {
        return Some(Tipo::Immagini);
    }
    match architettura(f).as_deref() {
        Some("clip") => None,
        Some(a) if IMMAGINI.contains(&a) => Some(Tipo::Immagini),
        _ => Some(Tipo::Testo),
    }
}

fn e_modello(f: &Path) -> bool {
    let n = f.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    // Di un modello diviso in parti conta solo la prima.
    let altra_parte = n.contains("-of-") && !n.contains("-00001-of-");
    (n.ends_with(".gguf") || n.ends_with(".safetensors")) && !altra_parte
}

/// Percorso di un file, o di una cartella in cui cercare. Non apre nulla di ciò che trova:
/// legge solo l'inizio dei file per riconoscerne il tipo.
pub fn cerca(percorso: &str) -> Result<Value, String> {
    const LIVELLI: usize = 4;
    const MASSIMO: usize = 100;
    let pulito = percorso.trim().trim_matches('"');
    let p = Path::new(pulito);
    if !p.is_absolute() {
        return Err("Serve il percorso completo del file o della cartella.".into());
    }
    let mut trovati = vec![];
    let voce = |f: &Path| indovina(f).map(|t| {
        let file = f.display().to_string();
        json!({"nome": nome_da_file(&file), "file": file, "tipo": t})
    });
    if p.is_file() {
        if !e_modello(p) {
            return Err("I modelli sono file .gguf o .safetensors. Se è diviso in parti, indica la prima.".into());
        }
        trovati.push(voce(p).unwrap_or_else(|| json!({"nome": nome_da_file(pulito), "file": pulito, "tipo": Tipo::Testo})));
    } else if p.is_dir() {
        let mut da_vedere = vec![(p.to_path_buf(), 0)];
        while let Some((d, livello)) = da_vedere.pop() {
            for e in fs::read_dir(&d).into_iter().flatten().flatten() {
                // Senza seguire i collegamenti, che potrebbero girare in tondo.
                let Ok(t) = e.file_type() else { continue };
                if t.is_dir() && livello < LIVELLI {
                    da_vedere.push((e.path(), livello + 1));
                } else if t.is_file() && e_modello(&e.path()) && trovati.len() < MASSIMO {
                    trovati.extend(voce(&e.path()));
                }
            }
        }
        trovati.sort_by_key(|v| v["file"].to_string());
    } else {
        return Err(format!("Non trovo {pulito}."));
    }
    Ok(json!({"trovati": trovati}))
}

#[cfg(test)]
mod prove {
    use super::*;

    #[test]
    fn nomi() {
        assert_eq!(nome_da_file(r"C:\AI\Qwen-IQ2-00001-of-00002.gguf"), "Qwen-IQ2");
        assert_eq!(nome_da_file("/m/flux.safetensors"), "flux");
        assert_eq!(nome_da_file("/m/è-perché-così-of-qui.gguf"), "è-perché-così-of-qui");
        assert_eq!(nome_da_file("/m/a.gguf"), "a");
    }

    #[test]
    fn converte_la_configurazione_precedente() {
        let mut v = json!({"modello_normale": "/m/a.gguf", "ram_normale_gb": 3.0, "modello_leggero": "/m/b.gguf", "ram_leggero_gb": 2.5,
            "modello_immagini": "/m/f.gguf", "encoder_immagini": "/m/e.gguf", "vae_immagini": "/m/v.safetensors", "passi_immagini": 20,
            "ram_immagini_gb": 5.0, "ruolo_locale": "leggero", "contesto": 4096});
        assert!(da_convertire(&v));
        converti(&mut v);
        assert!(!da_convertire(&v));
        let c: Config = serde_json::from_value(v).unwrap();
        c.verifica().unwrap();
        assert_eq!(c.contesto, 4096);
        assert_eq!(c.modelli.iter().map(|m| (m.nome.as_str(), m.ram_gb)).collect::<Vec<_>>(), [("a", 3.0), ("b", 2.5), ("f", 5.0)]);
        assert_eq!((c.modelli[2].encoder.as_str(), c.modelli[2].vae.as_str(), c.modelli[2].passi), ("/m/e.gguf", "/m/v.safetensors", 20));
        assert_eq!((c.per_livello(Livello::Normale), c.modello_normale.as_str()), ("/m/b.gguf", "/m/a.gguf"));
        // Un solo modello, o nessuno.
        for mut v in [json!({"modello_normale": "/m/a.gguf"}), json!({"ruolo_locale": "leggero"}), json!({"ram_normale_gb": 2.0})] {
            converti(&mut v);
            serde_json::from_value::<Config>(v).unwrap().verifica().unwrap();
        }
        assert!(!da_convertire(&json!({})) && !da_convertire(&json!({"contesto": 4096})));
    }

    #[test]
    fn ruoli_solo_dall_elenco() {
        let base = Config { modelli: vec![Modello::nuovo("/t.gguf", Tipo::Testo), Modello::nuovo("/i.gguf", Tipo::Immagini)], ..Config::default() };
        base.verifica().unwrap();
        assert!(Config { modello_normale: "/i.gguf".into(), ..base.clone() }.verifica().is_err());
        assert!(Config { modello_immagini: "/t.gguf".into(), ..base.clone() }.verifica().is_err());
        assert!(Config { ruolo_locale: "/x.gguf".into(), ..base.clone() }.verifica().is_err());
        Config { ruolo_locale: "/t.gguf".into(), modello_immagini: "/i.gguf".into(), ..base.clone() }.verifica().unwrap();
        let mut doppio = base;
        doppio.modelli[1].nome = "T".into();
        assert!(doppio.verifica().is_err());
    }

    #[test]
    fn riconosce_il_tipo_dal_file() {
        let d = std::env::temp_dir().join(format!("elenco-{}", std::process::id()));
        fs::create_dir_all(d.join("sotto")).unwrap();
        let scrivi = |n: &str, a: &str| {
            let mut b = b"GGUF".to_vec();
            b.extend([0; 20]);
            for (i, t) in ["general.architecture", a].iter().enumerate() {
                if i == 1 {
                    b.extend(8u32.to_le_bytes());
                }
                b.extend((t.len() as u64).to_le_bytes());
                b.extend(t.as_bytes());
            }
            fs::write(d.join(n), b).unwrap();
        };
        scrivi("a.gguf", "qwen3");
        scrivi("sotto/b.gguf", "flux");
        scrivi("mmproj.gguf", "clip");
        scrivi("c-00002-of-00002.gguf", "qwen3");
        fs::write(d.join("vuoto.gguf"), "").unwrap();
        fs::write(d.join("note.txt"), "").unwrap();
        let v = cerca(&format!("\"{}\"", d.display())).unwrap();
        let v: Vec<_> = v["trovati"].as_array().unwrap().iter().map(|x| format!("{} {}", x["nome"].as_str().unwrap(), x["tipo"].as_str().unwrap())).collect();
        assert_eq!(v, ["a testo", "b immagini", "vuoto testo"]);
        assert!(cerca("relativo").is_err() && cerca(&d.join("note.txt").display().to_string()).is_err());
        fs::remove_dir_all(d).unwrap();
    }
}
