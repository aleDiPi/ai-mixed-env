# AI mixed environment

Un ambiente per usare Claude insieme a un modello locale. Claude pianifica, integra e scrive il codice complesso. Il modello locale scrive porzioni di codice piccole e indipendenti, sul proprio PC.

**Stato: bozza 0.1.0.** Il programma è stato provato solo con un modello finto. Mancano ancora la prova con Qwen vero, la prova sul PC Windows di destinazione e quella del team su un lavoro reale.

## Che cosa contiene

- [`plugins/team-ai`](plugins/team-ai): il plugin per Claude, con le regole del team, gli agenti e il collegamento al modello locale. Il suo [README](plugins/team-ai/README.md) spiega dove funziona e come si configura.
- [`prove`](prove): le prove automatiche del programma, con un modello finto.

## Il team

| Ruolo | Modello | Compito |
|---|---|---|
| Regista | Opus | Piano, interfacce, codice complesso, integrazione |
| Sviluppatore | Sonnet | Parti ben definite, anche in parallelo, in copie separate |
| Modello locale | Qwen | Moduli indipendenti e testi semplici, uno alla volta |
| Revisore | Opus | Controllo indipendente delle modifiche importanti |

Un programma ferma il modello locale se entra in un loop e gli permette di leggere e scrivere solo nelle cartelle scelte.

## Installazione

In Claude Code:

```
/plugin marketplace add aleDiPi/ai-mixed-env
/plugin install team-ai@ai-mixed-env
```

Per il modello locale servono anche [Node.js](https://nodejs.org) 18 o successivo e [llama.cpp](https://github.com/ggml-org/llama.cpp/releases). Modelli ed eseguibili non sono inclusi: vanno scaricati dai rispettivi autori.

Il server del modello deve ascoltare solo su `127.0.0.1`. Non va esposto su internet.

## Eseguire le prove

```
node prove/prova.mjs
```
