# Sviluppare team-ai

Plugin di Claude Code: skill e agenti in `plugins/team-ai/`, il Guardiano (Rust) in `guardiano/`, prove in `prove/`. Testi e commenti in italiano semplice; nomi di moduli, tipi, funzioni e variabili in inglese. Come usarlo e cosa fa: `plugins/team-ai/README.md`.

## Compilare

`.\compila.ps1` compila il programma, senza prove, e lo mette al posto di quello installato: lo lancia l'utente. Con `-SoloCompila` non tocca quello installato. Se il codice è diverso da `origin/main` la versione diventa, per esempio, `0.7.1-mod3`: il numero cresce a ogni modifica compilata e si legge nella plancia o con `guardiano.exe versione`.

## Prove

Dalla cartella `guardiano/`:

```
cargo clippy --release --all-targets -- -D warnings
cargo test --release
cargo build --release --bins --examples
node ../prove/prova.mjs target/release/guardiano
```

Su Windows l'ultimo percorso finisce con `.exe`. Le prove usano modelli finti e una porta scelta da loro: non serve la scheda grafica. Eseguile sul PC prima di aprire una pull request.

Le prove d'uso sono divise in gruppi che partono insieme. Aggiungendo il nome di un gruppo in fondo al comando, per esempio `storia`, gira solo quello. Una prova nuova va nel gruppo che le somiglia; in `pc` solo se guarda i processi di tutto il computer.

In `prova.mjs` ogni prova dichiara dove gira: `test` ovunque, `soloGithub` solo su GitHub, con il motivo. Usa la seconda se la prova cambia le impostazioni del PC, tocca un Guardiano installato o richiede programmi che possono mancare. Sul PC risulta saltata: non contarla come superata. Aspetta le condizioni con un limite di tempo invece di contare su una pausa fissa.

Non lanciare `cargo fmt`: il codice ha righe più lunghe.

Se Rust manca, non installarlo senza chiedere: le stesse prove partono su GitHub, su Windows e Ubuntu, per ogni pull request verso `main`. Ogni push le fa ripartire, quindi raccogli le modifiche.

## Usare il plugin mentre lo sviluppi

Il plugin installato serve a delegare il lavoro; quello che stai scrivendo si prova a parte.

- Non sostituire, fermare o aggiornare il Guardiano installato e non toccare `~/.guardiano`.
- Avvia l'eseguibile di sviluppo con `GUARDIANO_CARTELLA` su una cartella vuota fuori dal repository, `GUARDIANO_SENZA_ICONA=1` e, nel suo `config.json`, un `indirizzo` con una porta diversa da 8091.
- Per provare modelli veri aspetta che quello installato sia spento: sulla scheda grafica ne sta uno solo.
- Al modello locale vanno parti che si capiscono da sole. Il codice Rust che dipende dal resto del Guardiano va a Sonnet.
- Le skill e gli agenti modificati valgono solo dopo l'aggiornamento del plugin. Per provarli prima: `claude --plugin-dir plugins/team-ai`, con il plugin installato disattivato e un eseguibile in `plugins/team-ai/server/`, che git ignora.

## Regole

- Il repository è pubblico: niente nomi utente, email, percorsi del PC, chiavi, modelli o programmi di altri. Controlla il diff prima di ogni commit.
- Tutto ascolta solo su `127.0.0.1`, con una sola eccezione: la plancia può aprirsi alla rete di casa (`network.rs`). È spenta a ogni avvio, la accende l'utente dal PC, entra solo chi usa un link valido una volta. Da un altro dispositivo non si scelgono programmi, percorsi di rete o altri inviti. Il server dei modelli resta sempre su `127.0.0.1`.
- Ciò che si crea nella plancia vive solo in memoria: niente testo o immagini in file, registri, `localStorage`. I file che servono a `sd-cli` si cancellano subito e, dopo una chiusura improvvisa, al primo avvio.
- Il Guardiano non si collega a internet, non scarica nulla e non legge credenziali.
- Nessun nome di modello nel codice: nomi, tipi e limiti vengono dall'elenco dell'utente.
- "Uncensored" è solo un'etichetta: un compito rifiutato da Claude non passa al modello locale.
- La configurazione delle versioni precedenti deve restare leggibile. Le chiavi dei JSON, i comandi, gli strumenti e gli indirizzi `/api` restano in italiano: nel codice Rust il nome inglese porta `#[serde(rename = "...")]`.

## Pubblicare

Un ramo e una pull request per ogni funzione finita. Alza la versione in `guardiano/Cargo.toml`, `guardiano/Cargo.lock` e `plugins/team-ai/.claude-plugin/plugin.json`: senza, chi ha il plugin non riceve l'aggiornamento. All'unione `pubblica.yml` mette nel ramo `pacchetto` l'eseguibile già provato; quel ramo non si modifica a mano.
