---
name: delega-locale
description: "Affida un compito al modello locale sul PC dell'utente: moduli di codice indipendenti dal progetto, test, conversioni, riassunti. Usala quando un compito è piccolo e si descrive per intero, o se l'utente chiede il modello locale."
---

# Delega al modello locale

Il modello locale regge un compito alla volta, con un contesto totale di circa 8.000 token tra richiesta e risposta. Vede solo ciò che gli mandi. Quali modelli ci sono lo dice `stato`: non dare per scontato che ce ne sia uno preciso. Tu resti responsabile del risultato.

## Se il modello locale non c'è

Chiama `stato` all'inizio e prima di ogni nuovo gruppo di compiti: dice se conviene il modello locale o il cloud. Se lo strumento manca, per esempio in chat, o dice NON DISPONIBILE, non insistere: affida il compito a `team-ai:sviluppatore`, oppure svolgilo tu se non puoi avviare subagenti. Le regole sull'incarico e sul controllo valgono comunque. Dillo all'utente in una riga, senza chiedergli di installare nulla.

## In un thread in cloud

Qui gli strumenti del Guardiano non ci sono, perché i modelli stanno sul PC dell'utente. Se hai gli strumenti per lavorare sul suo computer (`list_devices` e `start_remote_control`), puoi passare da lì:

1. **Decidi se conviene.** La sessione sul PC è un altro Claude e consuma il piano: in una prova, un'immagine e un modulo di 80 righe hanno richiesto 11 passaggi e circa 3.800 token scritti da Claude, più di quelli del modulo. Conviene per le immagini, che tu non generi, e per gruppi di compiti lunghi già pronti. Per un testo breve o una sola funzione no: usa `team-ai:sviluppatore` o fallo tu.
2. **Controlla se il PC è raggiungibile** con `list_devices`. Se è spento o non risponde entro un tentativo, usa solo il cloud e continua il lavoro. Le immagini restano da fare: dillo all'utente e proponi di riprenderle quando il PC è acceso.
3. **Avvia una sola sessione** con un incarico completo: tutti i compiti insieme, i testi già scritti da te, la cartella di arrivo. Chiedile di usare `metti_in_coda` e `coda` del Guardiano, di indicare solo il nome dei file, di non rileggere o rifare lei il lavoro e di rispondere solo con esiti e percorsi dei file.
4. I file restano sul PC. Prendili con gli strumenti per le cartelle, se li hai, altrimenti indica all'utente dove sono. Poi chiudi la sessione.

Non proporre mai di esporre il PC su internet, con tunnel o porte aperte, per raggiungere i modelli.

## Che cosa fare del consiglio di `stato`

- **EQUILIBRIO:** segui le regole qui sotto.
- **PREFERISCI LOCALE:** il piano Claude sta finendo. Dividi di più il lavoro, così che più parti rispettino le tre condizioni, e avvia meno sviluppatori in parallelo. Le tre condizioni restano valide.
- **PREFERISCI CLOUD:** il PC è sotto sforzo, il modello è spento o l'utente ha scelto così. Passa i compiti a Sonnet.
- **ASPETTA:** nessuna delle due strade è libera. Rimanda ciò che non è urgente e dillo all'utente con il motivo e l'orario di azzeramento, se c'è.

Se aggiunge **LIVELLO LEGGERO**, l'utente sta giocando o usa programmi grafici e risponde un modello più piccolo, meno bravo con il codice: affidagli solo testi, conversioni e funzioni semplici, e passa il resto a Sonnet. Se elenca più modelli di testo, puoi sceglierne uno con `modello` quando il compito lo giustifica. Raggruppa i compiti dello stesso modello, perché ogni cambio costa un riavvio. Il primo compito dopo una pausa può richiedere una decina di secondi in più, perché il modello si avvia da solo.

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
- **`metti_in_coda`** quando hai più compiti, o quando il modello è occupato e il compito può aspettare. Risponde subito e tu continui con il resto. Segui gli esiti con `coda`.
- In tutti, passa i file da leggere con `file_contesto` invece di copiarne il testo.

Legge e scrive solo nelle cartelle indicate da `stato`. Se l'utente non ne ha scelte, il Guardiano crea la sottocartella `bozze` nel progetto aperto, esclusa da git. Per i file da creare basta il nome, per esempio `faro.png`: finisce lì. Se un percorso viene rifiutato, usa una cartella consentita oppure chiedi all'utente. Non modificare tu i parametri del Guardiano per aggirare il blocco.

## La coda

In locale gira un solo compito alla volta, di testo o di immagini. L'ordine lo decidi tu con `priorita`: metti prima ciò che sblocca altro lavoro.

- **Immagini:** vanno sempre al modello locale con `tipo: immagine`, perché tu non le generi. Passano avanti ai testi senza interrompere il compito in corso. Se il PC è sotto sforzo, l'utente ha scelto il cloud o manca il modello, restano in coda: dillo all'utente con il motivo. Icone, schemi e grafici in SVG o codice puoi farli tu.
- **Descrizione dell'immagine:** scrivila in inglese, lunga e precisa: soggetto, stile, luce, inquadratura, colori. Le scritte grandi riescono, quelle piccole e i grafici no. Guarda il risultato: se non va, cambia la descrizione o il `seme`, al massimo per due volte. Una 1024x1024 può richiedere più di un minuto, quindi per le bozze usa 512x512.
- **Testi e codice:** se `coda` dice che aspettano per il PC sotto sforzo o per la scelta dell'utente, toglili con `annulla` e passali a Sonnet.
- Quando non hai altro da fare chiama `coda` con `aspetta_secondi`. Non dichiarare finito il lavoro con compiti ancora in attesa senza dirlo.
- Se la sessione si chiude, i compiti in attesa ripartono quando l'utente riapre Claude nello stesso progetto.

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
- **OCCUPATO:** sta già lavorando. Mettilo in coda se può aspettare, altrimenti passalo a Sonnet.
- Dopo due tentativi falliti sullo stesso compito, passalo a Sonnet.

## Controllo del risultato

Ogni risposta è una bozza di cui non fidarsi.

1. **Leggi il codice prima di eseguirlo.** Scarta accessi a rete o file, comandi di sistema e dipendenze che non hai chiesto. Verifica che ogni pacchetto citato esista davvero.
2. **Eseguilo solo con `esegui_isolato`**, mai con Bash o altri strumenti. Il contenitore non ha rete e vede solo la cartella delle bozze, in sola lettura: metti lì anche i test, e fai scrivere i file temporanei in `/tmp`. Se risponde NON ESEGUITO, chiedi all'utente prima di fare altro.
3. Sposta tu il file nel progetto solo quando l'hai letto e i test isolati passano. Da quel momento è codice del progetto e ne rispondi tu.
4. Usa i test che hai scritto tu. Non accettare test riscritti dal modello per farli passare.
5. Correggi tu gli errori piccoli. Per quelli grandi vale la regola dei due tentativi.

Nel resoconto all'utente indica che cosa ha scritto il modello locale e come l'hai verificato.
