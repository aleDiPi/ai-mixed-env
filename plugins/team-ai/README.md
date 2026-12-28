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

È un programma per Windows scritto in Rust, incluso nel plugin. Non serve installare altro, a parte llama-server in ascolto su `127.0.0.1:8080`.

- **Un compito alla volta**, anche tra sessioni diverse.
- **Arresto automatico** in caso di testo ripetuto, tempo scaduto, silenzio, limite di token o PC sotto sforzo. In questi casi non salva nulla.
- **Scelta tra cloud e locale:** se il PC è sotto sforzo consiglia il cloud, se il piano Claude sta finendo consiglia il locale. Se valgono entrambe, fa aspettare i compiti non urgenti.
- **Cartelle:** se non ne scegli, crea `bozze` nel progetto aperto e la esclude da git. Rifiuta file nascosti, dischi interi e collegamenti che portano fuori.
- **Nessun accesso a internet:** si collega solo a un modello su questo PC.

I limiti valgono per il modello locale, non per Claude, che ha i propri permessi.

## La plancia

Chiedi a Claude "apri la plancia", oppure fai doppio clic su `guardiano.exe`. Si apre una pagina nel browser con lo stato attuale e tutti i parametri. È raggiungibile solo dal tuo PC e solo con la chiave contenuta nel link, che cambia a ogni avvio. Si spegne da sola dieci minuti dopo che hai chiuso la pagina.

Sotto ogni valore c'è quello consigliato, calcolato una volta all'avvio della plancia: dalla RAM e dalla VRAM del PC, dal contesto del modello attivo e dalla velocità dei compiti già riusciti. Dove non c'è una base per calcolarlo, è il valore predefinito e la plancia lo dice. Il pulsante "Usa consigliati" cambia solo i numeri, e solo dopo che salvi.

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
- Non avvia llama-server e non limita la sua RAM: controlla solo quella libera.
- Un loop che riformula ogni volta con parole diverse può sfuggire. In quel caso lo fermano i limiti di token e di tempo.
- Una tabella di dati tutti uguali può essere scambiata per un loop.
- L'eseguibile non è firmato: Windows può mostrare un avviso al primo avvio.
