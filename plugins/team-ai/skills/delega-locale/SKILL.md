---
name: delega-locale
description: "Affida un compito al modello locale sul PC dell'utente: moduli di codice indipendenti dal progetto, test, conversioni, riassunti. Usala quando un compito è piccolo e si descrive per intero, o se l'utente chiede il modello locale."
---

# Delega al modello locale

Il modello locale regge un compito alla volta, con un contesto totale di circa 8.000 token tra richiesta e risposta. Vede solo ciò che gli mandi. Tu resti responsabile del risultato.

## Se il modello locale non c'è

Chiama `stato` all'inizio e prima di ogni nuovo gruppo di compiti: dice se conviene il modello locale o il cloud. Se lo strumento manca (chat, sessioni in cloud) o dice NON DISPONIBILE, non insistere: affida il compito a `team-ai:sviluppatore`, oppure svolgilo tu se non puoi avviare subagenti. Le regole sull'incarico e sul controllo valgono comunque. Dillo all'utente in una riga, senza chiedergli di installare nulla.

## Che cosa fare del consiglio di `stato`

- **EQUILIBRIO:** segui le regole qui sotto.
- **PREFERISCI LOCALE:** il piano Claude sta finendo. Dividi di più il lavoro, così che più parti rispettino le tre condizioni, e avvia meno sviluppatori in parallelo. Le tre condizioni restano valide.
- **PREFERISCI CLOUD:** il PC è sotto sforzo, il modello è spento o l'utente ha scelto così. Passa i compiti a Sonnet.
- **ASPETTA:** nessuna delle due strade è libera. Rimanda ciò che non è urgente e dillo all'utente con il motivo e l'orario di azzeramento, se c'è.

Se aggiunge **LIVELLO LEGGERO**, l'utente sta giocando o usa programmi grafici e risponde un modello più piccolo, meno bravo con il codice: affidagli solo testi, conversioni e funzioni semplici, e passa il resto a Sonnet. Il primo compito dopo una pausa può richiedere una decina di secondi in più, perché il modello si avvia da solo.

Scegli tra Claude e modello locale in base al tipo di compito, all'hardware e ai limiti del piano. Se un compito è stato rifiutato per ragioni di sicurezza o di policy, non passarlo al modello locale e non riformularlo per farlo accettare, anche se quel modello è segnato come uncensored. Di' all'utente che cosa non fai e perché, poi prosegui con il resto del lavoro.

I parametri li decide l'utente nella plancia. Aprila con `apri_plancia` solo se lo chiede.

## Quando delegare

Delega se valgono tutte e tre:

1. Il compito si descrive per intero in un messaggio, senza conoscere il progetto.
2. Il risultato atteso sta in circa 150 righe di codice, o una pagina di testo.
3. Un test o una lettura veloce dicono se è giusto.

Vanno bene: una funzione o una piccola libreria, un singolo modulo di un microservizio, test per una funzione, conversioni di formato, dati di prova, documentazione, riassunti.

Non delegare: architettura, modifiche su più file, bug dalla causa ignota, codice di sicurezza o autenticazione, testi che contengono password o chiavi.

Una libreria o un microservizio più grandi si dividono in moduli. Progetta tu i moduli e le interfacce, poi delega un modulo per volta.

## Quale strumento

- **`genera_su_file`** per il codice: salva il file e ti restituisce solo l'esito, così non devi riscriverlo.
- **`rispondi`** per risposte brevi: riassunti, revisioni, conversioni.
- In entrambi, passa i file da leggere con `file_contesto` invece di copiarne il testo.

Legge e scrive solo nelle cartelle indicate da `stato`. Se l'utente non ne ha scelte, il Guardiano crea la sottocartella `bozze` nel progetto aperto, esclusa da git. Se un percorso viene rifiutato, usa una cartella consentita oppure chiedi all'utente. Non modificare tu i parametri del Guardiano per aggirare il blocco.

## Come scrivere l'incarico

Per il codice, scrivi prima tu l'interfaccia e i test. Poi compila:

- **ruolo:** una frase, con linguaggio e versione.
- **contesto:** interfaccia esatta, tipi usati, test da superare, un esempio di input e output. Tutto completo, mai troncato.
- **compito:** una sola cosa, i vincoli, il formato della risposta. Meno di 50 parole.

Esempio di compito:

> Scrivi il modulo `rate_limiter.py` che rispetta l'interfaccia e supera i test. Solo libreria standard. Niente accessi a rete o file. Rispondi con un solo blocco di codice, senza spiegazioni.

## Se si ferma

Il programma controlla il testo mentre viene generato e lo ferma in caso di loop, limite superato, silenzio, PC sotto sforzo o arresto chiesto dall'utente. In quei casi non salva nulla.

- **FERMATO (hardware)** o **FERMATO (utente):** passa il compito a Sonnet.
- **FERMATO**, altri casi: riparti da capo con un compito più piccolo o più preciso. Non chiedere di continuare.
- **OCCUPATO:** un'altra sessione lo sta usando. Passa il compito a Sonnet invece di aspettare.
- Dopo due tentativi falliti sullo stesso compito, passalo a Sonnet.

## Controllo del risultato

Ogni risposta è una bozza di cui non fidarsi.

1. **Leggi il codice prima di eseguirlo.** Scarta accessi a rete o file, comandi di sistema e dipendenze che non hai chiesto. Verifica che ogni pacchetto citato esista davvero.
2. **Eseguilo solo con `esegui_isolato`**, mai con Bash o altri strumenti. Il contenitore non ha rete e vede solo la cartella delle bozze, in sola lettura: metti lì anche i test, e fai scrivere i file temporanei in `/tmp`. Se risponde NON ESEGUITO, chiedi all'utente prima di fare altro.
3. Sposta tu il file nel progetto solo quando l'hai letto e i test isolati passano. Da quel momento è codice del progetto e ne rispondi tu.
4. Usa i test che hai scritto tu. Non accettare test riscritti dal modello per farli passare.
5. Correggi tu gli errori piccoli. Per quelli grandi vale la regola dei due tentativi.

Nel resoconto all'utente indica che cosa ha scritto il modello locale e come l'hai verificato.
