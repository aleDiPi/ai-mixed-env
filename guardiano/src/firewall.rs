//! Regola del firewall di Windows che toglie internet a llama-server.
//! Il collegamento su questo PC (127.0.0.1) non passa dal firewall e continua a funzionare.
//! Leggere le regole non richiede permessi. Per cambiarle Windows chiede ogni volta
//! la conferma di amministratore a PowerShell: il Guardiano non diventa mai amministratore.
use crate::config;
use serde_json::{Value, json};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

const PROGRAMMA: &str = "llama-server.exe";
/// Direzioni secondo INetFwRule: 1 entrata, 2 uscita.
/// I nomi restano quelli della prima versione: con altri, una regola già aggiunta non si riconoscerebbe.
const REGOLE: [(&str, u32); 2] = [("Guardiano: Qwen senza internet (uscita)", 2), ("Guardiano: Qwen senza internet (entrata)", 1)];

static ULTIMO: Mutex<Value> = Mutex::new(Value::Null);
static IN_CORSO: AtomicBool = AtomicBool::new(false);

/// L'ultimo stato letto, per la plancia.
pub fn ultimo() -> Value {
    let mut v = ULTIMO.lock().unwrap().clone();
    if v.is_object() || IN_CORSO.load(Ordering::Relaxed) {
        v["in_corso"] = json!(IN_CORSO.load(Ordering::Relaxed));
    }
    v
}

/// Lavora a parte: la richiesta di amministratore può restare aperta a lungo.
pub fn avvia(azione: String) -> Result<(), String> {
    if !matches!(azione.as_str(), "verifica" | "aggiungi" | "togli") {
        return Err("Azione sconosciuta".into());
    }
    if IN_CORSO.swap(true, Ordering::Relaxed) {
        return Err("Una richiesta è già in corso: rispondi alla finestra di Windows.".into());
    }
    std::thread::spawn(move || {
        let v = esegui(&azione);
        *ULTIMO.lock().unwrap() = v;
        IN_CORSO.store(false, Ordering::Relaxed);
    });
    Ok(())
}

/// Esegue l'azione e poi rilegge sempre le regole: conta ciò che Windows ha davvero.
pub fn esegui(azione: &str) -> Value {
    let errore = match azione {
        "aggiungi" | "togli" => cambia(azione == "aggiungi").err(),
        _ => None,
    };
    let mut v = verifica().unwrap_or_else(|e| json!({"stato": "sconosciuto", "testo": e}));
    if let Some(e) = errore {
        v["errore"] = json!(e);
    }
    v
}

/// Dalle regole lette ricava uno stato. `programma` è l'eseguibile in uso.
fn valuta(letto: &Value, programma: &str) -> (&'static str, String) {
    let vuoto = vec![];
    let regole = letto["regole"].as_array().unwrap_or(&vuoto);
    if programma.is_empty() {
        return if regole.is_empty() {
            ("sconosciuto", "Avvia un modello di testo una volta, così riconosco il programma da bloccare.".into())
        } else {
            ("da aggiornare", "Ci sono regole, ma non so quale programma usano i modelli. Avviane uno e verifica di nuovo.".into())
        };
    }
    if regole.is_empty() {
        return ("assente", "Manca la regola: il programma dei modelli potrebbe collegarsi a internet.".into());
    }
    let valida = |direzione: u32| {
        regole.iter().any(|r| {
            r["direzione"] == direzione
                && r["attiva"] == true
                && r["blocca"] == true
                && r["ovunque"] == true
                && r["programma"].as_str().is_some_and(|p| p.to_lowercase() == programma.to_lowercase())
        })
    };
    if !REGOLE.iter().all(|r| valida(r.1)) {
        return ("da aggiornare", "La regola è incompleta o riguarda un altro percorso: il programma in uso non è bloccato.".into());
    }
    if letto["firewall_acceso"] != true {
        return ("spento", "La regola c'è, ma il firewall di Windows è spento.".into());
    }
    ("attiva", "Il programma dei modelli non può usare internet. Il collegamento con Claude resta attivo.".into())
}

fn verifica() -> Result<Value, String> {
    let ricordo = config::cartella().join("llama-server.txt");
    let noto = std::fs::read_to_string(&ricordo).unwrap_or_default().trim().to_string();
    let porta = config::leggi().and_then(|c| config::indirizzo_locale(&c.indirizzo)).map(|x| x.1).unwrap_or(0);
    let letto = sistema::leggi(porta)?;
    // Il firewall rifiuta i nomi abbreviati di Windows, come C:\\PROGRA~1.
    let in_uso = letto["programma"].as_str().unwrap_or("");
    let in_uso = std::fs::canonicalize(in_uso).map_or(in_uso.to_string(), |p| crate::percorsi::mostra(&p));
    let nome = in_uso.rsplit('\\').next().unwrap_or("").to_lowercase();
    if !in_uso.is_empty() && nome != PROGRAMMA {
        return Err(format!("All'indirizzo del modello locale risponde {nome}, non {PROGRAMMA}: non lo blocco."));
    }
    let programma = if in_uso.is_empty() { noto } else { in_uso };
    if !programma.is_empty() {
        let _ = config::scrivi_intero(&ricordo, &programma);
    }
    let (stato, testo) = valuta(&letto, &programma);
    Ok(json!({"stato": stato, "testo": testo, "programma": programma}))
}

/// Testo tra apici per PowerShell, che tratta come apici anche quelli tipografici.
fn tra_apici(t: &str) -> Result<String, String> {
    if t.contains('"') || t.chars().any(char::is_control) {
        return Err("Percorso non valido.".into());
    }
    let mut s = String::from("'");
    for c in t.chars() {
        s.push(c);
        if matches!(c, '\'' | '\u{2018}'..='\u{201B}') {
            s.push(c);
        }
    }
    Ok(s + "'")
}

/// I comandi mostrati da Windows nella richiesta di amministratore.
fn comandi(programma: Option<&str>) -> Result<String, String> {
    let nomi = REGOLE.map(|r| format!("'{}'", r.0)).join(",");
    let mut s = format!(
        "$ErrorActionPreference='Stop'; \
         Get-NetFirewallRule -DisplayName {nomi} -ErrorAction SilentlyContinue | Remove-NetFirewallRule; "
    );
    if let Some(p) = programma {
        let p = tra_apici(p)?;
        for (nome, direzione) in REGOLE {
            let direzione = if direzione == 1 { "Inbound" } else { "Outbound" };
            s += &format!(
                "New-NetFirewallRule -DisplayName '{nome}' -Program {p} -Direction {direzione} -Action Block -Profile Any | Out-Null; "
            );
        }
    }
    Ok(s + "exit 0")
}

/// I comandi che verrebbero eseguiti come amministratore, senza eseguirli.
pub fn mostra() -> Result<String, String> {
    match verifica()?["programma"].as_str() {
        Some(p) if !p.is_empty() => comandi(Some(p)),
        _ => comandi(None),
    }
}

fn cambia(aggiungi: bool) -> Result<(), String> {
    if !aggiungi {
        return sistema::come_amministratore(&comandi(None)?);
    }
    let v = verifica()?;
    match v["programma"].as_str() {
        Some(p) if !p.is_empty() => sistema::come_amministratore(&comandi(Some(p))?),
        _ => Err(v["testo"].as_str().unwrap_or("Programma sconosciuto.").into()),
    }
}

#[cfg(not(windows))]
mod sistema {
    use serde_json::Value;
    const SOLO_WINDOWS: &str = "La regola del firewall esiste solo su Windows.";
    pub fn leggi(_porta: u16) -> Result<Value, String> {
        Err(SOLO_WINDOWS.into())
    }
    pub fn come_amministratore(_comandi: &str) -> Result<(), String> {
        Err(SOLO_WINDOWS.into())
    }
}

#[cfg(windows)]
pub use sistema::powershell;

#[cfg(windows)]
mod sistema {
    use serde_json::Value;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError, WAIT_OBJECT_0};
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};

    const ATTESA_MS: u32 = 180_000;
    const LEGGI: &str = r#"
$ErrorActionPreference='Stop'; [Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
$f=New-Object -ComObject HNetCfg.FwPolicy2
$regole=@($f.Rules | Where-Object { $_.Name -like 'Guardiano: Qwen senza internet (*' } | ForEach-Object {
  @{ direzione=$_.Direction; attiva=$_.Enabled; blocca=($_.Action -eq 0)
     programma=[Environment]::ExpandEnvironmentVariables($_.ApplicationName)
     ovunque=($_.Profiles -eq 2147483647 -and $_.Protocol -eq 256 -and $_.RemoteAddresses -eq '*' -and $_.LocalAddresses -eq '*') } })
$acceso=$true
foreach($p in 1,2,4){ if(($f.CurrentProfileTypes -band $p) -and -not $f.FirewallEnabled($p)){ $acceso=$false } }
$pid_=Get-NetTCPConnection -State Listen -LocalPort $env:GUARDIANO_PORTA -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty OwningProcess
$programma=if($pid_){ (Get-Process -Id $pid_ -ErrorAction SilentlyContinue).Path }
@{ regole=$regole; firewall_acceso=$acceso; programma=[string]$programma } | ConvertTo-Json -Depth 4 -Compress
"#;

    /// Percorso chiesto a Windows, non alle variabili d'ambiente.
    pub fn powershell() -> String {
        let mut b = [0u16; 260];
        // SAFETY: la lunghezza passata è quella del buffer.
        let n = unsafe { GetSystemDirectoryW(b.as_mut_ptr(), b.len() as u32) } as usize;
        format!("{}\\WindowsPowerShell\\v1.0\\powershell.exe", String::from_utf16_lossy(&b[..n.min(b.len())]))
    }

    pub fn leggi(porta: u16) -> Result<Value, String> {
        let o = Command::new(powershell())
            .args(["-NoProfile", "-NonInteractive", "-Command", LEGGI])
            .env("GUARDIANO_PORTA", porta.to_string())
            .stdin(Stdio::null())
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .output()
            .map_err(|e| format!("Non riesco a leggere il firewall: {e}"))?;
        serde_json::from_slice(&o.stdout)
            .map_err(|_| format!("Non riesco a leggere il firewall: {}", String::from_utf8_lossy(&o.stderr).trim()))
    }

    /// Windows mostra la sua richiesta; senza conferma non cambia nulla.
    pub fn come_amministratore(comandi: &str) -> Result<(), String> {
        let largo = |t: &str| t.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (verbo, file) = (largo("runas"), largo(&powershell()));
        let argomenti = largo(&format!("-NoProfile -NonInteractive -WindowStyle Hidden -Command \"{comandi}\""));
        // SAFETY: i testi restano validi per tutta la chiamata e il processo si chiude una volta sola.
        unsafe {
            let mut i: SHELLEXECUTEINFOW = std::mem::zeroed();
            i.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
            i.fMask = SEE_MASK_NOCLOSEPROCESS;
            i.lpVerb = verbo.as_ptr();
            i.lpFile = file.as_ptr();
            i.lpParameters = argomenti.as_ptr();
            if ShellExecuteExW(&mut i) == 0 {
                return Err(match GetLastError() {
                    ERROR_CANCELLED => "Non hai dato la conferma: non è cambiato nulla.".into(),
                    n => format!("Windows non ha avviato la richiesta (errore {n})."),
                });
            }
            if i.hProcess.is_null() {
                return Err("Windows non ha avviato la richiesta.".into());
            }
            let finito = WaitForSingleObject(i.hProcess, ATTESA_MS) == WAIT_OBJECT_0;
            let mut codice = 1;
            GetExitCodeProcess(i.hProcess, &mut codice);
            CloseHandle(i.hProcess);
            match (finito, codice) {
                (false, _) => Err("Windows non ha finito in tempo.".into()),
                (true, 0) => Ok(()),
                (true, n) => Err(format!("Windows ha rifiutato la modifica (codice {n}).")),
            }
        }
    }
}

#[cfg(test)]
mod prove {
    use super::*;

    const P: &str = r"C:\Una cartella\llama-server.exe";

    fn letto(programma: &str, modifica: impl Fn(&mut Value)) -> Value {
        let r = |d: u32| json!({"direzione": d, "attiva": true, "blocca": true, "ovunque": true, "programma": programma});
        let mut v = json!({"firewall_acceso": true, "regole": [r(1), r(2)]});
        modifica(&mut v);
        v
    }

    #[test]
    fn stato_dalle_regole() {
        let s = |v: &Value, p: &str| valuta(v, p).0;
        assert_eq!(s(&letto(P, |_| ()), &P.to_uppercase()), "attiva");
        assert_eq!(s(&letto(P, |_| ()), r"C:\Nuova\llama-server.exe"), "da aggiornare");
        assert_eq!(s(&letto(P, |v| v["regole"][1]["attiva"] = json!(false)), P), "da aggiornare");
        assert_eq!(s(&letto(P, |v| v["regole"][1]["ovunque"] = json!(false)), P), "da aggiornare");
        assert_eq!(s(&letto(P, |v| v["regole"] = json!([v["regole"][0]])), P), "da aggiornare");
        assert_eq!(s(&letto(P, |v| v["regole"] = json!([])), P), "assente");
        assert_eq!(s(&letto(P, |v| v["regole"] = json!([])), ""), "sconosciuto");
        assert_eq!(s(&letto(P, |v| v["firewall_acceso"] = json!(false)), P), "spento");
    }

    #[test]
    fn il_percorso_non_diventa_un_comando() {
        assert_eq!(tra_apici(r"C:\l'IA $(calc)").unwrap(), r"'C:\l''IA $(calc)'");
        assert_eq!(tra_apici("a\u{2019}b").unwrap(), "'a\u{2019}\u{2019}b'");
        assert!(tra_apici("a\"b").is_err() && tra_apici("a\nb").is_err());
        assert!(!comandi(None).unwrap().contains("New-NetFirewallRule"));
        assert!(!comandi(Some(P)).unwrap().contains('"'));
    }
}
