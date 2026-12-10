# Guida d'uso: Attività

Questo fork di opcode aggiunge un livello tra il progetto e le sessioni di Claude Code: **Progetto → Attività → Sessioni**. Un'attività è un filone di lavoro (una feature, un bug, un'indagine) che raccoglie le sessioni che lo riguardano, con uno stato e un riepilogo scritto automaticamente.

## Avvio

```powershell
bun run build
```

```powershell
bun run tauri dev -- --bin opcode
```

L'app usa il frontend compilato in `dist/`: dopo ogni modifica al frontend rifai `bun run build` e riavvia l'app.

## La board del progetto

Apri un progetto dalla lista. In alto c'è l'interruttore **Attività / Sessioni**:

- **Attività** (predefinita): la board a colonne.
- **Sessioni**: la lista originale di opcode.

La scelta viene ricordata.

La board ha cinque colonne:

| Colonna | Contenuto |
|---|---|
| Non assegnate | Sessioni che non appartengono ancora a un'attività, dalla più recente (30 alla volta, poi "Mostra altre") |
| Da fare | Attività con stato `todo` |
| In corso | `in_progress` |
| In attesa | `waiting` |
| Chiuse | `done` |

Cliccando una sessione non assegnata la apri nella chat, come nella lista originale.

## Creare un'attività

Premi **+** nell'intestazione di **Da fare**, scrivi il titolo e premi Invio. L'attività nasce nello stato "Da fare".

## Assegnare le sessioni

Su ogni sessione c'è il pulsante con l'icona della **cartella con freccia**, che apre il menu di assegnazione:

- **Assegna a** → scegli l'attività.
- Per una sessione già assegnata: **Sposta in** un'altra attività oppure **Togli dall'attività** (torna tra le non assegnate).

Il trascinamento non è disponibile: su Windows è bloccato dal drop dei file nella chat.

Ci sono due modi per assegnare più in fretta, descritti sotto: le proposte per branch git e "Suggerisci attività".

## Il dettaglio di un'attività

Clicca la card di un'attività. Nel dettaglio puoi:

- **Rinominarla** con la matita accanto al titolo.
- **Cambiare stato** con il menu "Stato". La card si sposta nella colonna giusta.
- Leggere il **riepilogo** completo: obiettivo, fatto, da fare, file toccati, stato suggerito.
- Vedere le **sessioni** dell'attività, spostarle e **riprenderle** con "Riprendi".
- Avviare una **nuova sessione** con il contesto dell'attività (vedi sotto).
- **Eliminare** l'attività: serve un secondo clic di conferma. Le sessioni non vengono toccate, tornano solo tra le non assegnate.

## Riepiloghi automatici

Quando apri un progetto parte una coda in background che riassume le sessioni con `claude -p` (modello haiku, pochi decimi di centesimo a sessione):

1. Riassume ogni sessione nuova o cambiata. Una sessione già riassunta viene rifatta solo se il suo file JSONL è stato modificato.
2. Poi aggiorna il riepilogo di ogni attività unendo quelli delle sue sessioni. Se nulla è cambiato, non richiama Claude.

In alto a destra vedi l'avanzamento ("Riepiloghi sessioni n/N"), con **Ferma** e **Riprendi**. Se qualche riepilogo non riesce compare "N non riusciti"; verranno ritentati alla prossima apertura.

Dopo che assegni o sposti sessioni, il riepilogo delle attività coinvolte si aggiorna da solo dopo qualche secondo.

La UI resta utilizzabile mentre la coda lavora.

## Stato suggerito

Ogni riepilogo contiene uno **stato suggerito** da Claude. Quando è diverso dallo stato attuale, sulla card compare un badge tratteggiato con ✦. Nel dettaglio puoi premere **Applica** per adottarlo. Lo stato non cambia mai da solo.

## Proposte per branch git

Se una sessione non assegnata è sullo stesso branch git di una sessione già in un'attività, sulla sua card compare la proposta: **✓** assegna, **✕** scarta (la proposta scartata non ricompare). **Accetta N**, nell'intestazione di "Non assegnate", accetta tutte le proposte che hanno una sola attività candidata.

I branch generici (`HEAD`, `main`, `master`, `develop`, `dev`) vengono ignorati. Claude Code registra il branch della cartella da cui avvii la sessione: se avvii Claude da una cartella che non è un repo git (per esempio la radice di `parco-mezzi`), il branch è `HEAD` e non ci sono proposte.

## Suggerisci attività

Premi **✦** nell'intestazione di "Non assegnate". Claude legge i riepiloghi delle sessioni non assegnate (al massimo le 150 più recenti) e le attività esistenti, e propone per ognuna un'attività esistente oppure una nuova, raggruppando le sessioni dello stesso filone.

Si apre un dialog con le proposte raggruppate per destinazione:

- Le attività esistenti sono marcate "esistente", quelle da creare "nuova".
- Tutte le caselle partono selezionate: togli quelle che non vuoi, per singola sessione o per gruppo.
- **Applica** crea le attività nuove e assegna le sessioni. **Annulla** non cambia nulla.

Le sessioni ancora senza riepilogo non vengono considerate: aspetta che la coda abbia finito.

## Nuova sessione da un'attività

Nel dettaglio di un'attività premi **Nuova sessione**, scrivi cosa vuoi fare e premi **Avvia** (o Ctrl+Invio).

La scheda passa alla chat del progetto e invia subito un primo prompt con:

- titolo dell'attività;
- riepilogo: obiettivo, fatto, da fare, file toccati;
- la tua richiesta. Se la lasci vuota, Claude verifica lo stato del codice e propone il prossimo passo prima di modificare qualcosa.

La nuova sessione viene collegata all'attività in automatico. Se nello stesso momento parte un'altra sessione nello stesso progetto, potrebbe essere collegata quella: in quel caso spostala dal menu di assegnazione.

## Dove stanno i dati

- Attività, assegnazioni e riepiloghi sono in `agents.db`, nella cartella dati dell'app (tabelle `activities` e `session_meta`).
- I file JSONL di Claude Code in `~/.claude/projects/` vengono solo letti, mai modificati.
- Le preferenze di interfaccia (vista scelta, proposte scartate) sono nel `localStorage` dell'app.

## Limiti noti

- La modalità web (`web_server.rs`) non ha le funzioni delle attività.
- Le proposte per branch funzionano solo per le sessioni avviate dentro un repo git.
- I riepiloghi sono generati da un modello piccolo: possono essere imprecisi, controllali prima di fidarti dello stato suggerito.
