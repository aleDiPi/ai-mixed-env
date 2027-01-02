//! Versione in uso e versione installata. Claude Code scarica gli aggiornamenti in una cartella
//! nuova, ma le sessioni già aperte continuano con il programma di prima.
use std::path::{Path, PathBuf};

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// Quella da mostrare. `compila.ps1` aggiunge un numero alle versioni modificate sul PC, come
/// 0.7.1-mod3: così si vede quale programma sta girando davvero.
pub const LABEL: &str = match option_env!("GUARDIANO_VERSIONE") {
    Some(v) if !v.is_empty() => v,
    _ => CURRENT,
};

/// Solo versioni come 0.4.0.
fn numbers(v: &str) -> Option<[u32; 3]> {
    let n: Vec<u32> = v.trim().split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    n.try_into().ok()
}

/// La versione e il numero della modifica, 0 per quelle pubblicate.
fn with_mod(v: &str) -> Option<([u32; 3], u32)> {
    let (base, count) = v.trim().split_once("-mod").unwrap_or((v, "0"));
    Some((numbers(base)?, count.parse().ok()?))
}

/// Una versione che non si legge è di un programma più vecchio di questo controllo.
pub fn oldest(v: &str, of_key: &str) -> bool {
    with_mod(v) < with_mod(of_key)
}

/// La versione più nuova installata accanto a questa, se ce n'è una.
pub fn newest_installed() -> Option<String> {
    search(&std::env::current_exe().ok()?, CURRENT)
}

/// Il plugin sta in `<versione>/server/guardiano.exe`, con una cartella per versione.
fn search(program: &Path, this_version: &str) -> Option<String> {
    let server = program.parent()?;
    let version = server.parent()?;
    numbers(version.file_name()?.to_str()?)?;
    let internal = Path::new(server.file_name()?).join(program.file_name()?);
    std::fs::read_dir(version.parent()?)
        .ok()?
        .flatten()
        .filter(|d| d.path().join(&internal).is_file())
        .filter_map(|d| d.file_name().into_string().ok())
        .filter(|v| oldest(this_version, v))
        .max_by_key(|v| numbers(v))
}

/// La versione pubblicata, dalla copia del marketplace che Claude Code tiene sul PC e aggiorna
/// da solo. Il Guardiano non si collega a internet: può essere indietro di qualche ora.
pub fn published() -> Option<String> {
    from_marketplace(&std::env::current_exe().ok()?)
}

/// Cartella dei plugin, marketplace e plugin,
/// da `plugins/cache/<marketplace>/<plugin>/<versione>/server/guardiano.exe`.
fn place(program: &Path) -> Option<(PathBuf, String, String)> {
    let name = |p: &Path| p.file_name()?.to_str().map(String::from);
    let plugin = program.ancestors().nth(3)?;
    let marketplace = plugin.parent()?;
    let cache = marketplace.parent()?;
    numbers(&name(program.ancestors().nth(2)?)?)?;
    (name(cache)? == "cache").then_some(())?;
    Some((cache.parent()?.into(), name(marketplace)?, name(plugin)?))
}

/// La cartella del plugin installato, la stessa per tutte le sue versioni.
pub fn plugin_folder(program: &Path) -> Option<&Path> {
    place(program)?;
    program.ancestors().nth(3)
}

/// Come lo chiama Claude Code: `plugin@marketplace`. Manca se il programma non è installato come plugin.
pub fn plugin_name() -> Option<String> {
    let (_, marketplace, plugin) = place(&std::env::current_exe().ok()?)?;
    Some(format!("{plugin}@{marketplace}"))
}

/// L'utente ha acceso in Claude Code gli aggiornamenti automatici di questo marketplace?
pub fn automatic_updates() -> bool {
    std::env::current_exe().is_ok_and(|p| running(&p) == Some(true))
}

fn running(program: &Path) -> Option<bool> {
    let (plugins, marketplace, _) = place(program)?;
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(plugins.join("known_marketplaces.json")).ok()?).ok()?;
    v[marketplace]["autoUpdate"].as_bool()
}

fn from_marketplace(program: &Path) -> Option<String> {
    let (plugins, marketplace, plugin) = place(program)?;
    let file = plugins.join("marketplaces").join(marketplace).join("plugins").join(plugin).join(".claude-plugin").join("plugin.json");
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    v["version"].as_str().filter(|v| numbers(v).is_some()).map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparison() {
        assert!(oldest("0.9.0", "0.10.0"));
        assert!(oldest("", "0.4.0"));
        assert!(!oldest("0.4.0", "0.4.0"));
        assert!(!oldest("1.0.0", "0.4.0"));
        assert!(!oldest("0.4.0", "sconosciuta"));
        // Una versione modificata viene dopo quella da cui parte e prima della successiva.
        assert!(oldest("0.7.0", "0.7.0-mod1") && oldest("0.7.0-mod2", "0.7.0-mod10") && oldest("0.7.0-mod10", "0.7.1"));
        assert!(!oldest("0.7.0-mod1", "0.7.0") && !oldest("0.7.0-mod1", "0.7.0-mod1"));
    }

    #[test]
    fn version_from_marketplace() {
        let d = std::env::temp_dir().join(format!("guardiano-pubblicata-{}", std::process::id()));
        let exe = d.join("cache").join("mio").join("team").join("0.4.0").join("server").join("g.exe");
        assert_eq!(from_marketplace(&exe), None);
        let m = d.join("marketplaces").join("mio").join("plugins").join("team").join(".claude-plugin");
        std::fs::create_dir_all(&m).unwrap();
        std::fs::write(m.join("plugin.json"), r#"{"version": "0.5.0"}"#).unwrap();
        assert_eq!(from_marketplace(&exe).as_deref(), Some("0.5.0"));
        std::fs::write(m.join("plugin.json"), r#"{"version": "<b>"}"#).unwrap();
        assert_eq!(from_marketplace(&exe), None);
        // Gli aggiornamenti automatici valgono solo se accesi per questo marketplace.
        assert_eq!(running(&exe), None);
        for (text, expected) in [(r#"{"mio": {"autoUpdate": true}}"#, Some(true)), (r#"{"altro": {"autoUpdate": true}, "mio": {}}"#, None)] {
            std::fs::write(d.join("known_marketplaces.json"), text).unwrap();
            assert_eq!(running(&exe), expected);
        }
        let (_, marketplace, plugin) = place(&exe).unwrap();
        assert_eq!((marketplace.as_str(), plugin.as_str()), ("mio", "team"));
        assert!(place(Path::new("/progetto/guardiano/target/release/g")).is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn version_beside() {
        let d = std::env::temp_dir().join(format!("guardiano-versioni-{}", std::process::id()));
        for v in ["0.3.0", "0.4.0", "0.10.0", "altro"] {
            std::fs::create_dir_all(d.join(v).join("server")).unwrap();
            std::fs::write(d.join(v).join("server").join("g.exe"), "").unwrap();
        }
        std::fs::create_dir_all(d.join("9.0.0")).unwrap(); // scaricata a metà: manca il programma
        let from_pos = |v: &str| search(&d.join(v).join("server").join("g.exe"), v);
        assert_eq!(from_pos("0.3.0").as_deref(), Some("0.10.0"));
        assert_eq!(from_pos("0.10.0"), None);
        assert_eq!(from_pos("altro"), None);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
