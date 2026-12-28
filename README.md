# AI mixed environment

Un ambiente per usare Claude insieme a un modello locale. Claude pianifica, integra e scrive il codice complesso. Il modello locale scrive porzioni di codice piccole e indipendenti, sul proprio PC.

**Stato: bozza 0.3.0.** Il Guardiano è stato provato su un PC Windows con Qwen 4 35B, una scheda AMD Radeon RX 6800 e Docker Desktop. Manca ancora la prova del team su un lavoro reale.

## Che cosa contiene

- [`plugins/team-ai`](plugins/team-ai): il plugin per Claude, con le regole del team, gli agenti e la configurazione del Guardiano. Il suo [README](plugins/team-ai/README.md) spiega dove funziona e come si configura.
- [`guardiano`](guardiano): il programma in Rust che collega Claude al modello locale e controlla loop, hardware e limiti del piano. Comprende la plancia per impostare i parametri.
- [`prove`](prove): le prove automatiche del programma, con un modello finto.

## Il team

| Ruolo | Modello | Compito |
|---|---|---|
| Regista | Opus | Piano, interfacce, codice complesso, integrazione |
| Sviluppatore | Sonnet | Parti ben definite, anche in parallelo, in copie separate |
| Modello locale | Uno di quelli presenti sul PC | Moduli indipendenti e testi semplici, uno alla volta |
| Revisore | Opus | Controllo indipendente delle modifiche importanti |

Il Guardiano consiglia il cloud se il PC è sotto sforzo e il locale se il piano Claude sta finendo. Ferma il modello locale se entra in un loop e gli permette di leggere e scrivere solo nelle cartelle scelte.

## Installazione

In Claude Code:

```
/plugin marketplace add aleDiPi/ai-mixed-env
/plugin install team-ai@ai-mixed-env
```

Il plugin pronto, con l'eseguibile per Windows, sta nel ramo `pacchetto`: GitHub lo costruisce e lo prova a ogni pull request, e lo pubblica quando viene unita.

Per il modello locale serve anche [llama.cpp](https://github.com/ggml-org/llama.cpp/releases). Il programma e i modelli non sono inclusi: vanno scaricati dai rispettivi autori.

Il server del modello deve ascoltare solo su `127.0.0.1`. Non va esposto su internet.

## Eseguire le prove

Servono [Rust](https://rustup.rs) 1.89 o successivo e [Node.js](https://nodejs.org) 22, solo per le prove:

```
cd guardiano
cargo test --release
cargo build --release --bins --examples
node ../prove/prova.mjs target/release/guardiano
```

Su Windows il file si chiama `guardiano.exe`.

## Licenza

[MIT](LICENSE)
