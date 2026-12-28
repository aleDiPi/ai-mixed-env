//! Parametri scelti dall'utente. Si cambiano dalla plancia o a mano nel file.
use crate::elenco::{self, Modello};
use crate::uso::Uso;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Preferenza {
    Automatico,
    Locale,
    Cloud,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SeEntrambi {
    Cloud,
    Aspetta,
}

/// Che cosa usare mentre l'utente gioca o usa programmi grafici.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QuandoGrafica {
    Leggero,
    Cloud,
}

/// Modello di Claude per un ruolo del team. Con Automatico sceglie il Regista.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelloClaude {
    Automatico,
    Haiku,
    Sonnet,
    Opus,
    Fable,
}

/// Chi unisce a `main` le pull request pronte.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UnionePr {
    Automatica,
    Chiedi,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    // Modello locale
    pub indirizzo: String,
    pub modello: String,
    pub contesto: u32,
    pub max_token: u32,
    pub temperatura: f64,
    pub secondi_massimi: u64,
    pub secondi_senza_risposta: u64,
    // Avvio dei modelli: se i percorsi sono vuoti si usa il server già acceso
    pub llama_server: String,
    pub programma_immagini: String,
    pub modelli: Vec<Modello>,
    /// I file dei modelli scelti dall'elenco. Vuoto: nessuno.
    pub modello_normale: String,
    pub modello_leggero: String,
    pub modello_immagini: String,
    pub spegni_dopo_min: u32,
    // Giochi e programmi grafici
    pub quando_grafica: QuandoGrafica,
    pub attesa_cambio_min: u32,
    pub schermo_intero: bool,
    // Modello per ruolo
    pub ruolo_regista: ModelloClaude,
    pub ruolo_sviluppatore: ModelloClaude,
    pub ruolo_revisore: ModelloClaude,
    /// "automatico" o il file di un modello di testo.
    pub ruolo_locale: String,
    // Loop
    pub loop_ripetizioni: u32,
    pub loop_novita_minima: u32,
    // Cartelle: se gli elenchi sono vuoti scrive nella sottocartella del progetto e legge tutto il progetto
    pub sottocartella: String,
    pub cartelle_scrittura: Vec<String>,
    pub cartelle_lettura: Vec<String>,
    // Scelta tra cloud e locale
    pub preferenza: Preferenza,
    pub uso_pc: Uso,
    pub se_entrambi: SeEntrambi,
    pub unione_pr: UnionePr,
    // Hardware: 0 disattiva il controllo
    pub gpu_temp_max: u32,
    pub gpu_hotspot_max: u32,
    pub margine_ripresa: u32,
    pub gpu_carico_max: u32,
    pub vram_altri_max_mb: u32,
    pub cpu_carico_max: u32,
    pub ram_libera_min_gb: f64,
    // Limiti del piano Claude, in percentuale: 0 disattiva il controllo
    pub token_5_ore_max: u32,
    pub token_settimana_max: u32,
    pub token_esauriti: u32,
    /// Ogni quanti minuti chiedere il consumo a Claude Code: 0 non lo chiede.
    pub piano_ogni_min: u32,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            indirizzo: "http://127.0.0.1:8091".into(),
            modello: String::new(),
            contesto: 8192,
            max_token: 2000,
            temperatura: 0.2,
            secondi_massimi: 300,
            secondi_senza_risposta: 90,
            llama_server: String::new(),
            modelli: vec![],
            modello_normale: String::new(),
            modello_leggero: String::new(),
            spegni_dopo_min: 10,
            programma_immagini: String::new(),
            modello_immagini: String::new(),
            quando_grafica: QuandoGrafica::Leggero,
            attesa_cambio_min: 3,
            schermo_intero: true,
            ruolo_regista: ModelloClaude::Automatico,
            ruolo_sviluppatore: ModelloClaude::Automatico,
            ruolo_revisore: ModelloClaude::Automatico,
            ruolo_locale: elenco::AUTOMATICO.into(),
            loop_ripetizioni: 6,
            loop_novita_minima: 30,
            sottocartella: "bozze".into(),
            cartelle_scrittura: vec![],
            cartelle_lettura: vec![],
            preferenza: Preferenza::Automatico,
            // Chi aggiorna conserva i valori che ha scelto.
            uso_pc: Uso::Personalizzato,
            se_entrambi: SeEntrambi::Aspetta,
            unione_pr: UnionePr::Automatica,
            gpu_temp_max: 85,
            gpu_hotspot_max: 100,
            margine_ripresa: 8,
            gpu_carico_max: 60,
            vram_altri_max_mb: 3000,
            cpu_carico_max: 90,
            ram_libera_min_gb: 3.0,
            token_5_ore_max: 80,
            token_settimana_max: 85,
            token_esauriti: 98,
            piano_ogni_min: 10,
        }
    }
}

impl Config {
    pub fn verifica(&self) -> Result<(), String> {
        indirizzo_locale(&self.indirizzo)?;
        let tra = |nome: &str, v: f64, min: f64, max: f64| {
            if v >= min && v <= max {
                Ok(())
            } else {
                Err(format!("{nome} deve stare tra {min} e {max}."))
            }
        };
        tra("contesto", self.contesto.into(), 512.0, 1_000_000.0)?;
        tra("max_token", self.max_token.into(), 1.0, self.contesto.into())?;
        tra("temperatura", self.temperatura, 0.0, 1.5)?;
        tra("secondi_massimi", self.secondi_massimi as f64, 5.0, 3600.0)?;
        tra("secondi_senza_risposta", self.secondi_senza_risposta as f64, 1.0, 600.0)?;
        tra("loop_ripetizioni", self.loop_ripetizioni.into(), 3.0, 50.0)?;
        tra("loop_novita_minima", self.loop_novita_minima.into(), 0.0, 80.0)?;
        tra("gpu_temp_max", self.gpu_temp_max.into(), 0.0, 100.0)?;
        tra("gpu_hotspot_max", self.gpu_hotspot_max.into(), 0.0, 110.0)?;
        tra("margine_ripresa", self.margine_ripresa.into(), 0.0, 40.0)?;
        self.verifica_modelli()?;
        tra("spegni_dopo_min", self.spegni_dopo_min.into(), 0.0, 1440.0)?;
        tra("attesa_cambio_min", self.attesa_cambio_min.into(), 0.0, 120.0)?;
        tra("vram_altri_max_mb", self.vram_altri_max_mb.into(), 0.0, 1_000_000.0)?;
        tra("ram_libera_min_gb", self.ram_libera_min_gb, 0.0, 4096.0)?;
        for (n, v) in [
            ("gpu_carico_max", self.gpu_carico_max),
            ("cpu_carico_max", self.cpu_carico_max),
            ("token_5_ore_max", self.token_5_ore_max),
            ("token_settimana_max", self.token_settimana_max),
            ("token_esauriti", self.token_esauriti),
        ] {
            tra(n, v.into(), 0.0, 100.0)?;
        }
        if self.sottocartella.trim().is_empty() || self.sottocartella.contains(['/', '\\']) {
            return Err("La sottocartella è un solo nome, per esempio bozze.".into());
        }
        crate::percorsi::nome_consentito(&self.sottocartella)
    }

    pub fn per_scrivere(&self) -> Vec<String> {
        scelte_o_bozze(&self.cartelle_scrittura, &self.sottocartella)
    }

    pub fn per_leggere(&self) -> Vec<String> {
        let mut cartelle = scelte_o_bozze(&self.cartelle_lettura, &self.sottocartella);
        if self.cartelle_lettura.is_empty() {
            cartelle.extend(progetto_leggibile().map(|p| crate::percorsi::mostra(&p)));
        }
        cartelle
    }
}

/// Il progetto aperto, se è davvero un progetto: non la cartella del Guardiano
/// e non una cartella che contiene quella dell'utente.
fn progetto_leggibile() -> Option<PathBuf> {
    let p = progetto().canonicalize().ok()?;
    let utente = env::home_dir().and_then(|u| u.canonicalize().ok());
    let del_guardiano = cartella().canonicalize().is_ok_and(|g| p.starts_with(g));
    (!del_guardiano && !utente.is_some_and(|u| u.starts_with(&p))).then_some(p)
}

fn scelte_o_bozze(scelte: &[String], sottocartella: &str) -> Vec<String> {
    if scelte.is_empty() {
        vec![crate::percorsi::mostra(&progetto().join(sottocartella))]
    } else {
        scelte.to_vec()
    }
}

/// Il progetto aperto in Claude Code. Se non c'è, o se è la cartella utente,
/// quella di Windows o un disco intero, si usa la cartella del Guardiano.
pub fn progetto() -> PathBuf {
    let reale = |p: PathBuf| p.canonicalize().ok();
    let utente = env::home_dir().and_then(reale);
    let windows = env::var_os("SystemRoot").map(PathBuf::from).and_then(reale);
    env::var_os("CLAUDE_PROJECT_DIR")
        .map(PathBuf::from)
        .or_else(|| env::current_dir().ok())
        .and_then(reale)
        .filter(|p| p.parent().is_some() && Some(p) != utente.as_ref())
        .filter(|p| !windows.is_some_and(|w| p.starts_with(w)))
        .unwrap_or_else(cartella)
}

/// Crea la cartella delle bozze, esclusa da git. Rifiuta un collegamento:
/// un progetto scaricato potrebbe contenerne uno che porta altrove.
pub fn prepara_bozze(c: &Config) -> Result<(), String> {
    if !c.cartelle_scrittura.is_empty() && !c.cartelle_lettura.is_empty() {
        return Ok(());
    }
    let d = progetto().join(&c.sottocartella);
    if d.symlink_metadata().is_err() {
        fs::create_dir_all(&d).map_err(|e| format!("Non riesco a creare {}: {e}", d.display()))?;
        let _ = fs::write(d.join(".gitignore"), "*\n");
    }
    let vera = d.canonicalize().map_err(|e| e.to_string())?;
    let padre = progetto().canonicalize().map_err(|e| e.to_string())?;
    if vera.parent() != Some(&padre) {
        return Err(format!("{} è un collegamento a un'altra cartella: non la uso.", d.display()));
    }
    Ok(())
}

/// Accetta solo indirizzi di questo PC e restituisce host e porta.
pub fn indirizzo_locale(url: &str) -> Result<(String, u16), String> {
    let errore = || format!("L'indirizzo deve essere su questo PC, per esempio http://127.0.0.1:8091, non {url}");
    let resto = url.strip_prefix("http://").ok_or_else(errore)?;
    let resto = resto.strip_suffix('/').unwrap_or(resto);
    let (host, porta) = resto.rsplit_once(':').ok_or_else(errore)?;
    let porta = porta.parse().map_err(|_| errore())?;
    match host {
        "127.0.0.1" | "localhost" => Ok(("127.0.0.1".into(), porta)),
        "[::1]" => Ok(("::1".into(), porta)),
        _ => Err(errore()),
    }
}

/// Cartella con configurazione, limiti e registro.
pub fn cartella() -> PathBuf {
    if let Some(d) = env::var_os("GUARDIANO_CARTELLA") {
        return d.into();
    }
    env::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".guardiano")
}

pub fn file_config() -> PathBuf {
    cartella().join("config.json")
}

/// Senza file valgono i valori predefiniti.
pub fn leggi() -> Result<Config, String> {
    let testo = match fs::read_to_string(file_config()) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => return Err(format!("Non riesco a leggere la configurazione: {e}")),
    };
    let errore = |e| format!("Configurazione non valida: {e}");
    let mut v: Value = serde_json::from_str(testo.trim_start_matches('\u{feff}')).map_err(errore)?;
    // Il file cambia solo alla prima modifica dalla plancia: fino ad allora lo leggono anche
    // le sessioni di Claude ancora aperte con la versione precedente.
    if elenco::da_convertire(&v) {
        elenco::converti(&mut v);
    }
    let c: Config = serde_json::from_value(v).map_err(errore)?;
    c.verifica()?;
    Ok(c)
}

pub fn scrivi(c: &Config) -> Result<(), String> {
    c.verifica()?;
    for d in c.cartelle_scrittura.iter().chain(&c.cartelle_lettura) {
        crate::percorsi::radice_valida(d)?;
    }
    crate::motore::verifica_percorsi(c, &leggi().unwrap_or_default())?;
    let vecchia = fs::read_to_string(file_config()).unwrap_or_default();
    if serde_json::from_str(vecchia.trim_start_matches('\u{feff}')).is_ok_and(|v| elenco::da_convertire(&v)) {
        let copia = cartella().join("config-prima-dell-elenco.json");
        scrivi_intero(&copia, &vecchia).map_err(|e| format!("Non riesco a conservare la configurazione precedente: {e}"))?;
    }
    let testo = serde_json::to_string_pretty(c).map_err(|e| e.to_string())?;
    scrivi_intero(&file_config(), &testo).map_err(|e| format!("Non riesco a salvare la configurazione: {e}"))
}

/// Scrive in un file provvisorio e poi lo rinomina, così nessuno legge un file a metà.
pub fn scrivi_intero(file: &Path, testo: &str) -> io::Result<()> {
    if let Some(d) = file.parent() {
        fs::create_dir_all(d)?;
    }
    let prov = file.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&prov, testo)?;
    fs::rename(&prov, file).inspect_err(|_| {
        let _ = fs::remove_file(&prov);
    })
}

#[cfg(test)]
mod prove {
    use super::*;

    #[test]
    fn solo_indirizzi_di_questo_pc() {
        assert!(indirizzo_locale("http://127.0.0.1:8080").is_ok());
        assert!(indirizzo_locale("http://localhost:1/").is_ok());
        for u in [
            "http://example.com:80",
            "http://0.0.0.0:80",
            "http://127.0.0.1.evil.com:80",
            "http://127.0.0.1@evil.com:80",
            "https://127.0.0.1:80",
            "http://192.168.1.2:80",
        ] {
            assert!(indirizzo_locale(u).is_err(), "{u}");
        }
    }

    #[test]
    fn valori_assurdi_rifiutati() {
        assert!(Config::default().verifica().is_ok());
        assert!(Config { max_token: 9000, ..Config::default() }.verifica().is_err());
        assert!(Config { gpu_hotspot_max: 200, ..Config::default() }.verifica().is_err());
        assert!(Config { temperatura: f64::NAN, ..Config::default() }.verifica().is_err());
    }
}
