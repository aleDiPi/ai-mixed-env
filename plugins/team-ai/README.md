# Team AI

Plugin personale per Claude. Divide il lavoro tra un Regista (Opus), sviluppatori (Sonnet) in copie separate del progetto, un modello locale servito da llama.cpp e un revisore. Bozza 0.1.0.

## Che cosa funziona dove

| Dove | Regole del team | Sviluppatori e revisore | Modello locale |
|---|---|---|---|
| Claude Code sul PC | Sì | Sì | Sì, se configurato |
| Cowork sul PC | Sì | Sì | Sì, se configurato e la sessione gira sul PC |
| Thread dei progetti in cloud | Sì | Sì | No, passa a Sonnet |
| Chat | Sì | No, Claude svolge i ruoli da solo | No |

## Configurare il modello locale

Serve Node.js 18 o successivo e llama-server in ascolto sul PC.

1. Copia `modello-locale.esempio.json` nella tua cartella utente con il nome `.modello-locale.json`.
2. Scegli le cartelle in cui il modello può scrivere e da cui può leggere. Le barre vanno raddoppiate, come nell'esempio. Le cartelle devono già esistere.
3. Apri una nuova sessione di Claude.

Finché il file manca, il modello locale resta disattivato e il resto del plugin funziona.

## Che cosa garantisce il programma

- Un compito alla volta, anche tra sessioni diverse.
- Arresto automatico in caso di testo ripetuto, tempo scaduto, silenzio o limite di token. In questi casi non salva nulla.
- Lettura e scrittura solo nelle cartelle scelte. Esclude file nascosti, interi dischi e collegamenti che portano fuori.
- Collegamento solo a un modello su questo PC.

Il limite vale per il modello locale, non per Claude, che ha i propri permessi. Un loop che riformula ogni volta con parole diverse può sfuggire: in quel caso lo fermano i limiti di token e di tempo.
