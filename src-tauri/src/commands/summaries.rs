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

use super::activities::ACTIVITY_STATUSES;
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
    let envelope: Value = serde_json::from_str(stdout.trim())
        .map_err(|e| format!("Output di claude non valido: {}", e))?;
    if envelope.get("is_error").and_then(Value::as_bool) == Some(true) {
        let msg = envelope
            .get("result")
            .and_then(Value::as_str)
            .unwrap_or("errore sconosciuto");
        return Err(format!("claude ha restituito un errore: {}", msg));
    }
    let text = envelope
        .get("result")
        .and_then(Value::as_str)
        .ok_or("Nessun campo 'result' nell'output di claude")?;
    parse_summary_text(text)
}

/// Estrae l'oggetto JSON dal testo (tollera ```json e testo attorno).
pub fn parse_summary_text(text: &str) -> Result<SummaryData, String> {
    let start = text.find('{').ok_or("Nessun JSON nella risposta")?;
    let end = text.rfind('}').ok_or("Nessun JSON nella risposta")?;
    if end < start {
        return Err("JSON non valido nella risposta".into());
    }
    let mut data: SummaryData = serde_json::from_str(&text[start..=end])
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
fn summary_workdir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("summaries-workdir");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

async fn run_claude(claude_path: &str, workdir: &Path, prompt: &str, input: &str) -> Result<String, String> {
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
    summary_json: &str,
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

struct InFlightGuard(String);

impl InFlightGuard {
    fn acquire(session_id: &str) -> Option<Self> {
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
    if let Some((Some(summary), Some(saved_mtime))) = &cached {
        if *saved_mtime == mtime && !force.unwrap_or(false) {
            return Ok(SessionSummaryResult {
                session_id,
                summary: Some(summary.clone()),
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
        return Err("La sessione non contiene messaggi da riassumere".into());
    }

    let claude_path = crate::claude_binary::find_claude_binary(&app)?;
    let workdir = summary_workdir(&app)?;
    let stdout = run_claude(&claude_path, &workdir, &build_prompt(), &transcript).await?;
    let data = parse_claude_output(&stdout)?;
    let summary_json = serde_json::to_string(&data).map_err(|e| e.to_string())?;

    {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        store_summary(&conn, &session_id, &project_id, &summary_json, mtime)
            .map_err(|e| e.to_string())?;
    }

    log::info!("Riepilogo aggiornato per la sessione {}", session_id);
    Ok(SessionSummaryResult {
        session_id,
        summary: Some(summary_json),
        updated: true,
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

        store_summary(&conn, "s1", "p", "{\"obiettivo\":\"x\"}", 42).unwrap();
        store_summary(&conn, "s2", "p", "{}", 7).unwrap();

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
    fn rejects_path_traversal() {
        assert!(session_jsonl_path("..", "s").is_err());
        assert!(session_jsonl_path("p", "a/b").is_err());
        assert!(session_jsonl_path("p", "abc").is_ok());
    }
}
