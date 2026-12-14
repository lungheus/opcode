# Guida operativa: Attività

Procedure passo passo per lavorare con **Progetto → Attività → Sessioni**.

## 0. Avviare l'app

```powershell
bun run build
```

```powershell
bun run tauri dev -- --bin opcode
```

Hai cambiato il frontend? Rifai `bun run build` e riavvia l'app, altrimenti vedi la versione vecchia.

## 1. Prima volta su un progetto: mettere ordine

1. Apri il progetto dalla lista. Se non vedi la board, premi **Attività** in alto a sinistra.
2. Aspetta che la coda dei riepiloghi finisca: in alto a destra "Riepiloghi sessioni n/N" arriva in fondo e sparisce. Con molte sessioni ci vogliono alcuni minuti; intanto puoi usare l'app.
3. Premi **✦** nell'intestazione di **Non assegnate**.
4. Nel dialog "Attività suggerite":
   - togli la spunta alle sessioni o ai gruppi che non ti convincono;
   - premi **Applica**.
5. Controlla le colonne: le attività nuove sono in **Da fare**. Apri ognuna e metti lo stato giusto (passo 4).
6. Le sessioni rimaste in **Non assegnate** assegnale a mano (passo 3) o lasciale lì se sono domande isolate.

## 2. Creare un'attività a mano

1. Premi **+** nell'intestazione di **Da fare**.
2. Scrivi il titolo e premi Invio (Esc annulla).

## 3. Assegnare o spostare una sessione

1. Sulla card della sessione premi l'icona **cartella con freccia**.
2. Scegli:
   - **Assegna a** → l'attività, per una sessione non assegnata;
   - **Sposta in** → un'altra attività;
   - **Togli dall'attività** → torna in Non assegnate.

Il riepilogo dell'attività si aggiorna da solo dopo qualche secondo.

**Più veloce, se la sessione ha una riga con l'icona del branch:** premi **✓** per accettare la proposta o **✕** per scartarla. **Accetta N** in cima alla colonna le accetta tutte insieme.

## 4. Cambiare lo stato di un'attività

1. Clicca la card dell'attività.
2. Nel menu **Stato** scegli Da fare, In corso, In attesa o Chiusa.

Se sulla card c'è un badge tratteggiato con ✦, Claude suggerisce un altro stato: nel dettaglio premi **Applica** accanto a "Suggerito" per adottarlo, oppure ignoralo.

## 5. Riprendere il lavoro su un'attività

**Continuare una sessione esistente:**
1. Apri l'attività.
2. Nella lista "Sessioni" premi **Riprendi** su quella che ti interessa.

**Iniziare una sessione nuova con il contesto dell'attività:**
1. Apri l'attività.
2. Premi **Nuova sessione**.
3. Scrivi cosa vuoi fare, per esempio "Aggiungi la validazione al form targhe".
   Se lasci vuoto, Claude verifica lo stato del codice e propone il prossimo passo.
4. Premi **Avvia** o Ctrl+Invio.

La chat parte con titolo e riepilogo dell'attività già nel prompt, e la sessione finisce da sola nell'attività. Non avviare un'altra sessione nello stesso progetto nei secondi successivi, o potrebbe essere collegata quella.

## 6. Leggere a che punto è un'attività

1. Clicca la card.
2. Nella sezione **Riepilogo** trovi obiettivo, cosa è stato fatto, cosa resta da fare e i file toccati.

"Nessun riepilogo ancora disponibile" vuol dire che la coda non ha ancora elaborato le sue sessioni: riapri il progetto o aspetta che finisca.

## 7. Chiudere o eliminare un'attività

- **Lavoro finito:** apri l'attività e metti lo stato **Chiusa**. Resta nella colonna Chiuse con il suo riepilogo.
- **Attività sbagliata o doppia:** apri l'attività, premi **Elimina attività**, poi **Conferma eliminazione**. Le sue sessioni tornano in Non assegnate; non si perde nulla di Claude Code.

## 8. Rinominare un'attività

1. Apri l'attività.
2. Premi la **matita** accanto al titolo, scrivi e premi Invio.

## Se qualcosa non va

| Problema | Cosa fare |
|---|---|
| Vedo la lista vecchia delle sessioni | Premi **Attività** in alto a sinistra. Se non c'è, rifai `bun run build` e riavvia |
| La coda è lenta o costa troppo | Premi **Ferma**; ripartirà con **Riprendi** o alla prossima apertura del progetto |
| "N non riusciti" accanto alla coda | Riapri il progetto: vengono ritentati |
| ✦ non propone nulla | Le sessioni senza riepilogo sono escluse: aspetta la fine della coda |
| Nessuna proposta per branch | Normale se avvii Claude da una cartella che non è un repo git (branch `HEAD`). Avvialo da dentro il repo |
| La nuova sessione è finita nell'attività sbagliata | Spostala dal menu di assegnazione (passo 3) |
| Il riepilogo è impreciso | È generato da un modello piccolo: usalo come promemoria, non come verità. Lo stato non cambia mai da solo |

## Da sapere

- I file di Claude Code (`~/.claude/projects/`) vengono solo letti. Attività, assegnazioni e riepiloghi stanno in `agents.db`.
- Le funzioni delle attività non ci sono nella modalità web.
