//! L'elenco dei modelli disponibili: che cosa sa fare ognuno, i suoi file e i suoi limiti.
//! Il resto del programma chiede qui, senza conoscere nessun modello per nome.
use crate::config::Config;
use crate::decision::Level;
use crate::model_files::{self, Contents, Kind};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    /// Con llama-server.
    #[serde(rename = "testo")]
    Text,
    /// Con sd-cli di stable-diffusion.cpp.
    #[serde(rename = "immagini")]
    Images,
}

/// Un'aggiunta al modello di immagini. sd-cli la cerca per nome nella cartella indicata.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lora {
    pub file: String,
    #[serde(rename = "forza")]
    #[serde(default = "strength")]
    pub strength: f64,
    #[serde(rename = "quando")]
    #[serde(default)]
    pub when: LoraUse,
    /// La parola che la attiva, se chi la pubblica ne indica una: va in testa alla richiesta.
    #[serde(rename = "parola")]
    #[serde(default)]
    pub trigger: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum LoraUse {
    #[default]
    #[serde(rename = "sempre")]
    Always,
    #[serde(rename = "creazione")]
    Creation,
    #[serde(rename = "modifica")]
    Editing,
}

fn strength() -> f64 {
    1.0
}

impl Lora {
    /// Il nome con cui la richiesta la chiama: quello del file, senza estensione.
    pub fn name(&self) -> String {
        Path::new(&self.file).file_stem().unwrap_or_default().to_string_lossy().into_owned()
    }
}

/// Il percorso del file identifica il modello.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub file: String,
    #[serde(rename = "nome")]
    pub name: String,
    #[serde(rename = "tipo")]
    pub category: Category,
    #[serde(default = "ram")]
    pub ram_gb: f64,
    // Solo immagini
    #[serde(default)]
    pub encoder: String,
    #[serde(default)]
    pub vae: String,
    #[serde(rename = "passi")]
    #[serde(default = "steps")]
    pub steps: u32,
    #[serde(rename = "guida")]
    #[serde(default = "guidance")]
    pub guidance: f64,
    /// La sequenza dei passi (sigmas) che certi modelli rapidi richiedono: numeri separati
    /// da virgole o un nome noto a sd-cli. Vuota: quella predefinita.
    #[serde(rename = "sequenza")]
    #[serde(default)]
    pub sequence: String,
    /// Il file con cui certi modelli guardano l'immagine da modificare. Vuoto non si scrive:
    /// le versioni che non lo conoscono leggono ancora la configurazione.
    #[serde(rename = "visione")]
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub vision: String,
    /// Il file tokenizer.json che certi modelli vogliono a parte. Vuoto non si scrive, come la visione.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tokenizer: String,
    #[serde(rename = "lora")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loras: Vec<Lora>,
}

fn ram() -> f64 {
    4.0
}

fn steps() -> u32 {
    16
}

fn guidance() -> f64 {
    1.0
}

impl Model {
    pub fn new_one(file: &str, category: Category) -> Self {
        Model { file: file.into(), name: name_from_file(file), category, ram_gb: ram(), encoder: String::new(), vae: String::new(), steps: steps(), guidance: guidance(), sequence: String::new(), vision: String::new(), tokenizer: String::new(), loras: vec![] }
    }

    /// Il testo esatto che riceve il modello: la richiesta, più ciò che accende le LoRA.
    pub fn prompt(&self, task: &str, editing: bool) -> String {
        let active: Vec<&Lora> = self.loras.iter().filter(|l| l.when == LoraUse::Always || (l.when == LoraUse::Editing) == editing).collect();
        let mut t: String = active.iter().filter(|l| !l.trigger.is_empty()).map(|l| format!("{}, ", l.trigger)).collect();
        t += task;
        for l in active {
            t += &format!("<lora:{}:{}>", l.name(), l.strength);
        }
        t
    }

    /// Lo dichiara il nome del file: è solo un'etichetta.
    pub fn uncensored(&self) -> bool {
        let f = self.file.to_lowercase();
        ["abliterat", "uncensored", "heretic"].iter().any(|x| f.contains(x))
    }
}

/// Il nome del file senza cartella, estensione e numero della parte.
pub fn name_from_file(file: &str) -> String {
    let f = file.rsplit(['/', '\\']).next().unwrap_or("");
    let f = f.strip_suffix(".gguf").or_else(|| f.strip_suffix(".safetensors")).unwrap_or(f);
    let start_from = f.len().checked_sub(15).and_then(|n| f.split_at_checked(n)).filter(|(_, p)| p.starts_with('-') && p[6..].starts_with("-of-"));
    start_from.map_or(f, |(name, _)| name).chars().take(80).collect()
}

impl Config {
    pub fn find_model(&self, file: &str) -> Option<&Model> {
        self.models.iter().find(|m| m.file == file)
    }

    /// Per nome o per file, come lo scrive Claude o la plancia.
    pub fn choose(&self, which: &str, category: Category) -> Result<&Model, String> {
        self.models.iter().find(|m| m.category == category && (m.file == which || m.name.eq_ignore_ascii_case(which))).ok_or_else(|| {
            let names: Vec<&str> = self.of_category(category).map(|m| m.name.as_str()).collect();
            let which_ones = if names.is_empty() { "nessuno".to_string() } else { names.join(", ") };
            format!("Modello sconosciuto: {which}. Disponibili: {which_ones}.")
        })
    }

    pub fn of_category(&self, category: Category) -> impl Iterator<Item = &Model> {
        self.models.iter().filter(move |m| m.category == category)
    }

    /// Il file da usare per i compiti di Claude: quello del ruolo, se l'utente ne ha fissato uno.
    pub fn for_level(&self, l: Level) -> &str {
        match l {
            Level::Light => &self.light_model,
            Level::Standard if self.local_role == AUTOMATIC => &self.normal_model,
            Level::Standard => &self.local_role,
        }
    }

    pub fn for_images(&self) -> Option<&Model> {
        self.find_model(&self.image_model).filter(|_| !self.image_program.is_empty())
    }

    pub fn verify_models(&self) -> Result<(), String> {
        for (i, m) in self.models.iter().enumerate() {
            if m.name.trim().is_empty() || m.name.chars().count() > 80 || m.name.chars().any(char::is_control) {
                return Err("Ogni modello ha un nome, al massimo di 80 caratteri.".into());
            }
            if m.file.is_empty() {
                return Err(format!("{}: manca il file.", m.name));
            }
            if self.models[..i].iter().any(|x| x.file == m.file) {
                return Err(format!("{} è già nell'elenco.", m.file));
            }
            if self.models[..i].iter().any(|x| x.name.eq_ignore_ascii_case(&m.name)) {
                return Err(format!("Due modelli si chiamano {}: cambia un nome.", m.name));
            }
            if !(1.0..=1024.0).contains(&m.ram_gb) || !(1..=50).contains(&m.steps) || !(0.0..=30.0).contains(&m.guidance) {
                return Err(format!("{}: il tetto di RAM parte da 1 GB, i passi vanno da 1 a 50, la guida da 0 a 30.", m.name));
            }
        }
        // Finisce tra gli argomenti di sd-cli: niente spazi e niente che sembri un'opzione.
        if let Some(m) = self.models.iter().find(|m| {
            let s = &m.sequence;
            s.len() > 400 || s.starts_with('-') || !s.chars().all(|c| c.is_ascii_alphanumeric() || ".,-".contains(c))
        }) {
            return Err(format!("{}: la sequenza dei passi è fatta di numeri separati da virgole, senza spazi, o di un nome noto a sd-cli.", m.name));
        }
        for m in &self.models {
            verify_loras(m).map_err(|e| format!("{}: {e}", m.name))?;
        }
        for (role, file, category) in [
            ("Modello principale", &self.normal_model, Category::Text),
            ("Modello leggero", &self.light_model, Category::Text),
            ("Modello locale", &self.local_role, Category::Text),
            ("Immagini", &self.image_model, Category::Images),
        ] {
            let is_free = file.is_empty() || (role == "Modello locale" && file == AUTOMATIC);
            if !is_free && self.find_model(file).is_none_or(|m| m.category != category) {
                return Err(format!("{role}: il modello scelto non è nell'elenco."));
            }
        }
        if self.local_role.is_empty() { Err("Modello locale: scegli Automatico o un modello.".into()) } else { Ok(()) }
    }
}

/// Nome e forza finiscono dentro la richiesta, tra segni che sd-cli interpreta.
fn verify_loras(m: &Model) -> Result<(), String> {
    for (i, l) in m.loras.iter().enumerate() {
        let name = l.name();
        if l.file.is_empty() || name.is_empty() || name.contains([':', '<', '>']) {
            return Err("il nome del file di una LoRA non può contenere i segni : < >.".into());
        }
        if !(0.0..=2.0).contains(&l.strength) {
            return Err(format!("LoRA {name}: la forza va da 0 a 2."));
        }
        if l.trigger.chars().count() > 100 || l.trigger.chars().any(|c| c.is_control() || "<>".contains(c)) {
            return Err(format!("LoRA {name}: la parola che la attiva è al massimo di 100 caratteri, senza < e >."));
        }
        if m.loras[..i].iter().any(|x| x.name() == name) {
            return Err(format!("la LoRA {name} c'è già."));
        }
        // sd-cli accetta una cartella sola.
        if Path::new(&l.file).parent() != Path::new(&m.loras[0].file).parent() {
            return Err("le LoRA di un modello devono stare tutte nella stessa cartella.".into());
        }
    }
    Ok(())
}

pub const AUTOMATIC: &str = "automatico";

const OLD_FILES: [&str; 7] =
    ["modello_normale", "modello_leggero", "ram_normale_gb", "ram_leggero_gb", "modello_immagini", "encoder_immagini", "ruolo_locale"];

/// La configurazione della versione 0.2.0 teneva un percorso per ogni ruolo.
pub fn needs_conversion(v: &Value) -> bool {
    v.as_object().is_some_and(|o| !o.contains_key("modelli") && OLD_FILES.iter().any(|k| o.contains_key(*k)))
}

pub fn convert(v: &mut Value) {
    let Some(o) = v.as_object_mut() else { return };
    let text = |o: &Map<String, Value>, k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let mut catalog: Vec<Model> = vec![];
    for (role, cap, category) in [
        ("modello_normale", "ram_normale_gb", Category::Text),
        ("modello_leggero", "ram_leggero_gb", Category::Text),
        ("modello_immagini", "ram_immagini_gb", Category::Images),
    ] {
        let cap = o.remove(cap);
        let file = text(o, role);
        if file.is_empty() || catalog.iter().any(|m| m.file == file) {
            continue;
        }
        let mut m = Model::new_one(&file, category);
        m.ram_gb = cap.and_then(|t| t.as_f64()).unwrap_or(m.ram_gb);
        if catalog.iter().any(|x| x.name.eq_ignore_ascii_case(&m.name)) {
            m.name += " (2)";
        }
        if category == Category::Images {
            m.encoder = text(o, "encoder_immagini");
            m.vae = text(o, "vae_immagini");
            m.steps = o.get("passi_immagini").and_then(Value::as_u64).map_or(m.steps, |n| n as u32);
        }
        catalog.push(m);
    }
    for k in ["encoder_immagini", "vae_immagini", "passi_immagini"] {
        o.remove(k);
    }
    // "Sempre il leggero" diventa la scelta di quel modello.
    if text(o, "ruolo_locale") == "leggero" {
        let light = text(o, "modello_leggero");
        o.insert("ruolo_locale".into(), json!(if light.is_empty() { AUTOMATIC } else { &light }));
    }
    o.insert("modelli".into(), json!(catalog));
}

// --- Ricerca dei file da aggiungere ---

/// Una proposta: l'utente può cambiarla. Nessun tipo per i file che da soli non servono.
fn guess(f: &Path, contents: Option<&Contents>) -> Option<Category> {
    let name = f.file_name()?.to_string_lossy().to_lowercase();
    match contents.map(|c| c.kind) {
        Some(Kind::Image) => return Some(Category::Images),
        Some(Kind::Text) => return Some(Category::Text),
        Some(Kind::Vision | Kind::Vae | Kind::Encoder | Kind::T5 | Kind::Lora) => return None,
        _ => {}
    }
    // Il contenuto non lo dice: resta il nome.
    if name.starts_with("ae.") || ["vae", "text_encoder", "clip_", "t5xxl", "mmproj"].iter().any(|x| name.contains(x)) {
        return None;
    }
    Some(if name.ends_with(".safetensors") || name.starts_with("flux") { Category::Images } else { Category::Text })
}

fn is_model(f: &Path) -> bool {
    let n = f.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    // Di un modello diviso in parti conta solo la prima.
    let other_side = n.contains("-of-") && !n.contains("-00001-of-");
    (n.ends_with(".gguf") || n.ends_with(".safetensors")) && !other_side
}

/// Percorso di un file, o di una cartella in cui cercare. Non apre nulla di ciò che trova:
/// legge solo l'inizio dei file per riconoscerne il tipo.
pub fn search(path: &str) -> Result<Value, String> {
    const LEVELS: usize = 4;
    const MAX_LENGTH: usize = 100;
    let clean = path.trim().trim_matches('"');
    let p = Path::new(clean);
    if !p.is_absolute() {
        return Err("Serve il percorso completo del file o della cartella.".into());
    }
    let mut files: Vec<PathBuf> = vec![];
    if p.is_file() {
        if !is_model(p) {
            return Err("I modelli sono file .gguf o .safetensors. Se è diviso in parti, indica la prima.".into());
        }
        files.push(p.to_path_buf());
    } else if p.is_dir() {
        let mut to_view = vec![(p.to_path_buf(), 0)];
        while let Some((d, level)) = to_view.pop() {
            for e in fs::read_dir(&d).into_iter().flatten().flatten() {
                // Senza seguire i collegamenti, che potrebbero girare in tondo.
                let Ok(t) = e.file_type() else { continue };
                if t.is_dir() && level < LEVELS {
                    to_view.push((e.path(), level + 1));
                } else if t.is_file() && is_model(&e.path()) && files.len() < MAX_LENGTH {
                    files.push(e.path());
                }
            }
        }
        files.sort();
    } else {
        return Err(format!("Non trovo {clean}."));
    }
    let read_ones: Vec<_> = files.into_iter().map(|f| (model_files::inspect(&f), f)).collect();
    // Un file che completa un modello di immagini non si propone anche da solo.
    let mut used: Vec<String> = vec![];
    let mut found_items = vec![];
    for (contents, f) in &read_ones {
        let category = guess(f, contents.as_ref()).or(p.is_file().then_some(Category::Text));
        let Some(category) = category else { continue };
        let file = f.display().to_string();
        let mut v = json!({"nome": name_from_file(&file), "file": file, "tipo": category});
        if let Some(c) = contents.as_ref().filter(|c| c.kind == Kind::Image) {
            let r = model_files::companions(f, c, &model_files::around(f));
            // Accanto al modello può esserci anche un modello di testo da usare per conto suo.
            if Path::new(&r.encoder).parent() != f.parent() {
                used.push(r.encoder.clone());
            }
            v["encoder"] = json!(r.encoder);
            v["vae"] = json!(r.vae);
            v["visione"] = json!(r.vision);
            v["tokenizer"] = json!(r.tokenizer);
            v["note"] = json!(r.notes);
        }
        found_items.push(v);
    }
    found_items.retain(|v| !used.iter().any(|u| v["file"] == **u));
    Ok(json!({"trovati": found_items}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model_files::tests::{gguf, safetensors};

    #[test]
    fn names() {
        assert_eq!(name_from_file(r"C:\AI\Qwen-IQ2-00001-of-00002.gguf"), "Qwen-IQ2");
        assert_eq!(name_from_file("/m/flux.safetensors"), "flux");
        assert_eq!(name_from_file("/m/è-perché-così-of-qui.gguf"), "è-perché-così-of-qui");
        assert_eq!(name_from_file("/m/a.gguf"), "a");
    }

    #[test]
    fn converts_the_previous_configuration() {
        let mut v = json!({"modello_normale": "/m/a.gguf", "ram_normale_gb": 3.0, "modello_leggero": "/m/b.gguf", "ram_leggero_gb": 2.5,
            "modello_immagini": "/m/f.gguf", "encoder_immagini": "/m/e.gguf", "vae_immagini": "/m/v.safetensors", "passi_immagini": 20,
            "ram_immagini_gb": 5.0, "ruolo_locale": "leggero", "contesto": 4096});
        assert!(needs_conversion(&v));
        convert(&mut v);
        assert!(!needs_conversion(&v));
        let c: Config = serde_json::from_value(v).unwrap();
        c.verify().unwrap();
        assert_eq!(c.context, 4096);
        assert_eq!(c.models.iter().map(|m| (m.name.as_str(), m.ram_gb)).collect::<Vec<_>>(), [("a", 3.0), ("b", 2.5), ("f", 5.0)]);
        assert_eq!((c.models[2].encoder.as_str(), c.models[2].vae.as_str(), c.models[2].steps), ("/m/e.gguf", "/m/v.safetensors", 20));
        assert_eq!((c.for_level(Level::Standard), c.normal_model.as_str()), ("/m/b.gguf", "/m/a.gguf"));
        // Un solo modello, o nessuno.
        for mut v in [json!({"modello_normale": "/m/a.gguf"}), json!({"ruolo_locale": "leggero"}), json!({"ram_normale_gb": 2.0})] {
            convert(&mut v);
            serde_json::from_value::<Config>(v).unwrap().verify().unwrap();
        }
        assert!(!needs_conversion(&json!({})) && !needs_conversion(&json!({"contesto": 4096})));
    }

    #[test]
    fn the_prompt_turns_on_the_right_loras() {
        let lora = |file: &str, strength, when, trigger: &str| Lora { file: file.into(), strength, when, trigger: trigger.into() };
        let mut m = Model::new_one("/i.gguf", Category::Images);
        assert_eq!(m.prompt("a fox", true), "a fox");
        m.loras = vec![lora("/l/stile.gguf", 0.8, LoraUse::Always, "my_style"), lora("/l/cambia.v2.safetensors", 1.0, LoraUse::Editing, ""), lora("/l/crea.gguf", 0.5, LoraUse::Creation, "")];
        assert_eq!(m.prompt("a fox", false), "my_style, a fox<lora:stile:0.8><lora:crea:0.5>");
        assert_eq!(m.prompt("a fox", true), "my_style, a fox<lora:stile:0.8><lora:cambia.v2:1>");
        let verify = |loras: Vec<Lora>| Config { models: vec![Model { loras, ..m.clone() }], ..Config::default() }.verify();
        verify(m.loras.clone()).unwrap();
        for bad in [lora("/l/a<b.gguf", 1.0, LoraUse::Always, ""), lora("/l/a.gguf", 3.0, LoraUse::Always, ""), lora("/l/a.gguf", 1.0, LoraUse::Always, "<x"), lora("/altra/a.gguf", 1.0, LoraUse::Always, ""), lora("/l/stile.gguf", 1.0, LoraUse::Always, "")] {
            assert!(verify(vec![m.loras[0].clone(), bad]).is_err());
        }
        // Senza i campi nuovi la configurazione resta leggibile dalle versioni precedenti.
        let t = json!(Model::new_one("/i.gguf", Category::Images)).to_string();
        assert!(!t.contains("lora") && !t.contains("tokenizer"));
    }

    #[test]
    fn roles_only_from_the_catalog() {
        let base = Config { models: vec![Model::new_one("/t.gguf", Category::Text), Model::new_one("/i.gguf", Category::Images)], ..Config::default() };
        base.verify().unwrap();
        assert!(Config { normal_model: "/i.gguf".into(), ..base.clone() }.verify().is_err());
        assert!(Config { image_model: "/t.gguf".into(), ..base.clone() }.verify().is_err());
        assert!(Config { local_role: "/x.gguf".into(), ..base.clone() }.verify().is_err());
        Config { local_role: "/t.gguf".into(), image_model: "/i.gguf".into(), ..base.clone() }.verify().unwrap();
        let mut double = base;
        double.models[1].name = "T".into();
        assert!(double.verify().is_err());
    }

    #[test]
    fn recognizes_the_category_from_the_file() {
        let d = std::env::temp_dir().join(format!("elenco-{}", std::process::id()));
        fs::create_dir_all(d.join("sotto")).unwrap();
        let write_current = |n: &str, a: &str| fs::write(d.join(n), gguf(a, 64, &[])).unwrap();
        write_current("a.gguf", "qwen3");
        write_current("sotto/b.gguf", "flux");
        write_current("mmproj.gguf", "clip");
        write_current("c-00002-of-00002.gguf", "qwen3");
        fs::write(d.join("vuoto.gguf"), "").unwrap();
        fs::write(d.join("note.txt"), "").unwrap();
        let v = search(&format!("\"{}\"", d.display())).unwrap();
        let v: Vec<_> = v["trovati"].as_array().unwrap().iter().map(|x| format!("{} {}", x["nome"].as_str().unwrap(), x["tipo"].as_str().unwrap())).collect();
        assert_eq!(v, ["a testo", "b immagini", "vuoto testo"]);
        // Un modello di immagini con i suoi file: una voce sola, già completa.
        let set = d.join("set");
        fs::create_dir_all(set.join("extra")).unwrap();
        fs::write(set.join("disegna.gguf"), gguf("", 0, &[("model.diffusion_model.txt_in.weight", 4096)])).unwrap();
        fs::write(set.join("extra/legge.gguf"), gguf("qwen3vl", 4096, &[("token_embd.weight", 4096)])).unwrap();
        fs::write(set.join("extra/apre.safetensors"), safetensors(&[("decoder.conv_in.weight", 3)])).unwrap();
        let v = search(&set.display().to_string()).unwrap();
        let v = v["trovati"].as_array().unwrap();
        assert_eq!((v.len(), v[0]["nome"].as_str(), v[0]["tipo"].as_str()), (1, Some("disegna"), Some("immagini")));
        assert!(v[0]["encoder"].as_str().unwrap().ends_with("legge.gguf") && v[0]["vae"].as_str().unwrap().ends_with("apre.safetensors"));
        assert!(search("relativo").is_err() && search(&d.join("note.txt").display().to_string()).is_err());
        fs::remove_dir_all(d).unwrap();
    }
}
