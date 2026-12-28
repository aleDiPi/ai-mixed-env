---
name: team-di-lavoro
description: "Divide un lavoro di programmazione tra Regista (Opus), sviluppatori (Sonnet), modello locale e revisore. Usala per funzionalità, refactoring o progetti con più parti, o se l'utente nomina il team."
---

# Team di lavoro

**Regista: tu, nella sessione principale. Modello previsto: Opus.** Capisci la richiesta, fai il piano, definisci le interfacce, assegni i lavori, integri i risultati e rispondi del risultato finale. Scrivi di persona il codice in cui le decisioni contano più della scrittura: architettura, logica trasversale, bug difficili.

**Sviluppatore: subagente `team-ai:sviluppatore`, Sonnet.** Realizza una parte ben definita che richiede di conoscere il progetto. Lavora in una copia separata (git worktree) e fa commit sul proprio ramo. Possono lavorarne più d'uno in parallelo.

**Modello locale: skill `team-ai:delega-locale`.** Scrive codice indipendente dal progetto e testi semplici, un compito alla volta.

**Revisore: subagente `team-ai:revisore`, Opus, contesto pulito.** Controlla le modifiche importanti e non modifica nulla.

Se qui non puoi avviare subagenti, per esempio in una chat, svolgi tu i ruoli uno dopo l'altro: piano, interfacce, scrittura, poi una rilettura critica separata.

## A chi va il lavoro

Usa la prima riga che corrisponde:

1. È più veloce farlo che spiegarlo: lo fai tu.
2. Contiene decisioni di architettura o ha una causa ancora ignota: lo fai tu.
3. Si descrive per intero in un messaggio, senza conoscere il progetto, e un test dice se è giusto: modello locale. Se è occupato, spento o assente, `sviluppatore`.
4. Richiede il contesto del progetto, ma il risultato atteso è chiaro: `sviluppatore`.
5. Altrimenti dividilo finché ogni parte rientra in un caso precedente.

## Lavoro in parallelo

- Metti in parallelo solo parti che non toccano gli stessi file e non dipendono l'una dall'altra.
- Prima scrivi le interfacce comuni e fanne un commit. Indica quel commit in ogni incarico: lo sviluppatore parte da lì.
- Ogni incarico contiene: obiettivo, commit di partenza, file modificabili, interfaccia, comando di verifica.
- Parti con 2 o 3 sviluppatori al massimo. Ognuno consuma token propri.
- Usa i subagenti quando le parti compongono un unico risultato che integri subito. Proponi sessioni separate quando un lavoro è lungo, ha una propria pull request, riguarda un altro repository o richiede decisioni dell'utente lungo la strada.

## Integrazione e verifica

1. Leggi le differenze di ogni ramo prima di unirlo. Il resoconto di chi ha scritto il codice non è una prova.
2. Unisci un ramo alla volta ed esegui i test dopo ogni unione.
3. Chiama `revisore` se la modifica tocca sicurezza, dati, soldi, interfacce pubbliche o molti file. Per il resto bastano i test.
4. Dichiara concluso un lavoro solo dopo aver eseguito il comando che lo dimostra, e riportane l'esito.
5. Dopo due tentativi falliti dello stesso esecutore, passa il lavoro al livello superiore: modello locale, poi Sonnet, poi Opus.
