//! Regola del firewall di Windows che toglie internet a llama-server.
//! Il collegamento su questo PC (127.0.0.1) non passa dal firewall e continua a funzionare.
//! Leggere le regole non richiede permessi. Per cambiarle Windows chiede ogni volta
//! la conferma di amministratore a PowerShell: il Guardiano non diventa mai amministratore.
use crate::config;
use serde_json::{Value, json};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

const PROGRAM: &str = "llama-server.exe";
/// Direzioni secondo INetFwRule: 1 entrata, 2 uscita.
/// I nomi restano quelli della prima versione: con altri, una regola già aggiunta non si riconoscerebbe.
const RULES: [(&str, u32); 2] = [("Guardiano: Qwen senza internet (uscita)", 2), ("Guardiano: Qwen senza internet (entrata)", 1)];

static LATEST: Mutex<Value> = Mutex::new(Value::Null);
static IN_PROGRESS: AtomicBool = AtomicBool::new(false);

/// L'ultimo stato letto, per la plancia.
pub fn last_item() -> Value {
    let mut v = LATEST.lock().unwrap().clone();
    if v.is_object() || IN_PROGRESS.load(Ordering::Relaxed) {
        v["in_corso"] = json!(IN_PROGRESS.load(Ordering::Relaxed));
    }
    v
}

/// Lavora a parte: la richiesta di amministratore può restare aperta a lungo.
pub fn run(action: String) -> Result<(), String> {
    if !matches!(action.as_str(), "verifica" | "aggiungi" | "togli") {
        return Err("Azione sconosciuta".into());
    }
    if IN_PROGRESS.swap(true, Ordering::Relaxed) {
        return Err("Una richiesta è già in corso: rispondi alla finestra di Windows.".into());
    }
    std::thread::spawn(move || {
        let v = execute(&action);
        *LATEST.lock().unwrap() = v;
        IN_PROGRESS.store(false, Ordering::Relaxed);
    });
    Ok(())
}

/// Esegue l'azione e poi rilegge sempre le regole: conta ciò che Windows ha davvero.
pub fn execute(action: &str) -> Value {
    let error = match action {
        "aggiungi" | "togli" => change(action == "aggiungi").err(),
        _ => None,
    };
    let mut v = verify().unwrap_or_else(|e| json!({"stato": "sconosciuto", "testo": e}));
    if let Some(e) = error {
        v["errore"] = json!(e);
    }
    v
}

/// Dalle regole lette ricava uno stato. `programma` è l'eseguibile in uso.
fn evaluate(read_at: &Value, program: &str) -> (&'static str, String) {
    let is_blank = vec![];
    let rules = read_at["regole"].as_array().unwrap_or(&is_blank);
    if program.is_empty() {
        return if rules.is_empty() {
            ("sconosciuto", "Avvia un modello di testo una volta, così riconosco il programma da bloccare.".into())
        } else {
            ("da aggiornare", "Ci sono regole, ma non so quale programma usano i modelli. Avviane uno e verifica di nuovo.".into())
        };
    }
    if rules.is_empty() {
        return ("assente", "Manca la regola: il programma dei modelli potrebbe collegarsi a internet.".into());
    }
    let is_valid = |direction: u32| {
        rules.iter().any(|r| {
            r["direzione"] == direction
                && r["attiva"] == true
                && r["blocca"] == true
                && r["ovunque"] == true
                && r["programma"].as_str().is_some_and(|p| p.to_lowercase() == program.to_lowercase())
        })
    };
    if !RULES.iter().all(|r| is_valid(r.1)) {
        return ("da aggiornare", "La regola è incompleta o riguarda un altro percorso: il programma in uso non è bloccato.".into());
    }
    if read_at["firewall_acceso"] != true {
        return ("spento", "La regola c'è, ma il firewall di Windows è spento.".into());
    }
    ("attiva", "Il programma dei modelli non può usare internet. Il collegamento con Claude resta attivo.".into())
}

fn verify() -> Result<Value, String> {
    let memory_state = config::folder().join("llama-server.txt");
    let known = std::fs::read_to_string(&memory_state).unwrap_or_default().trim().to_string();
    let port_number = config::read_current().and_then(|c| config::local_address(&c.address)).map(|x| x.1).unwrap_or(0);
    let read_at = system::read_current(port_number)?;
    // Il firewall rifiuta i nomi abbreviati di Windows, come C:\\PROGRA~1.
    let in_use = read_at["programma"].as_str().unwrap_or("");
    let in_use = std::fs::canonicalize(in_use).map_or(in_use.to_string(), |p| crate::paths::show(&p));
    let name = in_use.rsplit('\\').next().unwrap_or("").to_lowercase();
    if !in_use.is_empty() && name != PROGRAM {
        return Err(format!("All'indirizzo del modello locale risponde {name}, non {PROGRAM}: non lo blocco."));
    }
    let program = if in_use.is_empty() { known } else { in_use };
    if !program.is_empty() {
        let _ = config::write_whole(&memory_state, &program);
    }
    let (state, text) = evaluate(&read_at, &program);
    Ok(json!({"stato": state, "testo": text, "programma": program}))
}

/// Testo tra apici per PowerShell, che tratta come apici anche quelli tipografici.
fn quoted(t: &str) -> Result<String, String> {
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
fn commands(program: Option<&str>) -> Result<String, String> {
    let names = RULES.map(|r| format!("'{}'", r.0)).join(",");
    let mut s = format!(
        "$ErrorActionPreference='Stop'; \
         Get-NetFirewallRule -DisplayName {names} -ErrorAction SilentlyContinue | Remove-NetFirewallRule; "
    );
    if let Some(p) = program {
        let p = quoted(p)?;
        for (name, direction) in RULES {
            let direction = if direction == 1 { "Inbound" } else { "Outbound" };
            s += &format!(
                "New-NetFirewallRule -DisplayName '{name}' -Program {p} -Direction {direction} -Action Block -Profile Any | Out-Null; "
            );
        }
    }
    Ok(s + "exit 0")
}

/// I comandi che verrebbero eseguiti come amministratore, senza eseguirli.
pub fn show() -> Result<String, String> {
    match verify()?["programma"].as_str() {
        Some(p) if !p.is_empty() => commands(Some(p)),
        _ => commands(None),
    }
}

/// La regola che lascia entrare gli altri dispositivi di casa, solo verso questo programma e questa porta.
const NETWORK_RULE: &str = "Guardiano: plancia dalla rete locale";

fn network_commands(program: &str, port: u16) -> Result<String, String> {
    let p = quoted(program)?;
    // Se in passato la richiesta di Windows è stata rifiutata, resta un blocco che vincerebbe sul permesso.
    Ok(format!(
        "$ErrorActionPreference='Stop'; \
         Get-NetFirewallRule -DisplayName '{NETWORK_RULE}' -ErrorAction SilentlyContinue | Remove-NetFirewallRule; \
         Get-NetFirewallApplicationFilter -Program {p} -ErrorAction SilentlyContinue | Get-NetFirewallRule | \
         Where-Object {{ $_.Direction -eq 'Inbound' -and $_.Action -eq 'Block' }} | Remove-NetFirewallRule; \
         New-NetFirewallRule -DisplayName '{NETWORK_RULE}' -Program {p} -Direction Inbound -Action Allow -Protocol TCP \
         -LocalPort {port} -RemoteAddress LocalSubnet -Profile Private | Out-Null; exit 0"
    ))
}

/// Prepara Windows a ricevere gli altri dispositivi. Se la regola c'è già non chiede nulla;
/// se manca chiede la conferma solo con `ask`.
pub fn open_network(program: &str, port: u16, ask: bool) -> Result<(), String> {
    if !cfg!(windows) {
        return Ok(());
    }
    let read = || system::read_network(NETWORK_RULE, program, port);
    let v = read()?;
    if v["privata"] != true {
        return Err("Per Windows questa rete è pubblica. Impostala come privata nelle proprietà della rete, se è quella di casa.".into());
    }
    if v["pronta"] == true {
        return Ok(());
    }
    if !ask {
        return Err("Serve la conferma di amministratore.".into());
    }
    system::as_administrator(&network_commands(program, port)?)?;
    if read()?["pronta"] == true { Ok(()) } else { Err("La regola del firewall non risulta aggiunta.".into()) }
}

fn change(add_item: bool) -> Result<(), String> {
    if !add_item {
        return system::as_administrator(&commands(None)?);
    }
    let v = verify()?;
    match v["programma"].as_str() {
        Some(p) if !p.is_empty() => system::as_administrator(&commands(Some(p))?),
        _ => Err(v["testo"].as_str().unwrap_or("Programma sconosciuto.").into()),
    }
}

#[cfg(not(windows))]
mod system {
    use serde_json::Value;
    const WINDOWS_ONLY: &str = "La regola del firewall esiste solo su Windows.";
    pub fn read_current(_port: u16) -> Result<Value, String> {
        Err(WINDOWS_ONLY.into())
    }
    pub fn read_network(_rule: &str, _program: &str, _port: u16) -> Result<Value, String> {
        Err(WINDOWS_ONLY.into())
    }
    pub fn as_administrator(_commands: &str) -> Result<(), String> {
        Err(WINDOWS_ONLY.into())
    }
}

#[cfg(windows)]
pub use system::powershell;

#[cfg(windows)]
mod system {
    use serde_json::Value;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError, WAIT_OBJECT_0};
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};

    const WAIT_MS: u32 = 180_000;
    const READ: &str = r#"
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

    const READ_NETWORK: &str = r#"
$ErrorActionPreference='Stop'; [Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
$f=New-Object -ComObject HNetCfg.FwPolicy2
$mie=@($f.Rules | Where-Object { $_.Enabled -and $_.Direction -eq 1 -and $_.ApplicationName -and [Environment]::ExpandEnvironmentVariables($_.ApplicationName) -eq $env:GUARDIANO_PROGRAMMA })
$si=@($mie | Where-Object { $_.Name -eq $env:GUARDIANO_REGOLA -and $_.Action -eq 1 -and $_.Protocol -eq 6 -and $_.LocalPorts -eq $env:GUARDIANO_PORTA -and $_.RemoteAddresses -eq 'LocalSubnet' })
$no=@($mie | Where-Object { $_.Action -eq 0 -and ($_.Profiles -band 2) })
$privata=[bool]($f.CurrentProfileTypes -band 2)
$acceso=[bool]$f.FirewallEnabled(2)
@{ pronta=(-not $acceso -or ($si.Count -gt 0 -and $no.Count -eq 0)); privata=$privata } | ConvertTo-Json -Compress
"#;

    /// Percorso chiesto a Windows, non alle variabili d'ambiente.
    pub fn powershell() -> String {
        let mut b = [0u16; 260];
        // SAFETY: la lunghezza passata è quella del buffer.
        let n = unsafe { GetSystemDirectoryW(b.as_mut_ptr(), b.len() as u32) } as usize;
        format!("{}\\WindowsPowerShell\\v1.0\\powershell.exe", String::from_utf16_lossy(&b[..n.min(b.len())]))
    }

    pub fn read_current(port_number: u16) -> Result<Value, String> {
        read_with(READ, &[("GUARDIANO_PORTA", &port_number.to_string())])
    }

    pub fn read_network(rule: &str, program: &str, port: u16) -> Result<Value, String> {
        read_with(READ_NETWORK, &[("GUARDIANO_REGOLA", rule), ("GUARDIANO_PROGRAMMA", program), ("GUARDIANO_PORTA", &port.to_string())])
    }

    fn read_with(script: &str, values: &[(&str, &str)]) -> Result<Value, String> {
        let o = Command::new(powershell())
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .envs(values.iter().copied())
            .stdin(Stdio::null())
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .output()
            .map_err(|e| format!("Non riesco a leggere il firewall: {e}"))?;
        serde_json::from_slice(&o.stdout)
            .map_err(|_| format!("Non riesco a leggere il firewall: {}", String::from_utf8_lossy(&o.stderr).trim()))
    }

    /// Windows mostra la sua richiesta; senza conferma non cambia nulla.
    pub fn as_administrator(commands: &str) -> Result<(), String> {
        let wide = |t: &str| t.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (verb, file) = (wide("runas"), wide(&powershell()));
        let arguments = wide(&format!("-NoProfile -NonInteractive -WindowStyle Hidden -Command \"{commands}\""));
        // SAFETY: i testi restano validi per tutta la chiamata e il processo si chiude una volta sola.
        unsafe {
            let mut i: SHELLEXECUTEINFOW = std::mem::zeroed();
            i.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
            i.fMask = SEE_MASK_NOCLOSEPROCESS;
            i.lpVerb = verb.as_ptr();
            i.lpFile = file.as_ptr();
            i.lpParameters = arguments.as_ptr();
            if ShellExecuteExW(&mut i) == 0 {
                return Err(match GetLastError() {
                    ERROR_CANCELLED => "Non hai dato la conferma: non è cambiato nulla.".into(),
                    n => format!("Windows non ha avviato la richiesta (errore {n})."),
                });
            }
            if i.hProcess.is_null() {
                return Err("Windows non ha avviato la richiesta.".into());
            }
            let finished_one = WaitForSingleObject(i.hProcess, WAIT_MS) == WAIT_OBJECT_0;
            let mut code = 1;
            GetExitCodeProcess(i.hProcess, &mut code);
            CloseHandle(i.hProcess);
            match (finished_one, code) {
                (false, _) => Err("Windows non ha finito in tempo.".into()),
                (true, 0) => Ok(()),
                (true, n) => Err(format!("Windows ha rifiutato la modifica (codice {n}).")),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: &str = r"C:\Una cartella\llama-server.exe";

    fn read_at(program: &str, edit: impl Fn(&mut Value)) -> Value {
        let r = |d: u32| json!({"direzione": d, "attiva": true, "blocca": true, "ovunque": true, "programma": program});
        let mut v = json!({"firewall_acceso": true, "regole": [r(1), r(2)]});
        edit(&mut v);
        v
    }

    #[test]
    fn state_from_rules() {
        let s = |v: &Value, p: &str| evaluate(v, p).0;
        assert_eq!(s(&read_at(P, |_| ()), &P.to_uppercase()), "attiva");
        assert_eq!(s(&read_at(P, |_| ()), r"C:\Nuova\llama-server.exe"), "da aggiornare");
        assert_eq!(s(&read_at(P, |v| v["regole"][1]["attiva"] = json!(false)), P), "da aggiornare");
        assert_eq!(s(&read_at(P, |v| v["regole"][1]["ovunque"] = json!(false)), P), "da aggiornare");
        assert_eq!(s(&read_at(P, |v| v["regole"] = json!([v["regole"][0]])), P), "da aggiornare");
        assert_eq!(s(&read_at(P, |v| v["regole"] = json!([])), P), "assente");
        assert_eq!(s(&read_at(P, |v| v["regole"] = json!([])), ""), "sconosciuto");
        assert_eq!(s(&read_at(P, |v| v["firewall_acceso"] = json!(false)), P), "spento");
    }

    #[test]
    fn the_path_does_not_become_a_command() {
        assert_eq!(quoted(r"C:\l'IA $(calc)").unwrap(), r"'C:\l''IA $(calc)'");
        assert_eq!(quoted("a\u{2019}b").unwrap(), "'a\u{2019}\u{2019}b'");
        assert!(quoted("a\"b").is_err() && quoted("a\nb").is_err());
        assert!(!commands(None).unwrap().contains("New-NetFirewallRule"));
        assert!(!commands(Some(P)).unwrap().contains('"'));
        let n = network_commands(r"C:\l'IA\guardiano.exe", 47811).unwrap();
        assert!(n.contains(r"-Program 'C:\l''IA\guardiano.exe' -Direction Inbound -Action Allow") && n.contains("-RemoteAddress LocalSubnet -Profile Private"));
        assert!(!n.contains('"') && !n.contains("{{") && network_commands("a\"b", 1).is_err());
    }
}
