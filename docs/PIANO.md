# Piano: Attività, Stato e Riepiloghi

## Obiettivo
In Claude Desktop, con tanti progetti e tante chat, le sessioni di Claude Code diventano ingestibili. Questo fork le organizza così:

**Progetto → Attività → Sessioni**

- **Attività**: un filone di lavoro dentro un progetto (es. "Refactor login"), che raccoglie più sessioni.
- **Stato** dell'attività: `todo` (da fare), `in_progress` (in corso), `waiting` (in attesa), `done` (chiusa).
- **Riepilogo** automatico per sessione e per attività: obiettivo, fatto, da fare, file toccati, stato suggerito.

## Modello dati (in `agents.db`)
```sql
CREATE TABLE IF NOT EXISTS activities (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id TEXT NOT NULL,          -- nome cartella in ~/.claude/projects
  title TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'todo',
  summary TEXT,                      -- JSON del riepilogo aggregato
  position INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
  updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE TABLE IF NOT EXISTS session_meta (
  session_id TEXT PRIMARY KEY,
  project_id TEXT NOT NULL,
  activity_id INTEGER REFERENCES activities(id) ON DELETE SET NULL,
  custom_title TEXT,
  summary TEXT,                      -- JSON del riepilogo della sessione
  jsonl_mtime INTEGER                -- per sapere quando rigenerare il riepilogo
);
```

Formato JSON del riepilogo:
```json
{ "obiettivo": "", "fatto": [], "da_fare": [], "file_toccati": [], "stato_suggerito": "in_progress" }
```

## Passi

### Fase 1: Attività manuali
- [x] **1.1** Tabelle `activities` e `session_meta` in `init_database()`
- [x] **1.2** Nuovo `src-tauri/src/commands/activities.rs` con i comandi `list_activities(project_id)`, `create_activity`, `rename_activity`, `delete_activity`, `update_activity_status`, `assign_session(session_id, activity_id | null)`. Registrali in `commands/mod.rs` e in `main.rs`.
- [x] **1.3** Estendere `Session` (in `claude.rs`) con `git_branch: Option<String>` (dal campo `gitBranch` dei JSONL), `activity_id: Option<i64>` e `custom_title: Option<String>` (da `session_meta`)
- [x] **1.4** Wrapper in `src/lib/api.ts` e tipi TS aggiornati

### Fase 2: UI
- [x] **2.1** `src/components/ActivityBoard.tsx`: kanban a 4 colonne per stato più una colonna "Non assegnate". Ogni card attività mostra titolo, numero di sessioni, data dell'ultimo aggiornamento e un estratto del riepilogo.
- [x] **2.2** Dettaglio attività: riepilogo completo, elenco delle sessioni (ciascuna con "Riprendi"), cambio stato, rinomina
- [x] **2.3** Assegnare una sessione a un'attività con drag & drop o con un menu
- [x] **2.4** In `TabContent.tsx`: interruttore tra la vista "Attività" (default) e la vista "Sessioni" originale

### Fase 3: Riepiloghi automatici
- [x] **3.1** `summarize_session(session_id)`: estrae dal JSONL i messaggi user/assistant (testo, troncato), lancia `claude -p --output-format json` con un prompt che chiede il JSON del riepilogo e salva il risultato in `session_meta`. Salta se `jsonl_mtime` non è cambiato.
- [x] **3.2** `summarize_activity(activity_id)`: unisce i riepiloghi delle sessioni dell'attività in quello dell'attività
- [x] **3.3** Coda in background: all'apertura di un progetto riassume le sessioni nuove o modificate, una per volta, con l'avanzamento mostrato in UI
- [x] **3.4** Lo stato suggerito si mostra come badge, ma lo stato reale lo cambia solo l'utente

### Fase 4: Raggruppamento automatico
- [x] **4.1** Le sessioni non assegnate con lo stesso `git_branch` di un'attività esistente le vengono proposte
- [x] **4.2** Pulsante "Suggerisci attività": Claude propone un'assegnazione per ogni sessione non assegnata (attività esistente o nuova). L'utente conferma o scarta.

### Fase 5: Nuova sessione con contesto
- [x] **5.1** Pulsante "Nuova sessione in questa attività": avvia `executeClaudeCode` nel progetto con un primo prompt che contiene titolo e riepilogo dell'attività, poi collega la nuova sessione all'attività

## Fuori scope (per ora)
- La modalità web (`web_server.rs`)
- Spostare attività tra progetti
- La sincronizzazione tra più PC

## Diario
<!-- Claude Code: una riga per ogni passo completato o decisione presa. Formato: AAAA-MM-GG – passo – nota -->
- 2026-12-10 – 1.1 – Schema in nuovo `commands/activities.rs` (`init_activities_tables`), richiamato con una riga a fine `init_database()`. Aggiunti indici su `project_id`/`activity_id` e trigger `updated_at` su `activities` (scatta solo se `updated_at` non è già stato impostato). Test unitario con DB in memoria.
- 2026-12-10 – 1.1 – Nota: `PRAGMA foreign_keys` non è attivo nel DB esistente, quindi `ON DELETE SET NULL` non scatta da solo: `delete_activity` (1.2) dovrà azzerare esplicitamente `session_meta.activity_id`. Non lo attivo globalmente per non cambiare il comportamento di `agent_runs`.
- 2026-12-10 – 1.1 – Bun non è installato su questa macchina: verificato con `cargo check` + `cargo test` (con `dist/index.html` segnaposto temporaneo, poi rimosso); `tsc` non eseguito (nessuna modifica TS).
- 2026-12-10 – 1.2 – Comandi in `activities.rs`, registrati solo in `main.rs` (unico `generate_handler!`; `lib.rs` non ne ha). La logica sta in funzioni `*_db(&Connection)` testate con DB in memoria; i comandi Tauri sono wrapper sottili. `Activity` include `session_count` calcolato, utile per la card del 2.1. `create_activity` accetta uno `status` opzionale e mette l'attività in fondo (`position` = max+1 nel progetto). Rename e cambio stato restituiscono l'`Activity` aggiornata. Titolo trim e non vuoto; stato validato sui 4 valori.
- 2026-12-10 – 1.2 – `assign_session(session_id, activity_id|null)`: il `project_id` di `session_meta` si prende dall'attività (upsert). Rifiuta se la sessione è già registrata in un altro progetto (spostamento tra progetti fuori scope). Con `null` azzera solo `activity_id` e lascia la riga (titolo e riepilogo restano). `delete_activity` scollega le sessioni in una transazione, poi elimina.
- 2026-12-10 – 1.3 – `Session` ha 3 nuovi campi (`#[serde(default)]`). `get_project_sessions` mantiene la firma perché la chiama anche `web_server.rs`, che non va toccato. Il percorso di `agents.db` lo registra `init_activities_tables` in un `OnceLock`; `enrich_sessions` apre una connessione in sola lettura e legge `session_meta`. Senza DB (modalità web) i campi restano `null`. In `claude.rs` ci sono solo i campi più 2 righe d'aggancio.
- 2026-12-10 – 1.3 – `git_branch`: primo `gitBranch` non vuoto nelle prime 50 righe del JSONL, per non leggere file grandi. Il valore resta grezzo: può essere `HEAD` (detached). Ignorarlo nel raggruppamento è compito della fase 4.1.
- 2026-12-10 – 1.4 – Tipi e wrapper nel nuovo `src/lib/activitiesApi.ts` (`Activity`, `ActivityStatus`, `ActivitySummary`, `parseActivitySummary`, `activitiesApi`). In `api.ts` ci sono solo i 3 campi di `Session` (`?: T | null`), l'import/re-export e `...activitiesApi` in fondo all'oggetto `api`: si chiamano come `api.listActivities(...)`. Argomenti in camelCase, come vuole Tauri. **Checkbox non spuntata**: verificato solo con `tsc --strict` isolato sul nuovo file (stub di `apiAdapter`). Manca `bun run check` sul progetto intero, perché Bun e `node_modules` non sono installati.
- 2026-12-10 – 1.4 – Installato Bun 1.4.5 con scoop, poi `bun install` e `bun run build` (serve `dist/` per `cargo check`). `bun run check` verde, passo chiuso. `bun install` riallinea `bun.lock` alle `optionalDependencies` Linux già presenti in upstream: modifica non committata (ripristinata) per non divergere da upstream. Ricorda: dopo un clone pulito serve `bun run build` prima di `bun run check`.
- 2026-12-10 – 2.1 – `ActivityBoard.tsx` (props: `projectId`, `sessions`, `onActivityClick`, `onSessionClick`). Carica da sola le attività; le sessioni arrivano dal genitore. Ordine colonne: Non assegnate, Da fare, In corso, In attesa, Chiuse. La colonna orizzontale scorre e le sessioni non assegnate sono ordinate per data, 30 per volta ("Mostra altre"). "Ultimo aggiornamento" = `updated_at` dell'attività (UTC SQLite → data locale). Estratto = `obiettivo`, altrimenti la prima voce di `fatto`/`da_fare`. Le card sessione mostrano `custom_title` o il primo messaggio, la data e il branch (`HEAD` nascosto). Testi UI in italiano.
- 2026-12-10 – 2.1 – Aggiunto un pulsante "+" nella colonna "Da fare" per creare un'attività (input inline, Invio/Esc): nessun passo del piano prevedeva la creazione da UI. Il componente non è ancora montato (passo 2.4), quindi non è stato provato a schermo.
- 2026-12-10 – 2.2 – `ActivityDetail.tsx` è un dialog shadcn aperto cliccando una card. Contiene: rinomina inline (matita, Invio/Esc), stato con Select, riepilogo completo (obiettivo, fatto, da fare, file toccati, stato suggerito), sessioni dell'attività dalla più recente con "Riprendi" (usa `onSessionClick` della board, cioè la stessa apertura di `SessionList`). Aggiunto anche "Elimina attività" con conferma in due click. Le funzioni condivise sono ora in `src/lib/activityUtils.ts`.
- 2026-12-10 – 2.2 – `ActivityBoard`: tolta la prop `onActivityClick` (il dettaglio lo gestisce la board), aggiunta `onSessionsChanged`, chiamata dopo un'eliminazione perché il genitore ricarichi le sessioni. Verrà collegata al passo 2.4.
- 2026-12-10 – 2.3 – Solo menu, niente drag & drop: su Windows WebView2 non emette gli eventi HTML5 di DnD mentre `dragDropEnabled` di Tauri è attivo (default), e serve per trascinare file nella chat (`FloatingPromptInput`). Nuovo `SessionAssignMenu.tsx` (icona cartella): "Assegna a" / "Sposta in" con le altre attività ordinate per stato, più "Togli dall'attività". Si trova sulle card delle sessioni non assegnate e su ogni sessione nel dettaglio. I click nel menu non arrivano alla card (niente apertura accidentale della sessione).
- 2026-12-10 – 2.3 – La board applica subito le assegnazioni con una mappa locale `overrides` (azzerata quando il genitore passa nuove `sessions`), ricarica le attività in silenzio per i conteggi e chiama `onSessionsChanged`. Anche l'eliminazione di un'attività aggiorna subito le sessioni.
- 2026-12-10 – 2.4 – Nuovo `ProjectSessionsView.tsx` con interruttore "Attività" (default) / "Sessioni" (`SessionList` originale), scelta salvata in `localStorage` (`opcode.projectView`). In `TabContent.tsx` cambiano solo l'import e il componente montato, con `projectId` e `onReloadSessions`. Il click sulla sessione dalla board emette lo stesso evento `claude-session-selected` della `SessionList`. `App.tsx` ha un vecchio ramo `projects` con `SessionList`, ma la UI a tab usa `TabContent`: non toccato. Colonne della board ora elastiche (`flex-1`, min 210px). Provato nell'app dall'utente: creazione, assegnazione, dettaglio, cambio stato e persistenza funzionano.
- 2026-12-10 – 2.4 – Avvio in sviluppo: `tauri.conf.json` non ha `devUrl` e `beforeDevCommand` è vuoto, quindi l'app usa `dist/` e serve `bun run build` prima di ogni prova. Inoltre ci sono due binari, quindi si avvia con `bun run tauri dev -- --bin opcode`. Configurazione upstream non modificata.
- 2026-12-10 – 3.1 – Nuovo `commands/summaries.rs`, comando `summarize_session(project_id, session_id, force?)`: serve anche `project_id` per trovare il JSONL. Estrae solo il testo dei messaggi utente/assistente (salta tool, `isMeta`, `isSidechain`, comandi e caveat), tronca ogni messaggio a 2000 caratteri e il totale a 40k (primi 10k più la fine). Il testo passa via stdin per evitare il limite di lunghezza della riga di comando su Windows.
- 2026-12-10 – 3.1 – Chiamata: `claude -p <istruzioni> --output-format json --model haiku --no-session-persistence --tools= --strict-mcp-config --setting-sources=`. Modello **haiku** (costante `SUMMARY_MODEL`): ~0,001 $ a chiamata. Niente strumenti, MCP o hook utente, nessun JSONL di sessione creato. Gli argomenti vuoti sono nella forma `--x=` perché PowerShell 5.1 elimina quelli `""`. `--bare` scartato: legge solo `ANTHROPIC_API_KEY`, non il login OAuth. Cwd fisso `<app data>/summaries-workdir`: niente CLAUDE.md di progetto, e in `~/.claude/projects` compare una sola cartella senza sessioni (solo `memory/`). Su Windows `CREATE_NO_WINDOW`, timeout 180 s, `kill_on_drop`.
- 2026-12-10 – 3.1 – Risposta: legge `result`, estrae il JSON tra la prima `{` e l'ultima `}` (tollera i blocchi ```json), normalizza lo stato suggerito (`in_progress` se non valido) e salva in `session_meta` con upsert che non tocca `activity_id`/`custom_title`. Lo skip per mtime confronta i millisecondi. Il lock del DB non resta tenuto durante la chiamata, e un guard evita due riepiloghi in contemporanea per la stessa sessione. Wrapper TS `api.summarizeSession`. Test unitari più un test `real_summary` ignorato di default, provato su una sessione reale di parco-mezzi con esito corretto.
- 2026-12-10 – 3.2 – `summarize_activity(activity_id, force?)` in `summaries.rs`. Usa solo le sessioni dell'attività che hanno già un riepilogo, dalla meno recente (`jsonl_mtime`); non riassume quelle mancanti, compito della coda 3.3. Con una sola sessione copia il suo riepilogo senza chiamare Claude; con più sessioni chiama `claude -p` (stessi flag e modello del 3.1) con un prompt di unione: niente ripetizioni, da_fare senza le cose completate dopo, file senza duplicati, stato dalla situazione più recente. Restituisce l'`Activity` aggiornata più `sessions_total`/`sessions_summarized`.
- 2026-12-10 – 3.2 – Per non rigenerare inutilmente: nuova colonna `activities.summary_source` (`ALTER TABLE` additivo) con l'impronta dei riepiloghi di partenza; se non cambia si restituisce quello salvato. Nota: aggiornare `summary` fa scattare il trigger di `updated_at`. Prova reale del merge su due sessioni di parco-mezzi, con esito corretto.
- 2026-12-10 – 3.2 – Nota test: con `cargo test` completo falliscono 6 test di upstream in `claude.rs` (`test_issue_465_*`, `test_resolve_project_path_*`): costruiscono percorsi temporanei Windows che `decode_project_path` (pensata per Unix) non ricostruisce. Il codice che controllano non è toccato dal fork. I test del fork si lanciano con `cargo test --bin opcode activities` / `summaries`.
- 2026-12-10 – 3.3 – La coda gira nel frontend (`src/hooks/useSummaryQueue.ts`), montata in `ProjectSessionsView`, quindi parte all'apertura del progetto in entrambe le viste e si ferma uscendo. Nuovo comando `sessions_needing_summary(project_id)`: elenca i JSONL il cui mtime differisce da `session_meta.jsonl_mtime`, dal più recente. Poi chiama `summarizeSession` una per volta e infine `summarizeActivity` per le attività con sessioni (gratis se l'impronta non cambia). Gli errori attesi ("già in corso", attività senza riepiloghi) non contano come errori.
- 2026-12-10 – 3.3 – Sessioni senza messaggi: si salva `summary = NULL` con l'mtime, così non si ritentano finché il JSONL non cambia (`store_summary` ora accetta `Option`). Dopo un'assegnazione la vista programma un aggiornamento delle attività dopo 4 s; se la coda è in corso lo fa lei alla fine. UI: `SummaryQueueStatus.tsx` accanto all'interruttore, con "Riepiloghi sessioni n/N", Ferma/Riprendi e il conteggio dei non riusciti (dettaglio nel tooltip). `ActivityBoard` ha una nuova prop `refreshKey` per ricaricare le attività quando cambiano i riepiloghi. Provato nell'app dall'utente su parco-mezzi: funziona.
- 2026-12-10 – 3.4 – `suggestedStatus(activity)` in `activityUtils.ts` restituisce lo stato suggerito solo se diverso da quello reale. Nuovo `SuggestedStatusBadge.tsx` (outline tratteggiato con icona, tooltip "lo stato reale lo cambi solo tu"), mostrato sulla card accanto al titolo e nel dettaglio accanto alla Select dello stato. Nel dettaglio c'è anche il pulsante "Applica": lo stato cambia solo con un click dell'utente. Il backend non scrive mai `status` dai riepiloghi (`store_activity_summary` aggiorna solo `summary`/`summary_source`).
- 2026-12-10 – 4.1 – `branchProposals(sessions, dismissed)` in `activityUtils.ts`, calcolata nel frontend senza nuovi comandi. Il branch di un'attività è quello delle sue sessioni; si propone ogni attività con sessioni sullo stesso branch, anche più di una. Esclusi i branch generici `HEAD`, `main`, `master`, `develop`, `dev`. UI: sulla card della sessione non assegnata compare una riga per proposta (✓ assegna, ✕ scarta), con bordo evidenziato; queste sessioni vanno in cima alla colonna. "Accetta N" nell'intestazione assegna tutte quelle con una sola proposta. Le proposte scartate si salvano in `localStorage` (`opcode.dismissedProposals.<project>`): sono una preferenza di UI, non dati. Logica verificata con uno script Bun (non c'è un framework di test TS).
- 2026-12-10 – 4.1 – Limite sui dati reali: 149 sessioni su 155 hanno `gitBranch = HEAD`, perché Claude Code registra il branch della cwd e cartelle come `parco-mezzi` non sono repo git (lo sono le sottocartelle). Le proposte compaiono solo per le sessioni avviate dentro un repo.
- 2026-12-10 – 4.2 – Nuovo `commands/suggestions.rs` con il comando `suggest_activities(project_id)`, che restituisce solo proposte e non scrive nulla. Input a Claude (haiku, stessi flag dei riepiloghi): attività esistenti (`A<id>`, titolo, obiettivo) e al massimo le 150 sessioni non assegnate più recenti che hanno un riepilogo (`S<n>`, obiettivo, 3 punti di "fatto", 5 file). Risposta JSON `{assegnazioni:[{sessione, attivita|nuova}]}`; le nuove attività dello stesso filone hanno lo stesso titolo. Si scartano riferimenti sconosciuti, attività di altri progetti e sessioni ripetute. Guard per progetto contro richieste concorrenti. In `summaries.rs` resi riusabili `claude_result_text`, `extract_json_object`, `run_claude`, `summary_workdir` e `InFlightGuard`. UI: pulsante ✦ in "Non assegnate" che apre `ActivitySuggestionsDialog`: proposte raggruppate per destinazione (prima le esistenti), caselle per sessione e per gruppo, tutte selezionate all'apertura. "Applica" crea le attività nuove e assegna in sequenza. Le sessioni senza riepilogo restano escluse finché la coda non le ha elaborate. Provato dall'utente sui dati reali.
- 2026-12-10 – 5.1 – Nuovo `lib/activityLaunch.ts`. "Nuova sessione" nel dettaglio dell'attività apre un campo per la richiesta (facoltativa); `launchActivitySession` prepara il prompt (titolo, riepilogo con obiettivo, fatto, da fare e file, poi la richiesta; se vuota, chiede di verificare lo stato e proporre il prossimo passo) e apre la chat nuova del progetto come "New session". La chat preleva il prompt una volta sola con `takeActivityPrompt` e lo invia con sonnet. Il collegamento avviene nel frontend: un listener di modulo su `claude-output` aspetta il primo `system:init` con la stessa cwd dopo l'invio e chiama `assignSession`. Lo stato è a livello di modulo perché la vista del progetto viene smontata; scade dopo 10 minuti. Nessuna modifica a `claude.rs`. Modifiche minime a file upstream: un `useEffect` in `ClaudeCodeSession.tsx` e la prop `onNewSession` in `TabContent.tsx`. Limite: se nello stesso istante parte un'altra sessione nello stesso progetto, può essere collegata quella. Provato dall'utente.
