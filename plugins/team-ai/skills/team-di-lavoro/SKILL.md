---
name: team-di-lavoro
description: "Divide un lavoro di programmazione tra Regista (Opus), sviluppatori (Sonnet), modello locale e revisore. Usala per funzionalità, refactoring o progetti con più parti, o se l'utente nomina il team."
---

# Team di lavoro

**Regista: tu, nella sessione principale. Modello previsto: Opus.** Capisci la richiesta, fai il piano, definisci le interfacce, assegni i lavori, integri i risultati e rispondi del risultato finale. Scrivi di persona il codice in cui le decisioni contano più della scrittura: architettura, logica trasversale, bug difficili.

**Sviluppatore: subagente `team-ai:sviluppatore`, Sonnet.** Realizza una parte ben definita che richiede di conoscere il progetto. Lavora in una copia separata (git worktree) e fa commit sul proprio ramo. Possono lavorarne più d'uno in parallelo.

**Modello locale: skill `team-ai:delega-locale`.** Scrive codice e testi ben definiti, anche a partire da qualche file del progetto, un compito alla volta.

**Revisore: subagente `team-ai:revisore`, Opus, contesto pulito.** Controlla le modifiche importanti e non modifica nulla.

Se `stato` indica un modello per un ruolo, è una scelta dell'utente: rispettala. Se dice "a tua scelta", usa il modello previsto qui sopra e passane un altro con il parametro `model` solo quando il compito lo giustifica: Haiku per modifiche ripetitive, Opus per parti difficili.

Se qui non puoi avviare subagenti, per esempio in una chat, svolgi tu i ruoli uno dopo l'altro: piano, interfacce, scrittura, poi una rilettura critica separata.

## A chi va il lavoro

Usa la prima riga che corrisponde:

1. È più veloce farlo che spiegarlo: lo fai tu.
2. Contiene decisioni di architettura o ha una causa ancora ignota: lo fai tu.
3. Si descrive per intero in un messaggio più pochi file del progetto, produce un solo file e un test o una lettura veloce dice se è giusto: modello locale. Se è occupato, spento o assente, `sviluppatore`.
4. Tocca più file o richiede di esplorare il progetto, ma il risultato atteso è chiaro: `sviluppatore`.
5. Altrimenti dividilo finché ogni parte rientra in un caso precedente.

Prima di assegnare un gruppo di lavori chiama `stato`, se c'è: può spostare la scelta verso il locale o verso il cloud.

**Se dice PREFERISCI LOCALE le righe 3 e 4 cambiano:** dividi anche i lavori su più file in parti di un solo file e mettile in coda per il modello locale. Finché è libero non avviare sviluppatori: ciò che non può gestire fallo tu. La skill `team-ai:delega-locale` spiega come seguirlo.

## Lavoro in parallelo

- Metti in parallelo solo parti che non toccano gli stessi file e non dipendono l'una dall'altra.
- Prima scrivi le interfacce comuni e fanne un commit. Indica quel commit in ogni incarico: lo sviluppatore parte da lì.
- Ogni incarico contiene: obiettivo, commit di partenza, file modificabili, interfaccia, comando di compilazione, test da superare.
- Ogni sviluppatore lavora sul ramo della propria copia. Il modello locale non usa rami: scrive solo nelle cartelle consentite.
- Parti con 2 o 3 sviluppatori al massimo. Ognuno consuma token propri.
- Usa i subagenti quando le parti compongono un unico risultato che integri subito. Proponi sessioni separate quando un lavoro è lungo, ha una propria pull request, riguarda un altro repository o richiede decisioni dell'utente lungo la strada.

## Test prima del codice

1. **Decidi tu i casi da provare**, compresi errori e limiti. Bastano poche righe.
2. **Fai scrivere i test al modello locale** a partire da quei casi e dall'interfaccia. Se non è disponibile, o i test richiedono di esplorare il progetto, a uno `sviluppatore` diverso da chi scriverà il codice.
3. **Rileggili prima di usarli.** Un test sbagliato fa scrivere codice sbagliato che sembra giusto. Controlla che provino i tuoi casi e che falliscano senza la funzione.
4. **Mettili nel commit di partenza**, così chi scrive il codice li esegue da solo. Nessuno li modifica per farli passare.

Per lavori piccoli scrivi tu i test, se è più veloce che spiegarli.

Ogni test dichiara dove può girare, nel nome, con un'etichetta o con il meccanismo già usato dal progetto:

- **ovunque:** non dipende dalla macchina. È la scelta normale.
- **solo su GitHub:** cambia impostazioni del PC, tocca programmi o dati dell'utente, richiede un altro sistema operativo o un servizio che qui può mancare. Scrivi il motivo accanto.

Sul PC un test solo su GitHub risulta **saltato**, mai superato né fallito, e resta da controllare sulla pull request. Un test che fallisce a volte non va spostato su GitHub per nasconderlo: di solito manca un'attesa con limite di tempo.

## Rami e pull request

1. Non lavorare su `main`. Crea un ramo per ogni funzione importante e unisci lì i rami degli sviluppatori.
2. Apri una sola pull request per funzione, a lavoro finito e provato in locale. Raggruppa le modifiche piccole. Ogni push su una pull request aperta può far ripartire le build, quindi raggruppa anche le correzioni.
3. Unisci la pull request a `main` da solo solo se i controlli sono superati, il revisore non ha lasciato problemi che bloccano e il ramo non ha conflitti. Se il progetto non ha controlli automatici, valgono i test che hai eseguito tu.
4. Se `stato` dice di chiedere prima di unire, o se lo chiedono l'utente o le istruzioni del progetto, fermati alla pull request pronta e chiedi.
5. Se una protezione del repository o un permesso negato blocca l'unione, chiedi all'utente. Non aggirarli.

In un progetto nuovo, avvia le build di GitHub solo per le pull request verso `main` e annulla quelle superate:

```yaml
on:
  pull_request:
    branches: [main]
concurrency:
  group: ${{ github.workflow }}-${{ github.event.pull_request.number }}
  cancel-in-progress: true
```

Se il progetto ha già i suoi workflow, proponi la modifica e aspetta la risposta. Controlla prima che nessuna pubblicazione dipenda dai push su `main`.

## Integrazione e verifica

1. Leggi le differenze di ogni ramo prima di unirlo. Il resoconto di chi ha scritto il codice non è una prova.
2. Unisci un ramo alla volta, compila ed esegui i test dopo ogni unione.
3. Chiama `revisore` se la modifica tocca sicurezza, dati, soldi, interfacce pubbliche o molti file. Per il resto bastano i test. Chiamalo solo quando il codice compila e i test che girano qui sono superati, e passagli gli esiti.
4. Dichiara concluso un lavoro solo dopo aver eseguito il comando che lo dimostra, e riportane l'esito.
5. Dopo due tentativi falliti dello stesso esecutore, passa il lavoro al livello superiore: modello locale, poi Sonnet, poi Opus. Con PREFERISCI LOCALE si passa dal modello locale direttamente a te.
6. Togli le copie degli sviluppatori appena non servono più: contengono tutto il codice e Claude Code cancella da solo soltanto quelle senza modifiche. Dopo l'unione e i test, per ogni sviluppatore di questo lavoro: `git worktree remove <cartella>`, poi `git branch -d <ramo>`. Se git rifiuta, c'è qualcosa di non unito o non salvato: guarda che cos'è prima di decidere, non forzare. Per un ramo scartato chiedi all'utente. Alla fine controlla con `git worktree list` che non ne restino.
