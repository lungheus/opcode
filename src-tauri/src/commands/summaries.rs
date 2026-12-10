//! Riepiloghi automatici delle sessioni con `claude -p`.
//!
//! I JSONL di Claude Code sono letti in sola lettura; il riepilogo
//! si salva solo in `session_meta` (agents.db).

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, UNIX_EPOCH};
use tauri::{AppHandle, Manager, State};
use tokio::io::AsyncWriteExt;

use super::activities::{get_activity_db, Activity, ACTIVITY_STATUSES};
use super::agents::AgentDb;

/// Modello usato per i riepiloghi (economico, basta per riassumere).
pub const SUMMARY_MODEL: &str = "haiku";
/// Tempo massimo per una chiamata a `claude -p`.
const SUMMARY_TIMEOUT: Duration = Duration::from_secs(180);
/// Lunghezza massima di un singolo messaggio nel testo inviato.
const MAX_MESSAGE_CHARS: usize = 2_000;
/// Budget totale di caratteri della conversazione inviata.
const MAX_TRANSCRIPT_CHARS: usize = 40_000;
/// Quota del budget riservata all'inizio della conversazione (il resto va alla fine).
const HEAD_CHARS: usize = 10_000;

/// Sessioni con un riepilogo in corso (evita chiamate doppie).
static IN_FLIGHT: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Formato del riepilogo (vedi docs/PIANO.md).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SummaryData {
    #[serde(default)]
    pub obiettivo: String,
    #[serde(default)]
    pub fatto: Vec<String>,
    #[serde(default)]
    pub da_fare: Vec<String>,
    #[serde(default)]
    pub file_toccati: Vec<String>,
    #[serde(default)]
    pub stato_suggerito: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionSummaryResult {
    pub session_id: String,
    /// JSON del riepilogo (formato `SummaryData`)
    pub summary: Option<String>,
    /// `true` se è stato rigenerato, `false` se il JSONL non era cambiato
    pub updated: bool,
}

// --- Estrazione della conversazione dal JSONL ---

fn content_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// Messaggi di servizio di Claude Code, non scritti dall'utente.
fn is_noise(text: &str) -> bool {
    let t = text.trim_start();
    t.is_empty()
        || t.starts_with("<command-")
        || t.starts_with("<local-command")
        || t.starts_with("<system-reminder>")
        || t.starts_with("Caveat: The messages below were generated")
        || t.starts_with("[Request interrupted")
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max).collect();
        out.push_str(" […]");
        out
    }
}

/// Estrae i messaggi testuali utente/assistente come testo
/// ("UTENTE: …" / "ASSISTENTE: …"). Ignora tool, meta e sotto-agenti.
pub fn extract_transcript(jsonl_path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(jsonl_path)
        .map_err(|e| format!("Impossibile aprire il JSONL: {}", e))?;
    let mut messages: Vec<String> = Vec::new();

    for line in BufReader::new(file).lines().map_while(Result::ok) {
        let Ok(entry) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let role = match entry.get("type").and_then(Value::as_str) {
            Some("user") => "UTENTE",
            Some("assistant") => "ASSISTENTE",
            _ => continue,
        };
        if entry.get("isMeta").and_then(Value::as_bool) == Some(true)
            || entry.get("isSidechain").and_then(Value::as_bool) == Some(true)
        {
            continue;
        }
        let Some(content) = entry.get("message").and_then(|m| m.get("content")) else {
            continue;
        };
        let text = content_text(content);
        if is_noise(&text) {
            continue;
        }
        messages.push(format!(
            "{}: {}",
            role,
            truncate_chars(text.trim(), MAX_MESSAGE_CHARS)
        ));
    }

    Ok(fit_budget(&messages))
}

/// Tiene l'inizio e la fine della conversazione entro il budget.
fn fit_budget(messages: &[String]) -> String {
    let sep = "\n\n";
    let total: usize = messages.iter().map(|m| m.chars().count() + 2).sum();
    if total <= MAX_TRANSCRIPT_CHARS {
        return messages.join(sep);
    }

    let mut head = Vec::new();
    let mut used = 0;
    for m in messages {
        let n = m.chars().count() + 2;
        if used + n > HEAD_CHARS {
            break;
        }
        head.push(m.as_str());
        used += n;
    }

    let mut tail = Vec::new();
    let mut tail_used = 0;
    for m in messages[head.len()..].iter().rev() {
        let n = m.chars().count() + 2;
        if used + tail_used + n > MAX_TRANSCRIPT_CHARS {
            break;
        }
        tail.push(m.as_str());
        tail_used += n;
    }
    tail.reverse();

    let omitted = messages.len() - head.len() - tail.len();
    let marker = format!("[… {} messaggi centrali omessi …]", omitted);
    let mut parts: Vec<&str> = head;
    parts.push(&marker);
    parts.extend(tail);
    parts.join(sep)
}

// --- Prompt e lettura della risposta ---

fn build_prompt() -> String {
    format!(
        "Riassumi la conversazione di una sessione di Claude Code che riceverai sotto. \
Rispondi SOLO con un oggetto JSON valido, senza testo prima o dopo e senza blocchi di codice, \
con esattamente questi campi:\n\
{{\"obiettivo\": string, \"fatto\": string[], \"da_fare\": string[], \"file_toccati\": string[], \"stato_suggerito\": string}}\n\
- obiettivo: una frase su cosa voleva ottenere l'utente.\n\
- fatto: punti brevi su ciò che è stato completato.\n\
- da_fare: punti brevi su ciò che resta aperto (vuoto se nulla).\n\
- file_toccati: percorsi dei file modificati o creati (vuoto se nessuno).\n\
- stato_suggerito: uno tra {}: \"done\" se il lavoro sembra concluso, \
\"waiting\" se si aspetta qualcosa da altri, \"in_progress\" se è a metà, \"todo\" se non è iniziato.\n\
Scrivi in italiano, in modo conciso. Conversazione:",
        ACTIVITY_STATUSES
            .iter()
            .map(|s| format!("\"{}\"", s))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

/// Dall'output `--output-format json` di `claude -p` al riepilogo normalizzato.
pub fn parse_claude_output(stdout: &str) -> Result<SummaryData, String> {
    parse_summary_text(&claude_result_text(stdout)?)
}

/// Testo della risposta (`result`) dall'output `--output-format json`.
pub(crate) fn claude_result_text(stdout: &str) -> Result<String, String> {
    let envelope: Value = serde_json::from_str(stdout.trim())
        .map_err(|e| format!("Output di claude non valido: {}", e))?;
    if envelope.get("is_error").and_then(Value::as_bool) == Some(true) {
        let msg = envelope
            .get("result")
            .and_then(Value::as_str)
            .unwrap_or("errore sconosciuto");
        return Err(format!("claude ha restituito un errore: {}", msg));
    }
    envelope
        .get("result")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| "Nessun campo 'result' nell'output di claude".to_string())
}

/// L'oggetto JSON nel testo (tollera ```json e testo attorno).
pub(crate) fn extract_json_object(text: &str) -> Result<&str, String> {
    let start = text.find('{').ok_or("Nessun JSON nella risposta")?;
    let end = text.rfind('}').ok_or("Nessun JSON nella risposta")?;
    if end < start {
        return Err("JSON non valido nella risposta".into());
    }
    Ok(&text[start..=end])
}

/// Estrae e normalizza il riepilogo dal testo della risposta.
pub fn parse_summary_text(text: &str) -> Result<SummaryData, String> {
    let mut data: SummaryData = serde_json::from_str(extract_json_object(text)?)
        .map_err(|e| format!("Riepilogo non valido: {}", e))?;
    if !ACTIVITY_STATUSES.contains(&data.stato_suggerito.as_str()) {
        data.stato_suggerito = "in_progress".into();
    }
    let clean = |v: &mut Vec<String>| v.retain(|s| !s.trim().is_empty());
    clean(&mut data.fatto);
    clean(&mut data.da_fare);
    clean(&mut data.file_toccati);
    Ok(data)
}

// --- Chiamata a claude ---

/// Cartella fissa da cui lanciare `claude -p`: niente CLAUDE.md di progetto
/// e una sola voce (vuota) in ~/.claude/projects.
pub(crate) fn summary_workdir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("summaries-workdir");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

pub(crate) async fn run_claude(claude_path: &str, workdir: &Path, prompt: &str, input: &str) -> Result<String, String> {
    let mut std_cmd = crate::claude_binary::create_command_with_env(claude_path);
    std_cmd
        .arg("-p")
        .arg(prompt)
        .arg("--output-format")
        .arg("json")
        .arg("--model")
        .arg(SUMMARY_MODEL)
        .arg("--no-session-persistence") // nessun nuovo JSONL di sessione
        .arg("--tools=") // nessuno strumento
        .arg("--strict-mcp-config") // nessun server MCP
        .arg("--setting-sources=") // niente hook/impostazioni utente
        .current_dir(workdir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std_cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut cmd = tokio::process::Command::from(std_cmd);
    cmd.kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Impossibile avviare claude: {}", e))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(input.as_bytes())
            .await
            .map_err(|e| format!("Scrittura su claude fallita: {}", e))?;
        // stdin chiuso qui: claude legge fino a EOF
    }

    let output = tokio::time::timeout(SUMMARY_TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| "claude non ha risposto in tempo".to_string())?
        .map_err(|e| e.to_string())?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    if !output.status.success() && stdout.trim().is_empty() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "claude è terminato con {}: {}",
            output.status,
            stderr.trim()
        ));
    }
    Ok(stdout)
}

// --- DB ---

fn jsonl_mtime_ms(path: &Path) -> Result<i64, String> {
    let modified = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .map_err(|e| format!("Impossibile leggere il JSONL: {}", e))?;
    Ok(modified
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64)
}

/// Riepilogo salvato e relativo mtime, se presenti.
pub fn cached_summary(
    conn: &Connection,
    session_id: &str,
) -> rusqlite::Result<Option<(Option<String>, Option<i64>)>> {
    conn.query_row(
        "SELECT summary, jsonl_mtime FROM session_meta WHERE session_id = ?1",
        params![session_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

/// Salva il riepilogo senza toccare attività e titolo.
pub fn store_summary(
    conn: &Connection,
    session_id: &str,
    project_id: &str,
    summary_json: Option<&str>,
    mtime: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO session_meta (session_id, project_id, summary, jsonl_mtime)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(session_id) DO UPDATE
            SET summary = excluded.summary, jsonl_mtime = excluded.jsonl_mtime",
        params![session_id, project_id, summary_json, mtime],
    )?;
    Ok(())
}

fn session_jsonl_path(project_id: &str, session_id: &str) -> Result<PathBuf, String> {
    // Gli id arrivano dal frontend: niente separatori di percorso
    let bad = |s: &str| s.is_empty() || s.contains(['/', '\\']) || s.contains("..");
    if bad(project_id) || bad(session_id) {
        return Err("Id di progetto o sessione non valido".into());
    }
    Ok(dirs::home_dir()
        .ok_or("Cartella home non trovata")?
        .join(".claude")
        .join("projects")
        .join(project_id)
        .join(format!("{}.jsonl", session_id)))
}

pub(crate) struct InFlightGuard(String);

impl InFlightGuard {
    pub(crate) fn acquire(session_id: &str) -> Option<Self> {
        let mut guard = IN_FLIGHT.lock().ok()?;
        let set = guard.get_or_insert_with(HashSet::new);
        set.insert(session_id.to_string())
            .then(|| InFlightGuard(session_id.to_string()))
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = IN_FLIGHT.lock() {
            if let Some(set) = guard.as_mut() {
                set.remove(&self.0);
            }
        }
    }
}

/// Riassume una sessione con `claude -p` e salva il risultato in `session_meta`.
/// Se l'mtime del JSONL non è cambiato restituisce il riepilogo salvato
/// (a meno di `force`). Non tiene il lock del DB durante la chiamata.
#[tauri::command]
pub async fn summarize_session(
    app: AppHandle,
    db: State<'_, AgentDb>,
    project_id: String,
    session_id: String,
    force: Option<bool>,
) -> Result<SessionSummaryResult, String> {
    let path = session_jsonl_path(&project_id, &session_id)?;
    let mtime = jsonl_mtime_ms(&path)?;

    let cached = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        cached_summary(&conn, &session_id).map_err(|e| e.to_string())?
    };
    // mtime invariato: riepilogo già fatto (summary NULL = sessione senza messaggi)
    if let Some((summary, Some(saved_mtime))) = &cached {
        if *saved_mtime == mtime && !force.unwrap_or(false) {
            return Ok(SessionSummaryResult {
                session_id,
                summary: summary.clone(),
                updated: false,
            });
        }
    }

    let _guard = InFlightGuard::acquire(&session_id)
        .ok_or("Riepilogo di questa sessione già in corso")?;

    let transcript = {
        let p = path.clone();
        tokio::task::spawn_blocking(move || extract_transcript(&p))
            .await
            .map_err(|e| e.to_string())??
    };
    if transcript.trim().is_empty() {
        // Niente da riassumere: lo segniamo per non riprovare finché il JSONL non cambia
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        store_summary(&conn, &session_id, &project_id, None, mtime).map_err(|e| e.to_string())?;
        return Ok(SessionSummaryResult {
            session_id,
            summary: None,
            updated: false,
        });
    }

    let claude_path = crate::claude_binary::find_claude_binary(&app)?;
    let workdir = summary_workdir(&app)?;
    let stdout = run_claude(&claude_path, &workdir, &build_prompt(), &transcript).await?;
    let data = parse_claude_output(&stdout)?;
    let summary_json = serde_json::to_string(&data).map_err(|e| e.to_string())?;

    {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        store_summary(&conn, &session_id, &project_id, Some(&summary_json), mtime)
            .map_err(|e| e.to_string())?;
    }

    log::info!("Riepilogo aggiornato per la sessione {}", session_id);
    Ok(SessionSummaryResult {
        session_id,
        summary: Some(summary_json),
        updated: true,
    })
}

// --- Coda (passo 3.3): quali sessioni riassumere ---

/// `session_id -> jsonl_mtime` salvati per un progetto.
pub fn saved_mtimes(conn: &Connection, project_id: &str) -> rusqlite::Result<std::collections::HashMap<String, i64>> {
    let mut stmt = conn.prepare(
        "SELECT session_id, jsonl_mtime FROM session_meta
         WHERE project_id = ?1 AND jsonl_mtime IS NOT NULL",
    )?;
    let rows = stmt.query_map(params![project_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}

/// Sessioni nuove o modificate, dalla più recente.
pub fn needing_summary(
    files: Vec<(String, i64)>,
    saved: &std::collections::HashMap<String, i64>,
) -> Vec<String> {
    let mut todo: Vec<(String, i64)> = files
        .into_iter()
        .filter(|(id, mtime)| saved.get(id) != Some(mtime))
        .collect();
    todo.sort_by(|a, b| b.1.cmp(&a.1));
    todo.into_iter().map(|(id, _)| id).collect()
}

/// Sessioni del progetto il cui JSONL è nuovo o cambiato dall'ultimo riepilogo.
#[tauri::command]
pub async fn sessions_needing_summary(
    db: State<'_, AgentDb>,
    project_id: String,
) -> Result<Vec<String>, String> {
    let dir = session_jsonl_path(&project_id, "x")?
        .parent()
        .map(Path::to_path_buf)
        .ok_or("Cartella del progetto non trovata")?;
    let files = tokio::task::spawn_blocking(move || -> Result<Vec<(String, i64)>, String> {
        let entries = std::fs::read_dir(&dir).map_err(|e| e.to_string())?;
        Ok(entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("jsonl"))
            .filter_map(|p| {
                let id = p.file_stem()?.to_str()?.to_string();
                Some((id, jsonl_mtime_ms(&p).ok()?))
            })
            .collect())
    })
    .await
    .map_err(|e| e.to_string())??;

    let saved = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        saved_mtimes(&conn, &project_id).map_err(|e| e.to_string())?
    };
    Ok(needing_summary(files, &saved))
}

// --- Riepilogo dell'attività (passo 3.2) ---

#[derive(Debug, Clone, Serialize)]
pub struct ActivitySummaryResult {
    /// Attività aggiornata (con il nuovo `summary`)
    pub activity: Activity,
    /// `true` se il riepilogo è stato rigenerato
    pub updated: bool,
    /// Sessioni assegnate all'attività
    pub sessions_total: usize,
    /// Sessioni che avevano un riepilogo (quelle usate)
    pub sessions_summarized: usize,
}

/// Sessioni dell'attività dalla meno recente: `(session_id, summary)`.
pub fn activity_session_summaries(
    conn: &Connection,
    activity_id: i64,
) -> rusqlite::Result<Vec<(String, Option<String>)>> {
    let mut stmt = conn.prepare(
        "SELECT session_id, summary FROM session_meta
         WHERE activity_id = ?1
         ORDER BY COALESCE(jsonl_mtime, 0), session_id",
    )?;
    let rows = stmt.query_map(params![activity_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}

pub fn activity_summary_source(conn: &Connection, activity_id: i64) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT summary_source FROM activities WHERE id = ?1",
        params![activity_id],
        |r| r.get(0),
    )
}

pub fn store_activity_summary(
    conn: &Connection,
    activity_id: i64,
    summary_json: &str,
    source: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE activities SET summary = ?1, summary_source = ?2 WHERE id = ?3",
        params![summary_json, source, activity_id],
    )?;
    Ok(())
}

/// Impronta dei riepiloghi di partenza: se non cambia, non si rigenera.
pub fn summaries_fingerprint(inputs: &[(String, String)]) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    inputs.hash(&mut h);
    format!("{:016x}", h.finish())
}

fn build_merge_prompt() -> String {
    format!(
        "Riceverai i riepiloghi JSON di più sessioni di Claude Code che appartengono alla stessa attività, \
in ordine cronologico (dalla più vecchia alla più recente). Uniscili in un unico riepilogo dell'attività. \
Rispondi SOLO con un oggetto JSON valido, senza testo prima o dopo e senza blocchi di codice, con esattamente questi campi:\n\
{{\"obiettivo\": string, \"fatto\": string[], \"da_fare\": string[], \"file_toccati\": string[], \"stato_suggerito\": string}}\n\
- obiettivo: una frase sull'obiettivo complessivo dell'attività.\n\
- fatto: punti brevi, senza ripetizioni, su ciò che è stato completato in tutte le sessioni.\n\
- da_fare: solo ciò che è ancora aperto. Togli quello che una sessione successiva ha completato.\n\
- file_toccati: unione dei file, senza duplicati.\n\
- stato_suggerito: uno tra {}, in base alla situazione più recente.\n\
Scrivi in italiano, in modo conciso. Riepiloghi:",
        ACTIVITY_STATUSES
            .iter()
            .map(|s| format!("\"{}\"", s))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn build_merge_input(summaries: &[(String, String)]) -> String {
    summaries
        .iter()
        .enumerate()
        .map(|(i, (_, json))| format!("Sessione {}:\n{}", i + 1, json))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Unisce i riepiloghi delle sessioni dell'attività in quello dell'attività.
/// Con una sola sessione riassunta lo copia; con più sessioni chiede a Claude.
/// Non rigenera se i riepiloghi di partenza non sono cambiati (salvo `force`).
#[tauri::command]
pub async fn summarize_activity(
    app: AppHandle,
    db: State<'_, AgentDb>,
    activity_id: i64,
    force: Option<bool>,
) -> Result<ActivitySummaryResult, String> {
    let (sessions, saved_source, current) = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        let activity = get_activity_db(&conn, activity_id)?;
        let sessions = activity_session_summaries(&conn, activity_id).map_err(|e| e.to_string())?;
        let source = activity_summary_source(&conn, activity_id).map_err(|e| e.to_string())?;
        (sessions, source, activity)
    };

    let sessions_total = sessions.len();
    let inputs: Vec<(String, String)> = sessions
        .into_iter()
        .filter_map(|(id, s)| s.map(|s| (id, s)))
        .collect();
    let sessions_summarized = inputs.len();

    if inputs.is_empty() {
        return Err(if sessions_total == 0 {
            "L'attività non ha sessioni assegnate".into()
        } else {
            "Nessuna sessione dell'attività ha ancora un riepilogo".into()
        });
    }

    let fingerprint = summaries_fingerprint(&inputs);
    if saved_source.as_deref() == Some(fingerprint.as_str())
        && current.summary.is_some()
        && !force.unwrap_or(false)
    {
        return Ok(ActivitySummaryResult {
            activity: current,
            updated: false,
            sessions_total,
            sessions_summarized,
        });
    }

    let _guard = InFlightGuard::acquire(&format!("activity:{}", activity_id))
        .ok_or("Riepilogo di questa attività già in corso")?;

    let summary_json = if inputs.len() == 1 {
        inputs[0].1.clone()
    } else {
        let claude_path = crate::claude_binary::find_claude_binary(&app)?;
        let workdir = summary_workdir(&app)?;
        let stdout = run_claude(
            &claude_path,
            &workdir,
            &build_merge_prompt(),
            &build_merge_input(&inputs),
        )
        .await?;
        let data = parse_claude_output(&stdout)?;
        serde_json::to_string(&data).map_err(|e| e.to_string())?
    };

    let activity = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        store_activity_summary(&conn, activity_id, &summary_json, &fingerprint)
            .map_err(|e| e.to_string())?;
        get_activity_db(&conn, activity_id)?
    };

    log::info!("Riepilogo aggiornato per l'attività {}", activity_id);
    Ok(ActivitySummaryResult {
        activity,
        updated: true,
        sessions_total,
        sessions_summarized,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::activities::{assign_session_db, create_activity_db, init_activities_tables};

    fn temp_file(name: &str, content: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("opcode-sum-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, content).unwrap();
        p
    }

    #[test]
    fn transcript_keeps_only_text_messages() {
        let jsonl = [
            r#"{"type":"queue-operation"}"#,
            r#"{"type":"user","message":{"role":"user","content":"Aggiungi il login"}}"#,
            r#"{"type":"user","isMeta":true,"message":{"role":"user","content":"meta"}}"#,
            r#"{"type":"user","message":{"role":"user","content":"<command-name>/clear</command-name>"}}"#,
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Ok, modifico auth.rs"},{"type":"tool_use","name":"Edit"}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"ok"}]}}"#,
            r#"{"type":"assistant","isSidechain":true,"message":{"role":"assistant","content":"sub"}}"#,
            "riga non json",
        ]
        .join("\n");
        let p = temp_file("t.jsonl", &jsonl);
        let t = extract_transcript(&p).unwrap();
        assert_eq!(t, "UTENTE: Aggiungi il login\n\nASSISTENTE: Ok, modifico auth.rs");
    }

    #[test]
    fn long_transcripts_keep_head_and_tail() {
        let msgs: Vec<String> = (0..200).map(|i| format!("UTENTE: {} {}", i, "x".repeat(500))).collect();
        let out = fit_budget(&msgs);
        assert!(out.chars().count() <= MAX_TRANSCRIPT_CHARS + 100);
        assert!(out.starts_with("UTENTE: 0 "));
        assert!(out.contains("UTENTE: 199 "));
        assert!(out.contains("messaggi centrali omessi"));
    }

    #[test]
    fn parses_claude_json_output() {
        let stdout = r#"{"type":"result","is_error":false,"result":"```json\n{\"obiettivo\":\"Login\",\"fatto\":[\"auth.rs\",\" \"],\"da_fare\":[],\"file_toccati\":[\"src/auth.rs\"],\"stato_suggerito\":\"boh\"}\n```"}"#;
        let d = parse_claude_output(stdout).unwrap();
        assert_eq!(d.obiettivo, "Login");
        assert_eq!(d.fatto, vec!["auth.rs"]);
        assert_eq!(d.file_toccati, vec!["src/auth.rs"]);
        assert_eq!(d.stato_suggerito, "in_progress");

        assert!(parse_claude_output(r#"{"is_error":true,"result":"rate limit"}"#).is_err());
        assert!(parse_summary_text("nessun json").is_err());
    }

    #[test]
    fn store_keeps_activity_assignment() {
        let conn = Connection::open_in_memory().unwrap();
        init_activities_tables(&conn).unwrap();
        let a = create_activity_db(&conn, "p", "A", None).unwrap();
        assign_session_db(&conn, "s1", Some(a.id)).unwrap();

        store_summary(&conn, "s1", "p", Some("{\"obiettivo\":\"x\"}"), 42).unwrap();
        store_summary(&conn, "s2", "p", Some("{}"), 7).unwrap();

        let (summary, mtime) = cached_summary(&conn, "s1").unwrap().unwrap();
        assert_eq!(summary.as_deref(), Some("{\"obiettivo\":\"x\"}"));
        assert_eq!(mtime, Some(42));
        let aid: Option<i64> = conn
            .query_row("SELECT activity_id FROM session_meta WHERE session_id='s1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(aid, Some(a.id));
        assert!(cached_summary(&conn, "manca").unwrap().is_none());
    }

    /// Prova reale (chiama Claude, costa qualcosa). Uso:
    /// `$env:OPCODE_TEST_JSONL="<percorso .jsonl>"; cargo test real_summary -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn real_summary() {
        let jsonl = PathBuf::from(std::env::var("OPCODE_TEST_JSONL").expect("OPCODE_TEST_JSONL"));
        let transcript = extract_transcript(&jsonl).unwrap();
        println!("--- trascrizione: {} caratteri", transcript.chars().count());
        let workdir = std::env::temp_dir().join("opcode-summaries-test");
        std::fs::create_dir_all(&workdir).unwrap();
        let out = run_claude("claude", &workdir, &build_prompt(), &transcript)
            .await
            .unwrap();
        let data = parse_claude_output(&out).unwrap();
        println!("{}", serde_json::to_string_pretty(&data).unwrap());
    }

    #[test]
    fn activity_summaries_order_and_fingerprint() {
        let conn = Connection::open_in_memory().unwrap();
        init_activities_tables(&conn).unwrap();
        init_activities_tables(&conn).unwrap(); // ALTER ripetuto: nessun errore
        let a = create_activity_db(&conn, "p", "A", None).unwrap();
        for s in ["s1", "s2", "s3"] {
            assign_session_db(&conn, s, Some(a.id)).unwrap();
        }
        store_summary(&conn, "s1", "p", Some("{\"obiettivo\":\"recente\"}"), 300).unwrap();
        store_summary(&conn, "s2", "p", Some("{\"obiettivo\":\"vecchia\"}"), 100).unwrap();
        // s3 senza riepilogo

        let rows = activity_session_summaries(&conn, a.id).unwrap();
        assert_eq!(rows.len(), 3);
        let with: Vec<_> = rows.iter().filter(|(_, s)| s.is_some()).map(|(id, _)| id.as_str()).collect();
        assert_eq!(with, vec!["s2", "s1"]); // dalla meno recente

        let inputs = vec![("s2".to_string(), "a".to_string()), ("s1".to_string(), "b".to_string())];
        let f1 = summaries_fingerprint(&inputs);
        assert_eq!(f1, summaries_fingerprint(&inputs));
        let changed = vec![("s2".to_string(), "a".to_string()), ("s1".to_string(), "c".to_string())];
        assert_ne!(f1, summaries_fingerprint(&changed));

        assert_eq!(activity_summary_source(&conn, a.id).unwrap(), None);
        store_activity_summary(&conn, a.id, "{\"obiettivo\":\"x\"}", &f1).unwrap();
        assert_eq!(activity_summary_source(&conn, a.id).unwrap(), Some(f1));
        let act = get_activity_db(&conn, a.id).unwrap();
        assert_eq!(act.summary.as_deref(), Some("{\"obiettivo\":\"x\"}"));
        assert_eq!(act.session_count, 3);

        let input = build_merge_input(&inputs);
        assert!(input.starts_with("Sessione 1:\na\n\nSessione 2:\nb"));
    }

    /// Prova reale del merge di due sessioni. Uso:
    /// `$env:OPCODE_TEST_JSONL="..."; $env:OPCODE_TEST_JSONL2="..."; cargo test real_activity_merge -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn real_activity_merge() {
        let workdir = std::env::temp_dir().join("opcode-summaries-test");
        std::fs::create_dir_all(&workdir).unwrap();
        let mut inputs = Vec::new();
        for var in ["OPCODE_TEST_JSONL", "OPCODE_TEST_JSONL2"] {
            let p = PathBuf::from(std::env::var(var).expect(var));
            let t = extract_transcript(&p).unwrap();
            let out = run_claude("claude", &workdir, &build_prompt(), &t).await.unwrap();
            let data = parse_claude_output(&out).unwrap();
            println!("--- {}: {}", var, data.obiettivo);
            inputs.push((var.to_string(), serde_json::to_string(&data).unwrap()));
        }
        let out = run_claude("claude", &workdir, &build_merge_prompt(), &build_merge_input(&inputs))
            .await
            .unwrap();
        let merged = parse_claude_output(&out).unwrap();
        println!("--- unito:\n{}", serde_json::to_string_pretty(&merged).unwrap());
    }

    #[test]
    fn queue_picks_new_and_changed_sessions() {
        let conn = Connection::open_in_memory().unwrap();
        init_activities_tables(&conn).unwrap();
        store_summary(&conn, "same", "p", Some("{}"), 100).unwrap();
        store_summary(&conn, "changed", "p", Some("{}"), 100).unwrap();
        store_summary(&conn, "empty", "p", None, 50).unwrap(); // senza messaggi: già vista
        store_summary(&conn, "other", "q", Some("{}"), 1).unwrap();
        // solo assegnata, mai riassunta
        let a = create_activity_db(&conn, "p", "A", None).unwrap();
        assign_session_db(&conn, "assigned", Some(a.id)).unwrap();

        let saved = saved_mtimes(&conn, "p").unwrap();
        assert_eq!(saved.len(), 3);
        let files = vec![
            ("same".to_string(), 100),
            ("changed".to_string(), 200),
            ("empty".to_string(), 50),
            ("assigned".to_string(), 150),
            ("new".to_string(), 300),
        ];
        assert_eq!(needing_summary(files, &saved), vec!["new", "changed", "assigned"]);
    }

    #[test]
    fn rejects_path_traversal() {
        assert!(session_jsonl_path("..", "s").is_err());
        assert!(session_jsonl_path("p", "a/b").is_err());
        assert!(session_jsonl_path("p", "abc").is_ok());
    }
}
