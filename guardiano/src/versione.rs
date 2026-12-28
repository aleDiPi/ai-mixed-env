//! Versione in uso e versione installata. Claude Code scarica gli aggiornamenti in una cartella
//! nuova, ma le sessioni già aperte continuano con il programma di prima.
use std::path::Path;

pub const QUESTA: &str = env!("CARGO_PKG_VERSION");

/// Solo versioni come 0.4.0.
fn numeri(v: &str) -> Option<[u32; 3]> {
    let n: Vec<u32> = v.trim().split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    n.try_into().ok()
}

/// Una versione che non si legge è di un programma più vecchio di questo controllo.
pub fn piu_vecchia(v: &str, di: &str) -> bool {
    numeri(v) < numeri(di)
}

/// La versione più nuova installata accanto a questa, se ce n'è una.
pub fn piu_nuova_installata() -> Option<String> {
    cerca(&std::env::current_exe().ok()?, QUESTA)
}

/// Il plugin sta in `<versione>/server/guardiano.exe`, con una cartella per versione.
fn cerca(programma: &Path, questa: &str) -> Option<String> {
    let server = programma.parent()?;
    let versione = server.parent()?;
    numeri(versione.file_name()?.to_str()?)?;
    let interno = Path::new(server.file_name()?).join(programma.file_name()?);
    std::fs::read_dir(versione.parent()?)
        .ok()?
        .flatten()
        .filter(|d| d.path().join(&interno).is_file())
        .filter_map(|d| d.file_name().into_string().ok())
        .filter(|v| piu_vecchia(questa, v))
        .max_by_key(|v| numeri(v))
}

/// La versione pubblicata, dalla copia del marketplace che Claude Code tiene sul PC e aggiorna
/// da solo. Il Guardiano non si collega a internet: può essere indietro di qualche ora.
pub fn pubblicata() -> Option<String> {
    dal_marketplace(&std::env::current_exe().ok()?)
}

/// Da `plugins/cache/<marketplace>/<plugin>/<versione>/server/guardiano.exe`.
fn dal_marketplace(programma: &Path) -> Option<String> {
    let plugin = programma.ancestors().nth(3)?;
    let marketplace = plugin.parent()?;
    let plugins = marketplace.ancestors().nth(2)?;
    let file = plugins
        .join("marketplaces")
        .join(marketplace.file_name()?)
        .join("plugins")
        .join(plugin.file_name()?)
        .join(".claude-plugin")
        .join("plugin.json");
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    v["version"].as_str().filter(|v| numeri(v).is_some()).map(String::from)
}

#[cfg(test)]
mod prove {
    use super::*;

    #[test]
    fn confronto() {
        assert!(piu_vecchia("0.9.0", "0.10.0"));
        assert!(piu_vecchia("", "0.4.0"));
        assert!(!piu_vecchia("0.4.0", "0.4.0"));
        assert!(!piu_vecchia("1.0.0", "0.4.0"));
        assert!(!piu_vecchia("0.4.0", "sconosciuta"));
    }

    #[test]
    fn versione_dal_marketplace() {
        let d = std::env::temp_dir().join(format!("guardiano-pubblicata-{}", std::process::id()));
        let exe = d.join("cache").join("mio").join("team").join("0.4.0").join("server").join("g.exe");
        assert_eq!(dal_marketplace(&exe), None);
        let m = d.join("marketplaces").join("mio").join("plugins").join("team").join(".claude-plugin");
        std::fs::create_dir_all(&m).unwrap();
        std::fs::write(m.join("plugin.json"), r#"{"version": "0.5.0"}"#).unwrap();
        assert_eq!(dal_marketplace(&exe).as_deref(), Some("0.5.0"));
        std::fs::write(m.join("plugin.json"), r#"{"version": "<b>"}"#).unwrap();
        assert_eq!(dal_marketplace(&exe), None);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn versione_accanto() {
        let d = std::env::temp_dir().join(format!("guardiano-versioni-{}", std::process::id()));
        for v in ["0.3.0", "0.4.0", "0.10.0", "altro"] {
            std::fs::create_dir_all(d.join(v).join("server")).unwrap();
            std::fs::write(d.join(v).join("server").join("g.exe"), "").unwrap();
        }
        std::fs::create_dir_all(d.join("9.0.0")).unwrap(); // scaricata a metà: manca il programma
        let da = |v: &str| cerca(&d.join(v).join("server").join("g.exe"), v);
        assert_eq!(da("0.3.0").as_deref(), Some("0.10.0"));
        assert_eq!(da("0.10.0"), None);
        assert_eq!(da("altro"), None);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
