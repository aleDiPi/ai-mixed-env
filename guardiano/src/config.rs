//! Parametri scelti dall'utente. Si cambiano dalla plancia o a mano nel file.
use crate::catalog::{self, Model};
use crate::usage_level::Usage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Preference {
    #[serde(rename = "automatico")]
    Automatic,
    #[serde(rename = "locale")]
    Local,
    Cloud,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IfBoth {
    Cloud,
    #[serde(rename = "aspetta")]
    Wait,
}

/// Che cosa usare mentre l'utente gioca o usa programmi grafici.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WhenGraphics {
    #[serde(rename = "leggero")]
    Light,
    Cloud,
}

/// Modello di Claude per un ruolo del team. Con Automatico sceglie il Regista.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClaudeModel {
    #[serde(rename = "automatico")]
    Automatic,
    Haiku,
    Sonnet,
    Opus,
    Fable,
}

/// Chi unisce a `main` le pull request pronte.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PrMerge {
    #[serde(rename = "automatica")]
    Automatically,
    #[serde(rename = "chiedi")]
    Ask,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    // Modello locale
    #[serde(rename = "indirizzo")]
    pub address: String,
    #[serde(rename = "modello")]
    pub model: String,
    #[serde(rename = "contesto")]
    pub context: u32,
    pub max_token: u32,
    #[serde(rename = "temperatura")]
    pub temperature: f64,
    #[serde(rename = "secondi_massimi")]
    pub max_seconds: u64,
    #[serde(rename = "secondi_senza_risposta")]
    pub seconds_without_reply: u64,
    // Avvio dei modelli: se i percorsi sono vuoti si usa il server già acceso
    pub llama_server: String,
    #[serde(rename = "programma_immagini")]
    pub image_program: String,
    #[serde(rename = "modelli")]
    pub models: Vec<Model>,
    /// I file dei modelli scelti dall'elenco. Vuoto: nessuno.
    #[serde(rename = "modello_normale")]
    pub normal_model: String,
    #[serde(rename = "modello_leggero")]
    pub light_model: String,
    #[serde(rename = "modello_immagini")]
    pub image_model: String,
    #[serde(rename = "spegni_dopo_min")]
    pub turn_off_after_min: u32,
    // Giochi e programmi grafici
    #[serde(rename = "quando_grafica")]
    pub when_graphics: WhenGraphics,
    #[serde(rename = "attesa_cambio_min")]
    pub switch_wait_min: u32,
    #[serde(rename = "schermo_intero")]
    pub fullscreen: bool,
    // Modello per ruolo
    #[serde(rename = "ruolo_regista")]
    pub director_role: ClaudeModel,
    #[serde(rename = "ruolo_sviluppatore")]
    pub developer_role: ClaudeModel,
    #[serde(rename = "ruolo_revisore")]
    pub reviewer_role: ClaudeModel,
    /// "automatico" o il file di un modello di testo.
    #[serde(rename = "ruolo_locale")]
    pub local_role: String,
    // Loop
    #[serde(rename = "loop_ripetizioni")]
    pub loop_repetitions: u32,
    #[serde(rename = "loop_novita_minima")]
    pub loop_min_novelty: u32,
    // Cartelle: se gli elenchi sono vuoti scrive nella sottocartella del progetto e legge tutto il progetto
    #[serde(rename = "sottocartella")]
    pub subfolder: String,
    #[serde(rename = "cartelle_scrittura")]
    pub write_folders: Vec<String>,
    #[serde(rename = "cartelle_lettura")]
    pub read_folders: Vec<String>,
    // Scelta tra cloud e locale
    #[serde(rename = "preferenza")]
    pub preference: Preference,
    #[serde(rename = "uso_pc")]
    pub pc_usage: Usage,
    #[serde(rename = "se_entrambi")]
    pub if_both: IfBoth,
    #[serde(rename = "unione_pr")]
    pub pr_merge: PrMerge,
    // Hardware: 0 disattiva il controllo
    pub gpu_temp_max: u32,
    pub gpu_hotspot_max: u32,
    #[serde(rename = "margine_ripresa")]
    pub resume_margin: u32,
    #[serde(rename = "gpu_carico_max")]
    pub gpu_load_max: u32,
    #[serde(rename = "vram_altri_max_mb")]
    pub others_vram_max_mb: u32,
    #[serde(rename = "cpu_carico_max")]
    pub cpu_load_max: u32,
    #[serde(rename = "ram_libera_min_gb")]
    pub min_free_ram_gb: f64,
    // Limiti del piano Claude, in percentuale: 0 disattiva il controllo
    #[serde(rename = "token_5_ore_max")]
    pub tokens_5_hours_max: u32,
    #[serde(rename = "token_settimana_max")]
    pub tokens_week_max: u32,
    #[serde(rename = "token_esauriti")]
    pub tokens_exhausted: u32,
    /// Ogni quanti minuti chiedere il consumo a Claude Code: 0 non lo chiede.
    #[serde(rename = "piano_ogni_min")]
    pub plan_every_min: u32,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            address: "http://127.0.0.1:8091".into(),
            model: String::new(),
            context: 8192,
            max_token: 2000,
            temperature: 0.2,
            max_seconds: 300,
            seconds_without_reply: 90,
            llama_server: String::new(),
            models: vec![],
            normal_model: String::new(),
            light_model: String::new(),
            turn_off_after_min: 10,
            image_program: String::new(),
            image_model: String::new(),
            when_graphics: WhenGraphics::Light,
            switch_wait_min: 3,
            fullscreen: true,
            director_role: ClaudeModel::Automatic,
            developer_role: ClaudeModel::Automatic,
            reviewer_role: ClaudeModel::Automatic,
            local_role: catalog::AUTOMATIC.into(),
            loop_repetitions: 6,
            loop_min_novelty: 30,
            subfolder: "bozze".into(),
            write_folders: vec![],
            read_folders: vec![],
            preference: Preference::Automatic,
            // Chi aggiorna conserva i valori che ha scelto.
            pc_usage: Usage::Custom,
            if_both: IfBoth::Wait,
            pr_merge: PrMerge::Automatically,
            gpu_temp_max: 85,
            gpu_hotspot_max: 100,
            resume_margin: 8,
            gpu_load_max: 60,
            others_vram_max_mb: 3000,
            cpu_load_max: 90,
            min_free_ram_gb: 3.0,
            tokens_5_hours_max: 80,
            tokens_week_max: 85,
            tokens_exhausted: 98,
            plan_every_min: 10,
        }
    }
}

impl Config {
    pub fn verify(&self) -> Result<(), String> {
        local_address(&self.address)?;
        let between = |name: &str, v: f64, min: f64, max: f64| {
            if v >= min && v <= max {
                Ok(())
            } else {
                Err(format!("{name} deve stare tra {min} e {max}."))
            }
        };
        between("contesto", self.context.into(), 512.0, 1_000_000.0)?;
        between("max_token", self.max_token.into(), 1.0, self.context.into())?;
        between("temperatura", self.temperature, 0.0, 1.5)?;
        between("secondi_massimi", self.max_seconds as f64, 5.0, 3600.0)?;
        between("secondi_senza_risposta", self.seconds_without_reply as f64, 1.0, 600.0)?;
        between("loop_ripetizioni", self.loop_repetitions.into(), 3.0, 50.0)?;
        between("loop_novita_minima", self.loop_min_novelty.into(), 0.0, 80.0)?;
        between("gpu_temp_max", self.gpu_temp_max.into(), 0.0, 100.0)?;
        between("gpu_hotspot_max", self.gpu_hotspot_max.into(), 0.0, 110.0)?;
        between("margine_ripresa", self.resume_margin.into(), 0.0, 40.0)?;
        self.verify_models()?;
        between("spegni_dopo_min", self.turn_off_after_min.into(), 0.0, 1440.0)?;
        between("attesa_cambio_min", self.switch_wait_min.into(), 0.0, 120.0)?;
        between("vram_altri_max_mb", self.others_vram_max_mb.into(), 0.0, 1_000_000.0)?;
        between("ram_libera_min_gb", self.min_free_ram_gb, 0.0, 4096.0)?;
        for (n, v) in [
            ("gpu_carico_max", self.gpu_load_max),
            ("cpu_carico_max", self.cpu_load_max),
            ("token_5_ore_max", self.tokens_5_hours_max),
            ("token_settimana_max", self.tokens_week_max),
            ("token_esauriti", self.tokens_exhausted),
        ] {
            between(n, v.into(), 0.0, 100.0)?;
        }
        if self.subfolder.trim().is_empty() || self.subfolder.contains(['/', '\\']) {
            return Err("La sottocartella è un solo nome, per esempio bozze.".into());
        }
        crate::paths::allowed_name(&self.subfolder)
    }

    pub fn for_writing(&self) -> Vec<String> {
        choices_or_drafts(&self.write_folders, &self.subfolder)
    }

    pub fn for_reading(&self) -> Vec<String> {
        let mut folders = choices_or_drafts(&self.read_folders, &self.subfolder);
        if self.read_folders.is_empty() {
            folders.extend(readable_project().map(|p| crate::paths::show(&p)));
        }
        folders
    }
}

/// Il progetto aperto, se è davvero un progetto: non la cartella del Guardiano
/// e non una cartella che contiene quella dell'utente.
fn readable_project() -> Option<PathBuf> {
    let p = project().canonicalize().ok()?;
    let user = env::home_dir().and_then(|u| u.canonicalize().ok());
    let of_guardiano = folder().canonicalize().is_ok_and(|g| p.starts_with(g));
    (!of_guardiano && !user.is_some_and(|u| u.starts_with(&p))).then_some(p)
}

fn choices_or_drafts(choices: &[String], subfolder: &str) -> Vec<String> {
    if choices.is_empty() {
        vec![crate::paths::show(&project().join(subfolder))]
    } else {
        choices.to_vec()
    }
}

/// Il progetto aperto in Claude Code. Se non c'è, o se è la cartella utente,
/// quella di Windows o un disco intero, si usa la cartella del Guardiano.
pub fn project() -> PathBuf {
    let real = |p: PathBuf| p.canonicalize().ok();
    let user = env::home_dir().and_then(real);
    let windows = env::var_os("SystemRoot").map(PathBuf::from).and_then(real);
    env::var_os("CLAUDE_PROJECT_DIR")
        .map(PathBuf::from)
        .or_else(|| env::current_dir().ok())
        .and_then(real)
        .filter(|p| p.parent().is_some() && Some(p) != user.as_ref())
        .filter(|p| !windows.is_some_and(|w| p.starts_with(w)))
        .unwrap_or_else(folder)
}

/// Crea la cartella delle bozze, esclusa da git. Rifiuta un collegamento:
/// un progetto scaricato potrebbe contenerne uno che porta altrove.
pub fn prepare_drafts(c: &Config) -> Result<(), String> {
    if !c.write_folders.is_empty() && !c.read_folders.is_empty() {
        return Ok(());
    }
    let d = project().join(&c.subfolder);
    if d.symlink_metadata().is_err() {
        fs::create_dir_all(&d).map_err(|e| format!("Non riesco a creare {}: {e}", d.display()))?;
        let _ = fs::write(d.join(".gitignore"), "*\n");
    }
    let real_path = d.canonicalize().map_err(|e| e.to_string())?;
    let parent_dir = project().canonicalize().map_err(|e| e.to_string())?;
    if real_path.parent() != Some(&parent_dir) {
        return Err(format!("{} è un collegamento a un'altra cartella: non la uso.", d.display()));
    }
    Ok(())
}

/// Accetta solo indirizzi di questo PC e restituisce host e porta.
pub fn local_address(url: &str) -> Result<(String, u16), String> {
    let error = || format!("L'indirizzo deve essere su questo PC, per esempio http://127.0.0.1:8091, non {url}");
    let rest = url.strip_prefix("http://").ok_or_else(error)?;
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let (host, port_number) = rest.rsplit_once(':').ok_or_else(error)?;
    let port_number = port_number.parse().map_err(|_| error())?;
    match host {
        "127.0.0.1" | "localhost" => Ok(("127.0.0.1".into(), port_number)),
        "[::1]" => Ok(("::1".into(), port_number)),
        _ => Err(error()),
    }
}

/// Cartella con configurazione, limiti e registro.
pub fn folder() -> PathBuf {
    if let Some(d) = env::var_os("GUARDIANO_CARTELLA") {
        return d.into();
    }
    env::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".guardiano")
}

pub fn config_file() -> PathBuf {
    folder().join("config.json")
}

/// Senza file valgono i valori predefiniti.
/// Quando è cambiata la configurazione, in millisecondi: così ogni pagina aperta la rilegge.
pub fn changed_at() -> u64 {
    let t = fs::metadata(config_file()).and_then(|m| m.modified()).ok();
    t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64)
}

pub fn read_current() -> Result<Config, String> {
    let text = match fs::read_to_string(config_file()) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => return Err(format!("Non riesco a leggere la configurazione: {e}")),
    };
    let error = |e| format!("Configurazione non valida: {e}");
    let mut v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(error)?;
    // Il file cambia solo alla prima modifica dalla plancia: fino ad allora lo leggono anche
    // le sessioni di Claude ancora aperte con la versione precedente.
    if catalog::needs_conversion(&v) {
        catalog::convert(&mut v);
    }
    let c: Config = serde_json::from_value(v).map_err(error)?;
    c.verify()?;
    Ok(c)
}

pub fn write_current(c: &Config) -> Result<(), String> {
    c.verify()?;
    for d in c.write_folders.iter().chain(&c.read_folders) {
        crate::paths::valid_root(d)?;
    }
    crate::engine::verify_paths(c, &read_current().unwrap_or_default())?;
    let old_text = fs::read_to_string(config_file()).unwrap_or_default();
    if serde_json::from_str(old_text.trim_start_matches('\u{feff}')).is_ok_and(|v| catalog::needs_conversion(&v)) {
        let backup = folder().join("config-prima-dell-elenco.json");
        write_whole(&backup, &old_text).map_err(|e| format!("Non riesco a conservare la configurazione precedente: {e}"))?;
    }
    let text = serde_json::to_string_pretty(c).map_err(|e| e.to_string())?;
    write_whole(&config_file(), &text).map_err(|e| format!("Non riesco a salvare la configurazione: {e}"))
}

/// Scrive in un file provvisorio e poi lo rinomina, così nessuno legge un file a metà.
pub fn write_whole(file: &Path, text: &str) -> io::Result<()> {
    if let Some(d) = file.parent() {
        fs::create_dir_all(d)?;
    }
    let temp_file = file.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temp_file, text)?;
    fs::rename(&temp_file, file).inspect_err(|_| {
        let _ = fs::remove_file(&temp_file);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_of_this_pc() {
        assert!(local_address("http://127.0.0.1:8080").is_ok());
        assert!(local_address("http://localhost:1/").is_ok());
        for u in [
            "http://example.com:80",
            "http://0.0.0.0:80",
            "http://127.0.0.1.evil.com:80",
            "http://127.0.0.1@evil.com:80",
            "https://127.0.0.1:80",
            "http://192.168.1.2:80",
        ] {
            assert!(local_address(u).is_err(), "{u}");
        }
    }

    #[test]
    fn absurd_values_rejected() {
        assert!(Config::default().verify().is_ok());
        assert!(Config { max_token: 9000, ..Config::default() }.verify().is_err());
        assert!(Config { gpu_hotspot_max: 200, ..Config::default() }.verify().is_err());
        assert!(Config { temperature: f64::NAN, ..Config::default() }.verify().is_err());
    }
}
