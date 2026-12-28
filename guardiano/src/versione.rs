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
