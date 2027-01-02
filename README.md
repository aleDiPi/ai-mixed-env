# Team AI

Plugin personale per Claude. Divide il lavoro tra un Regista (Opus), sviluppatori (Sonnet) in copie separate del progetto, un modello locale servito da llama.cpp e un revisore. Bozza 0.6.4.

## Che cosa funziona dove

| Dove | Regole del team | Sviluppatori e revisore | Modello locale |
|---|---|---|---|
| Claude Code sul PC | Sì | Sì | Sì, se è acceso |
| Cowork sul PC | Sì | Sì | Sì, se la sessione gira sul PC |
| Thread dei progetti in cloud | Sì | Sì | Solo se il PC è acceso e collegato al progetto, per immagini e gruppi di compiti. Altrimenti passa a Claude |
| Chat | Sì | No, Claude svolge i ruoli da solo | No |

## Il Guardiano

È un programma per Windows scritto in Rust, incluso nel plugin. Oltre al plugin servono solo [llama-server](https://github.com/ggml-org/llama.cpp/releases) e uno o due modelli in formato GGUF.

- **Un compito alla volta**, anche tra sessioni diverse.
- **Arresto automatico** in caso di testo ripetuto, tempo scaduto, silenzio, limite di token o PC sotto sforzo. In questi casi non salva nulla.
- **Scelta tra cloud e locale:** se il PC è sotto sforzo consiglia il cloud, se il piano Claude sta finendo consiglia il locale. Se valgono entrambe, fa aspettare i compiti non urgenti.
- **Tre modalità**, nelle impostazioni della plancia:
  - **Automatico:** ogni compito va a chi è più adatto, con gli spostamenti descritti sopra.
  - **Preferisci locale:** il modello locale ha la priorità e il lavoro viene diviso in parti adatte a lui. Finché è libero, il Guardiano rifiuta gli agenti Sonnet: ciò che il locale non può fare lo fa il Regista. Gli sviluppatori Sonnet tornano disponibili mentre il locale lavora, se il PC è sotto sforzo o se è attivo il livello Leggero. Il revisore resta sempre disponibile.
  - **Solo cloud:** i modelli locali restano spenti, anche per la chat della plancia. Le immagini aspettano in coda.
- **Uso del PC**, un comando a parte nella plancia: decide modello, contesto, quanto il modello resta in memoria e quanto Claude delega.

  | Livello | Modello | Contesto | Si spegne dopo | Che cosa riceve |
  |---|---|---|---|---|
  | **Leggero** | il leggero | 8.192 token | 2 min | testi e codice semplice |
  | **Bilanciato** | il principale | fino a 32.768 | 10 min | i compiti adatti |
  | **Massimo** | il principale | fino a 32.768 | 30 min | di più: Claude divide il lavoro per delegarlo |

  - **Auto** sceglie prima di ogni compito: Leggero con giochi e programmi grafici, Massimo se il piano Claude è oltre soglia, altrimenti Bilanciato.
  - **Personalizzato** usa i tuoi valori ed è quello di partenza. Ci si arriva anche cambiando a mano contesto, risposta massima o spegnimento.
  - Un gioco passa al modello leggero, o al cloud se hai scelto così, anche con un livello fisso. I limiti di temperatura, RAM e carico valgono sempre.
  - Il contesto non supera quello misurato per il modello con la prova dei limiti o, senza prova, quello scelto da te. Con un server avviato da te i livelli non cambiano i limiti.
- **Cartelle:** se non ne scegli, il modello legge tutto il progetto aperto e scrive solo in `bozze`, che il Guardiano crea lì ed esclude da git. Per restringere la lettura indica le cartelle in **Accessi dei modelli**. Rifiuta file nascosti, dischi interi e collegamenti che portano fuori.
- **Nessun accesso a internet:** il Guardiano si collega solo a un modello su questo PC, e il modello riceve e restituisce solo testo.
- **Codice isolato:** i test sul codice scritto dal modello girano in un contenitore Docker senza rete, che vede solo la cartella delle bozze e non può modificarla. Se Docker manca, Claude deve chiederti prima di eseguirlo.

I limiti valgono per il modello locale, non per Claude, che ha i propri permessi.

## I modelli disponibili

Il Guardiano non contiene e non scarica modelli: lavora con quelli che hai già sul PC. L'elenco è nella casella **Modelli** della plancia, dove puoi aggiungerli, cambiarne i limiti e toglierli. Toglierne uno non cancella i suoi file. Se indichi una cartella, il Guardiano cerca i modelli che contiene e propone il tipo di ognuno. Per un modello di immagini cerca, nella sua cartella e in quelle dentro, anche lettore delle descrizioni, decodificatore e visione, e compila la scheda da solo quando ne trova uno solo adatto. Riconosce da solo anche i lettori T5, usati per esempio da Chroma. Passi, aderenza e sequenza non sono scritti nei file: controllali nella pagina del modello.

| Tipo | Programma da indicare | Che cosa compare |
|---|---|---|
| Testo | `llama-server` di llama.cpp | Il pulsante **Chat** e i compiti di testo affidati da Claude |
| Immagini | `sd-cli` di stable-diffusion.cpp | Il pulsante **Crea immagine** e le immagini chieste da Claude |

Ne gira uno alla volta. Il Guardiano lo avvia quando serve, gli applica il suo tetto di RAM (4 GB se non lo cambi) e lo spegne dopo 10 minuti senza lavoro, o quando chiudi l'ultima sessione di Claude e la plancia. I due programmi si indicano in **Modelli**, sotto **Altre opzioni**.

Se arrivi dalla 0.2.0, i modelli già configurati entrano da soli nell'elenco. Alla prima modifica la vecchia configurazione resta in `.guardiano/config-prima-dell-elenco.json`.

Tra i modelli di testo scegli il principale e, se vuoi, uno leggero che occupa meno memoria video. Il Guardiano lo usa mentre giochi o lavori con programmi grafici, e torna al principale dopo 3 minuti. Riconosce questi casi da:

- un programma a schermo intero che usa la scheda video;
- il carico della scheda video dovuto ad altri programmi;
- la memoria video occupata da altri programmi.

Il modello cambia solo tra un compito e l'altro. Se il principale è fermo in memoria quando inizia un gioco, viene spento entro una decina di secondi. In **Quando giochi** puoi scegliere di usare solo il cloud.

Se non indichi i percorsi, il Guardiano usa il server già in ascolto su `127.0.0.1:8091` e non lo avvia né lo ferma. Lo stesso vale per un server che hai acceso tu. Il tetto di RAM vale solo per i modelli avviati dal Guardiano.

La casella **Modelli** mostra i token al secondo durante il lavoro e, a riposo, quelli dell'ultimo compito. Se il nome del file lo dichiara, segnala anche che un modello è uncensored. È solo un'etichetta: non cambia i compiti che riceve.

Per i modelli di immagini la scheda contiene anche lettore delle descrizioni, decodificatore, passi e aderenza alla descrizione. Alcuni, per modificare un'immagine, hanno bisogno anche del file **Visione**, di solito chiamato *mmproj*. Certi modelli rapidi vogliono inoltre una **sequenza dei passi**, che chi li pubblica chiama *sigmas*: scrivi i numeri separati da virgole, oppure il nome che `sd-cli --help` elenca per quel modello. Pochi chiedono anche il file **Tokenizer**, `tokenizer.json`.

Nella scheda puoi aggiungere una o più **LoRA**, file che cambiano lo stile del modello o gli insegnano a modificare le immagini. Per ognuna scegli la forza, quando usarla (sempre, solo per creare, solo per modificare) e l'eventuale parola che la attiva: il Guardiano le scrive da solo nella richiesta. Le LoRA di un modello stanno tutte nella stessa cartella. Una configurazione con tokenizer o LoRA non si legge con le versioni prima della 0.8.0.

### I punteggi

Accanto al nome di un modello di immagini possono comparire cinque barrette per **velocità**, **modifica** e **qualità**. I punteggi stanno nella cartella del modello, in un file con il suo nome: per `disegna-Q8.gguf` è `disegna-Q8.punteggi.json`.

```json
{"velocita": 4, "modifica": 0, "qualita": 5, "prove": []}
```

Ogni punteggio va da 0 a 5. Con `modifica` a 0 il modello non compare tra quelli che modificano, e nelle storie disegna con le sole descrizioni. In `prove` puoi tenere i risultati da cui nascono: il Guardiano non li legge. Il file è facoltativo: se manca, è incompleto o rovinato, le barrette non compaiono e il modello si può provare in tutto. Se lo cambi, ricarica la pagina.

## La coda

In locale gira un solo compito alla volta, di testo o di immagini. Il Regista mette gli altri in coda e ne decide l'ordine. Le immagini passano avanti, perché Claude non le genera, ma non interrompono il compito in corso. Se il PC è sotto sforzo o hai scelto il cloud, la coda aspetta.

Nella sezione **PC** la plancia mostra quanti compiti sono in coda. Con un clic vedi perché aspettano e puoi toglierli. Il testo delle richieste resta sul PC solo finché il compito non finisce, l'esito al massimo un giorno.

**Le bozze restano solo finché servono.** Ciò che scrive il modello locale finisce in `bozze`; Claude sposta nel progetto quello che approva e cancella il resto. `stato` gli ricorda le bozze non ancora unite. I testi che nessuno ha toccato spariscono dopo 7 giorni; quelli modificati, i file messi lì da altri e le immagini no. Se hai scelto tu le cartelle in cui scrivere, lì il Guardiano non cancella nulla. Le copie di lavoro degli sviluppatori vengono tolte dopo l'unione. Claude Code tiene però un proprio registro delle sessioni, che il Guardiano non tocca.

## Uso diretto, senza Claude

Nella sezione **Prova** della plancia compaiono i pulsanti per i modelli che hai:

- **Chat:** scegli il modello e scrivi. La conversazione resta solo nella pagina e sparisce quando la chiudi.
- **Crea immagine:** scrivi la descrizione e scegli formato e risoluzione, fino a 1536x1536 o 2048x1152. Oltre la misura normale servono diversi minuti. Se scrivi in italiano, **Traduci in inglese** passa il testo al modello locale, che si carica già mentre scrivi: controlla la traduzione prima di creare, oppure torna all'originale. Le immagini non usano token: in **Token usati** trovi quante ne hai create e il tempo impiegato. L'immagine resta in memoria: premi **Scarica** per salvarla. Con un clic la ingrandisci, anche mentre il modello la sta modificando. Sparisce quando ne crei un'altra e quando chiudi o ricarichi la pagina. Con **Modifica questa immagine** parti da quella che vedi e scrivi solo che cosa cambiare, se il modello lo sa fare. Con **Doppio passaggio** un secondo modello modifica subito l'immagine creata dal primo: scrivi che cosa cambiare, oppure lascia vuoto per usare la stessa descrizione. Alla fine vedi entrambe le immagini e, se il secondo non riesce, resta la prima. Quelle create prima della versione 0.5.4 restano in `.guardiano/immagini`, nella tua cartella utente.
- **Confronta modelli:** compare se hai almeno due modelli di immagini. Scrivi una descrizione e scegli i due modelli: la disegnano uno dopo l'altro, con lo stesso seme. Con **Modifica un'immagine** scegli una foto dal PC, oppure l'ultima creata, e scrivi che cosa cambiare: entrambi partono da quella. Si sceglie solo tra i modelli che sanno modificare. Dopo un confronto, con **Modifica queste due** ogni modello modifica invece l'immagine creata da lui. La foto viene ridotta nella pagina a un massimo di 1024x1024 pixel e non lascia il PC. Alla fine vedi le immagini affiancate e una tabella con tempo totale e per passo, RAM, memoria video, carico, consumo e temperature. Ogni modello usa i passi e la guida della sua scheda. I dati della scheda video ci sono solo con le schede AMD e contano anche gli altri programmi aperti. Se un modello non riesce, l'altra immagine resta. Nulla viene salvato finché non premi **Scarica**.
- **Crea storia:** scrivi un'idea, anche in italiano, e quante immagini vuoi, da 3 a 20. Se hai più modelli puoi scegliere quale scrive la storia e quale la disegna; quello dei disegni si può cambiare anche prima di **Riprendi** e **Rifai scena**. Il modello di testo la arricchisce, la divide in scene con i tempi di un fumetto e le descrive in inglese. A quel punto si ferma: puoi leggere la storia e modificare titolo, stile, personaggi, frasi, disegni e tempi. Con **Crea immagini** le scene vengono disegnate una alla volta, ognuna guardando una delle precedenti perché i personaggi restino gli stessi. Serve circa un minuto a immagine con una scheda da 16 GB. Il carosello le mostra appena sono pronte: puoi tornare indietro, ingrandirle, riprodurre la storia e vederla a schermo intero. **Ferma** interrompe, **Riprendi** crea quelle che mancano. **Rifai scena** ridisegna solo la scena che stai guardando, oppure la corregge se scrivi che cosa cambiare; le altre restano uguali. Testo e immagini restano in memoria: se la RAM scarseggia spariscono le più vecchie, e tutto sparisce quando chiudi o ricarichi la pagina. Con **Scarica storia** ottieni un solo file, che si apre con il browser. `sd-cli` lavora con file, quindi durante la creazione ne esistono alcuni provvisori, cancellati subito dopo.

In fondo a **Crea storia** e a **Crea immagine** trovi le istruzioni date al modello che scrive la sceneggiatura e a quello che traduce. Puoi cambiarle, salvarle e ripristinarle. A ogni nuova versione del Guardiano tornano quelle predefinite, quindi copia altrove quelle che vuoi tenere. Due regole della sceneggiatura restano sempre in fondo. Chat e immagini non hanno istruzioni: il tuo testo arriva al modello così com'è, con l'aggiunta delle LoRA se la scheda ne ha.

Sotto ogni immagine, anche nei confronti e nelle storie, **Prompt inviato** mostra il testo esatto ricevuto dal modello. Come il resto, non viene salvato.

Valgono gli stessi limiti dei compiti di Claude. Se il modello è occupato aspetti la fine del compito in corso, poi passi davanti alla coda. Con **Solo cloud** i modelli locali restano spenti anche per te. Il diario registra solo ora, durata ed esito.

Per aprire il Guardiano senza Claude, premi **Aggiungi** alla voce **Guardiano nel menu Start**, nella casella **Modelli**, sotto **Altre opzioni**. Se nessuna sessione di Claude è aperta, il modello si spegne quando chiudi la pagina.

## Immagini

Serve `sd-cli` di [stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp/releases). Se il modello è diviso in più file, nella sua scheda indica anche text encoder e vae. Provato con FLUX 3 klein: controlla la licenza di ogni modello prima di un uso commerciale.

Per ogni immagine il Guardiano spegne il modello di testo, crea il file `.png` in una cartella consentita e libera la memoria video. Il modello di testo riparte al compito successivo. Con un gioco aperto le immagini aspettano, anche se i testi passano al modello leggero. La descrizione non viene salvata dentro l'immagine.

## Token usati

Nella sezione **PC** la plancia mostra i token scritti oggi da Claude e dai modelli locali. Con un clic si aprono i conteggi di oggi, degli ultimi 7 giorni e totali, divisi tra letti, presi dalla cache e scritti.

- **Claude:** il Guardiano legge i registri che Claude Code salva sul PC in `~/.claude/projects`, subagenti compresi. Ne estrae solo identificativo, data e consumo di ogni risposta, e non salva il testo delle conversazioni. Il formato dei registri non è documentato e potrebbe cambiare. Restano fuori le chat sul web, i thread in cloud e gli altri computer.
- **Modelli locali:** contano i compiti affidati da Claude e la chat della plancia, non la prova dei limiti. Se un compito viene fermato a metà conta solo i token scritti.

Claude Code cancella i registri vecchi, ma quelli già contati restano nel totale. I token locali non sono token di Claude risparmiati: i modelli contano e lavorano in modo diverso.

## Trovare i limiti di un modello

In **RAM libera** scegli quale modello provare. La prova parte solo da lì, o con `guardiano.exe taratura` seguito dal nome del modello, e dura alcuni minuti:

1. abbassa il tetto di RAM da 10 a 2 GB e si ferma quando il modello rallenta di oltre il 5% o legge più di 500 MB dall'SSD ogni 1000 token;
2. con il tetto trovato prova contesti da 16384 e 32768 token, finché la memoria video basta e la lettura del testo resta sotto il silenzio massimo.

Non parte se il PC è in uso intenso, si ferma se la scheda video scalda troppo e puoi interromperla. I risultati restano salvati per modello e diventano i valori consigliati, contesto compreso: si applicano solo se li confermi. Il contesto vale per tutti i modelli di testo e il consiglio viene da quello principale: se il leggero ha meno memoria o è più lento, prova anche lui. Le letture contano tutti i programmi che usano lo stesso disco. Con molta RAM libera Windows tiene una copia del modello in memoria e nasconde le letture: per un valore prudente ripeti la prova con i tuoi programmi aperti, oppure resta su 4 GB.

## Modelli per ruolo

La casella **Team** della plancia permette di fissare il modello di ogni ruolo. Con **Automatico** decide il Regista.

| Ruolo | Che cosa fa la scelta |
| --- | --- |
| Sviluppatori e revisore | Viene applicata a ogni avvio dell'agente, anche se il Regista ne chiede un altro. |
| Modello locale per i testi | Con Automatico il Regista può scegliere tra quelli dell'elenco. Se ne fissi uno vale quello, tranne mentre giochi. |
| Regista | È un promemoria: usa il modello della sessione, che si cambia con `/model`. |
| Immagini | Vanno sempre al modello locale, se è installato: Claude non le genera. |

## Togliere internet al programma dei modelli di testo

Il Guardiano può aggiungere al firewall di Windows una regola che blocca `llama-server.exe`, in entrata e in uscita. Il collegamento con Claude resta attivo, perché avviene dentro il PC.

Nella plancia apri **Accessi dei modelli** e scegli Aggiungi. Windows chiede la conferma di amministratore ogni volta che aggiungi o togli la regola. Se il programma cambia cartella, la plancia segnala che la regola va aggiornata. Dal terminale puoi usare `guardiano.exe firewall`, `firewall aggiungi` e `firewall togli`.

## Icona e plancia

Quando Claude usa il plugin compare un cavaliere dietro uno scudo vicino all'orologio. Lo scudo cambia segno e colore: spunta verde per tutto bene, casa blu se preferisce il locale, nuvola arancione se preferisce il cloud, pausa grigia se aspetta, punto esclamativo rosso se un modello locale è stato fermato da poco. Sparisce quando chiudi l'ultima sessione. Windows può metterlo tra le icone nascoste: trascinalo fuori per vederlo sempre.

Fai clic sullo scudo per aprire la plancia, una pagina nel browser con lo stato attuale e tutti i parametri. Puoi anche chiedere a Claude "apri la plancia" o fare doppio clic su `guardiano.exe`. Ha tre sezioni: **Prova** per usare i modelli, **PC** per temperatura, memoria, carico e piano, **Impostazioni** per tutto il resto, modelli compresi. È raggiungibile solo dal tuo PC, se non accendi la rete locale, e solo con la chiave contenuta nel link, che cambia a ogni avvio. Quando chiudi la pagina si spegne e libera la memoria: resta solo lo scudo.

Ogni casella mostra un valore; aprendola si cambiano i suoi limiti, con conferma e annullamento. Sotto ogni parametro c'è il valore consigliato, calcolato una volta all'avvio della plancia: dalla RAM e dalla VRAM del PC, dal contesto misurato o da quello del modello attivo e dalla velocità dei compiti già riusciti. Dove non c'è una base per calcolarlo, è il valore predefinito e la plancia lo dice. Facendo clic sul valore consigliato lo inserisci, poi confermi.

I parametri si salvano in `.guardiano/config.json`, nella tua cartella utente, e valgono per tutti i progetti. Una modifica alle soglie dell'hardware vale anche per il compito in corso.

Da qui scegli anche se Claude unisce da solo le pull request pronte (predefinito) o se ti chiede prima.

## Dal telefono o da un altro computer di casa

A ogni avvio il Guardiano risponde solo a questo PC. Per usarlo da un altro dispositivo:

1. in **Impostazioni** apri **Rete locale** e premi **Accendi**. La prima volta Windows chiede la conferma di amministratore per una regola del firewall: fa entrare solo i dispositivi della rete di casa, solo verso questo programma e la porta 47811;
2. premi **Crea un link usa e getta**, poi inquadra il codice QR o manda il link. Vale una volta sola e per 10 minuti. Per un altro dispositivo creane un altro.

Dal dispositivo puoi fare tutto: chat, immagini, confronto, storie, controllo del PC e impostazioni. Restano al PC solo la scelta dei programmi `llama-server` e `sd-cli`, i percorsi su altri computer e gli inviti, perché con quelli chi ha il link potrebbe eseguire programmi sul PC. Ultima immagine, confronto e storia sono in comune tra i dispositivi collegati: uno nuovo prende il posto del precedente. La chat la vede solo chi l'ha scritta.

Sul dispositivo non resta nulla di ciò che crei, a meno che tu prema **Scarica**: il browser tiene solo la chiave di accesso, finché la scheda è aperta. Sul PC tutto resta in memoria e sparisce quando il Guardiano si chiude.

Puoi scollegare un dispositivo o spegnere l'accesso quando vuoi. Se chiudi la plancia sul PC, l'accesso resta acceso finché un dispositivo lo usa e si spegne dopo mezz'ora di silenzio.

Quando apri o installi una versione nuova, quella in funzione le cede l'accesso e i dispositivi collegati: basta aggiornare la pagina, senza un link nuovo. Se il programma nuovo è in un'altra cartella, come dopo un aggiornamento di Claude Code, Windows vuole una nuova conferma: apri la plancia sul PC e in **Rete locale** premi **Passa a questa plancia**.

Il collegamento non è cifrato: chi controlla la rete potrebbe leggerlo. Usalo solo in una rete di cui ti fidi e non aprire mai la porta 47811 sul router. Per Windows la rete deve essere **privata**.

Per togliere la regola, da PowerShell come amministratore: `Remove-NetFirewallRule -DisplayName 'Guardiano: plancia dalla rete locale'`.

## Aggiornamenti

Il Guardiano non si collega a internet, quindi gli aggiornamenti li scarica Claude Code. Per i plugin come questo la funzione è spenta: per accenderla scrivi in `~/.claude/settings.json`, senza togliere ciò che c'è già,

```json
{
  "extraKnownMarketplaces": {
    "ai-mixed-env": {
      "source": { "source": "github", "repo": "aleDiPi/ai-mixed-env" },
      "autoUpdate": true
    }
  },
  "env": { "FORCE_AUTOUPDATE_PLUGINS": "1" }
}
```

poi chiudi e riapri Claude. La riga `env` serve nell'app desktop, che altrimenti blocca gli aggiornamenti automatici di Claude Code.

Con `autoUpdate` acceso, ogni 6 ore anche il Guardiano chiede a Claude Code di aggiornare questo plugin, con il comando `claude plugin update`. Lo fa finché è aperta una sessione o la plancia, e riprova dopo mezz'ora se non riesce. Senza `autoUpdate` non chiede nulla da solo, ma puoi usare **Aggiorna ora**: si trova nella plancia, con un clic sulla versione.

La versione nuova vale dalla sessione successiva, o subito con `/reload-plugins`: da quel momento anche l'icona vecchia lascia il posto alla nuova. Accanto al titolo la plancia mostra la versione in uso e avvisa se ce n'è una più recente; con un clic vedi anche quella installata e quella pubblicata.

## Consumo del piano Claude

Le percentuali di 5 ore e settimana arrivano da sole. Finché c'è una sessione di Claude aperta, o la plancia, il Guardiano chiede il consumo a Claude Code ogni 10 minuti con il comando `/usage`, che non usa token. Vale anche se usi Claude Code dall'app. Il Guardiano non legge le tue credenziali: risponde Claude Code, con il suo accesso.

L'intervallo si cambia nella casella **Piano Claude, 5 ore**, sotto Altre opzioni; 0 smette di chiedere. Se Claude Code non è installato o non risponde, la casella dice perché e puoi scrivere il valore a mano.

Nel terminale puoi anche usare `guardiano.exe barra` come barra di stato di Claude Code: mostra le stesse percentuali e le aggiorna a ogni risposta.

Senza questi dati il Guardiano decide solo in base all'hardware. Quando la finestra di 5 ore o la settimana si azzera, il dato vecchio viene ignorato.

## Che cosa non fa

- Non legge la temperatura della CPU: su Windows servirebbe un driver con permessi di amministratore. Controlla temperatura della GPU, carico, VRAM e RAM.
- Legge temperatura, carico e VRAM solo delle schede AMD.
- Non misura la memoria video dei singoli programmi: sottrae dal totale quella occupata dal modello al suo avvio.
- Un loop che riformula ogni volta con parole diverse può sfuggire. In quel caso lo fermano i limiti di token e di tempo.
- Una tabella di dati tutti uguali può essere scambiata per un loop.
- Il modello non può collegarsi a internet da solo, ma il codice che scrive, una volta spostato nel progetto, ha gli stessi permessi del resto del progetto. La regola di eseguirlo prima solo isolato è un'istruzione per Claude, non un blocco del sistema.
- L'eseguibile non è firmato: Windows può mostrare un avviso al primo avvio.
