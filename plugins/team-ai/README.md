# Team AI

Plugin personale per Claude. Divide il lavoro tra un Regista (Opus), sviluppatori (Sonnet) in copie separate del progetto, un modello locale servito da llama.cpp e un revisore. Bozza 0.2.0.

## Che cosa funziona dove

| Dove | Regole del team | Sviluppatori e revisore | Modello locale |
|---|---|---|---|
| Claude Code sul PC | Sì | Sì | Sì, se è acceso |
| Cowork sul PC | Sì | Sì | Sì, se la sessione gira sul PC |
| Thread dei progetti in cloud | Sì | Sì | No, passa a Sonnet |
| Chat | Sì | No, Claude svolge i ruoli da solo | No |

## Il Guardiano

È un programma per Windows scritto in Rust, incluso nel plugin. Oltre al plugin servono solo [llama-server](https://github.com/ggml-org/llama.cpp/releases) e uno o due modelli in formato GGUF.

- **Un compito alla volta**, anche tra sessioni diverse.
- **Arresto automatico** in caso di testo ripetuto, tempo scaduto, silenzio, limite di token o PC sotto sforzo. In questi casi non salva nulla.
- **Scelta tra cloud e locale:** se il PC è sotto sforzo consiglia il cloud, se il piano Claude sta finendo consiglia il locale. Se valgono entrambe, fa aspettare i compiti non urgenti.
- **Cartelle:** se non ne scegli, crea `bozze` nel progetto aperto e la esclude da git. Rifiuta file nascosti, dischi interi e collegamenti che portano fuori.
- **Nessun accesso a internet:** il Guardiano si collega solo a un modello su questo PC, e il modello riceve e restituisce solo testo.
- **Codice isolato:** i test sul codice scritto dal modello girano in un contenitore Docker senza rete, che vede solo la cartella delle bozze e non può modificarla. Se Docker manca, Claude deve chiederti prima di eseguirlo.

I limiti valgono per il modello locale, non per Claude, che ha i propri permessi.

## Modello principale e modello leggero

Nella plancia apri **Qwen** e indica il percorso di `llama-server.exe` e del modello principale. Da quel momento il Guardiano avvia il modello al primo compito, gli applica un tetto di RAM (4 GB se non lo cambi, uno per ogni modello) e lo spegne dopo 10 minuti senza lavoro o quando chiudi l'ultima sessione di Claude.

Puoi indicare anche un modello leggero, che occupa meno memoria video. Il Guardiano lo usa mentre giochi o lavori con programmi grafici, e torna al principale dopo 3 minuti. Riconosce questi casi da:

- un programma a schermo intero che usa la scheda video;
- il carico della scheda video dovuto ad altri programmi;
- la memoria video occupata da altri programmi.

Il modello cambia solo tra un compito e l'altro. Se il principale è fermo in memoria quando inizia un gioco, viene spento entro una decina di secondi. In **Quando giochi** puoi scegliere di usare solo il cloud.

Se non indichi i percorsi, il Guardiano usa il server già in ascolto su `127.0.0.1:8091` e non lo avvia né lo ferma. Lo stesso vale per un server che hai acceso tu. Il tetto di RAM vale solo per i modelli avviati dal Guardiano.

La casella **Qwen** mostra i token al secondo durante il lavoro e, a riposo, quelli dell'ultimo compito. Se il nome del file lo dichiara, segnala anche che il modello è uncensored. È solo un'etichetta: non cambia i compiti che riceve.

## La coda

In locale gira un solo compito alla volta, di testo o di immagini. Il Regista mette gli altri in coda e ne decide l'ordine. Le immagini passano avanti, perché Claude non le genera, ma non interrompono il compito in corso. Se il PC è sotto sforzo o hai scelto il cloud, la coda aspetta.

In alto a destra la plancia mostra quanti compiti sono in coda. Con un clic vedi perché aspettano e puoi toglierli. Il testo delle richieste resta sul PC solo finché il compito non finisce.

## Uso diretto, senza Claude

In alto nella plancia ci sono due pulsanti:

- **Chatta con Qwen:** scegli il modello e scrivi. La conversazione resta solo nella pagina e sparisce quando la chiudi.
- **Crea immagine:** scrivi la descrizione e scegli il formato. L'immagine appare nella pagina e resta in `.guardiano/immagini`, nella tua cartella utente.

Valgono gli stessi limiti dei compiti di Claude. Se il modello è occupato aspetti la fine del compito in corso, poi passi davanti alla coda. Con **Sempre cloud** Qwen resta spento anche per te. Il diario registra solo ora, durata ed esito.

Per aprire il Guardiano senza Claude, premi **Aggiungi** alla voce **Guardiano nel menu Start**, nella casella **Qwen**. Se nessuna sessione di Claude è aperta, Qwen si spegne quando chiudi la pagina.

## Immagini

Servono `sd-cli` di [stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp/releases) e tre file: modello, text encoder e vae. I percorsi si indicano nella casella **Qwen**, alla voce **Immagini**. Provato con FLUX 3 klein: controlla la sua licenza prima di un uso commerciale.

Per ogni immagine il Guardiano spegne Qwen, crea il file `.png` in una cartella consentita e libera la memoria video. Qwen riparte al compito successivo. Con un gioco aperto le immagini aspettano, anche se i testi passano al modello leggero. La descrizione non viene salvata dentro l'immagine.

## Token usati

In alto la plancia mostra i token scritti oggi da Claude e da Qwen. Con un clic si aprono i conteggi di oggi, degli ultimi 7 giorni e totali, divisi tra letti, presi dalla cache e scritti.

- **Claude:** il Guardiano legge i registri che Claude Code salva sul PC in `~/.claude/projects`, subagenti compresi. Ne estrae solo identificativo, data e consumo di ogni risposta, e non salva il testo delle conversazioni. Il formato dei registri non è documentato e potrebbe cambiare. Restano fuori le chat sul web, i thread in cloud e gli altri computer.
- **Qwen:** conta i compiti affidati da Claude, non la prova dei limiti. Se un compito viene fermato a metà conta solo i token scritti.

Claude Code cancella i registri vecchi, ma quelli già contati restano nel totale. I token di Qwen non sono token di Claude risparmiati: i due modelli contano e lavorano in modo diverso.

## Trovare i limiti di un modello

In **RAM libera** scegli quale modello provare. La prova parte solo da lì, o con `guardiano.exe taratura normale`, e dura alcuni minuti:

1. abbassa il tetto di RAM da 10 a 2 GB e si ferma quando il modello rallenta di oltre il 5% o legge più di 500 MB dall'SSD ogni 1000 token;
2. con il tetto trovato prova contesti da 16384 e 32768 token, finché la memoria video basta e la lettura del testo resta sotto il silenzio massimo.

Non parte se il PC è in uso intenso, si ferma se la scheda video scalda troppo e puoi interromperla. I risultati restano salvati per modello e diventano i valori consigliati: si applicano solo se li confermi. Le letture contano tutti i programmi che usano lo stesso disco. Con molta RAM libera Windows tiene una copia del modello in memoria e nasconde le letture: per un valore prudente ripeti la prova con i tuoi programmi aperti, oppure resta su 4 GB.

## Modelli per ruolo

La casella **Team** della plancia permette di fissare il modello di ogni ruolo. Con **Automatico** decide il Regista.

| Ruolo | Che cosa fa la scelta |
| --- | --- |
| Sviluppatori e revisore | Viene applicata a ogni avvio dell'agente, anche se il Regista ne chiede un altro. |
| Modello locale | Può restare sempre sul leggero. |
| Regista | È un promemoria: usa il modello della sessione, che si cambia con `/model`. |
| Immagini | Vanno sempre al modello locale, se è installato: Claude non le genera. |

## Togliere internet al programma di Qwen

Il Guardiano può aggiungere al firewall di Windows una regola che blocca `llama-server.exe`, in entrata e in uscita. Il collegamento con Claude resta attivo, perché avviene dentro il PC.

Nella plancia apri **Accessi di Qwen** e scegli Aggiungi. Windows chiede la conferma di amministratore ogni volta che aggiungi o togli la regola. Se il programma cambia cartella, la plancia segnala che la regola va aggiornata. Dal terminale puoi usare `guardiano.exe firewall`, `firewall aggiungi` e `firewall togli`.

## Icona e plancia

Quando Claude usa il plugin compare uno scudo vicino all'orologio, che cambia segno e colore: spunta verde per tutto bene, casa blu se preferisce il locale, nuvola arancione se preferisce il cloud, pausa grigia se aspetta, punto esclamativo rosso se Qwen è stato fermato da poco. Sparisce quando chiudi l'ultima sessione. Windows può metterlo tra le icone nascoste: trascinalo fuori per vederlo sempre.

Fai clic sullo scudo per aprire la plancia, una pagina nel browser con lo stato attuale e tutti i parametri. Puoi anche chiedere a Claude "apri la plancia" o fare doppio clic su `guardiano.exe`. È raggiungibile solo dal tuo PC e solo con la chiave contenuta nel link, che cambia a ogni avvio. Quando chiudi la pagina si spegne e libera la memoria: resta solo lo scudo.

Ogni casella mostra un valore; aprendola si cambiano i suoi limiti, con conferma e annullamento. Sotto ogni parametro c'è il valore consigliato, calcolato una volta all'avvio della plancia: dalla RAM e dalla VRAM del PC, dal contesto del modello attivo e dalla velocità dei compiti già riusciti. Dove non c'è una base per calcolarlo, è il valore predefinito e la plancia lo dice. Facendo clic sul valore consigliato lo inserisci, poi confermi.

I parametri si salvano in `.guardiano/config.json`, nella tua cartella utente, e valgono per tutti i progetti. Una modifica alle soglie dell'hardware vale anche per il compito in corso.

Da qui scegli anche se Claude unisce da solo le pull request pronte (predefinito) o se ti chiede prima.

## Consumo del piano Claude

Claude comunica le percentuali usate solo alla barra di stato di Claude Code nel terminale. Hai due possibilità:

- **Automatica:** aggiungi questo a `.claude/settings.json` nella tua cartella utente, con il percorso di una copia di `guardiano.exe` e le barre normali:

  ```json
  { "statusLine": { "type": "command", "command": "C:/percorso/guardiano.exe barra" } }
  ```

- **A mano:** copia nella plancia le percentuali che vedi in Claude.

Senza questi dati il Guardiano decide solo in base all'hardware. Quando la finestra di 5 ore o la settimana si azzera, il dato vecchio viene ignorato.

## Che cosa non fa

- Non legge la temperatura della CPU: su Windows servirebbe un driver con permessi di amministratore. Controlla temperatura della GPU, carico, VRAM e RAM.
- Legge temperatura, carico e VRAM solo delle schede AMD.
- Non misura la memoria video dei singoli programmi: sottrae dal totale quella occupata dal modello al suo avvio.
- Un loop che riformula ogni volta con parole diverse può sfuggire. In quel caso lo fermano i limiti di token e di tempo.
- Una tabella di dati tutti uguali può essere scambiata per un loop.
- Il modello non può collegarsi a internet da solo, ma il codice che scrive, una volta spostato nel progetto, ha gli stessi permessi del resto del progetto. La regola di eseguirlo prima solo isolato è un'istruzione per Claude, non un blocco del sistema.
- L'eseguibile non è firmato: Windows può mostrare un avviso al primo avvio.
