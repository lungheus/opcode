//! Attività: organizzazione Progetto → Attività → Sessioni.
//!
//! I dati stanno solo in `agents.db`; i JSONL di Claude Code restano di sola lettura.

use rusqlite::{params, Connection, OptionalExtension, Result as SqliteResult};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::agents::AgentDb;

/// Stati ammessi per un'attività.
pub const ACTIVITY_STATUSES: [&str; 4] = ["todo", "in_progress", "waiting", "done"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Activity {
    pub id: i64,
    pub project_id: String,
    pub title: String,
    pub status: String,
    /// JSON del riepilogo aggregato (fase 3)
    pub summary: Option<String>,
    pub position: i64,
    pub created_at: String,
    pub updated_at: String,
    /// Numero di sessioni assegnate (calcolato)
    pub session_count: i64,
}

const ACTIVITY_SELECT: &str = "SELECT a.id, a.project_id, a.title, a.status, a.summary, a.position,
        a.created_at, a.updated_at,
        (SELECT COUNT(*) FROM session_meta s WHERE s.activity_id = a.id) AS session_count
     FROM activities a";

fn row_to_activity(row: &rusqlite::Row) -> SqliteResult<Activity> {
    Ok(Activity {
        id: row.get(0)?,
        project_id: row.get(1)?,
        title: row.get(2)?,
        status: row.get(3)?,
        summary: row.get(4)?,
        position: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
        session_count: row.get(8)?,
    })
}

fn validate_title(title: &str) -> Result<String, String> {
    let t = title.trim();
    if t.is_empty() {
        return Err("Il titolo dell'attività non può essere vuoto".into());
    }
    Ok(t.to_string())
}

fn validate_status(status: &str) -> Result<(), String> {
    if ACTIVITY_STATUSES.contains(&status) {
        Ok(())
    } else {
        Err(format!("Stato non valido: '{}'", status))
    }
}

// --- Logica su &Connection (testabile senza Tauri) ---

pub fn get_activity_db(conn: &Connection, id: i64) -> Result<Activity, String> {
    conn.query_row(
        &format!("{} WHERE a.id = ?1", ACTIVITY_SELECT),
        params![id],
        row_to_activity,
    )
    .optional()
    .map_err(|e| e.to_string())?
    .ok_or_else(|| format!("Attività {} non trovata", id))
}

pub fn list_activities_db(conn: &Connection, project_id: &str) -> Result<Vec<Activity>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "{} WHERE a.project_id = ?1 ORDER BY a.position, a.id",
            ACTIVITY_SELECT
        ))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![project_id], row_to_activity)
        .map_err(|e| e.to_string())?;
    rows.collect::<SqliteResult<Vec<_>>>()
        .map_err(|e| e.to_string())
}

pub fn create_activity_db(
    conn: &Connection,
    project_id: &str,
    title: &str,
    status: Option<&str>,
) -> Result<Activity, String> {
    let title = validate_title(title)?;
    let status = status.unwrap_or("todo");
    validate_status(status)?;
    conn.execute(
        "INSERT INTO activities (project_id, title, status, position)
         VALUES (?1, ?2, ?3,
                 (SELECT COALESCE(MAX(position), -1) + 1 FROM activities WHERE project_id = ?1))",
        params![project_id, title, status],
    )
    .map_err(|e| e.to_string())?;
    get_activity_db(conn, conn.last_insert_rowid())
}

pub fn rename_activity_db(conn: &Connection, id: i64, title: &str) -> Result<Activity, String> {
    let title = validate_title(title)?;
    let n = conn
        .execute(
            "UPDATE activities SET title = ?1 WHERE id = ?2",
            params![title, id],
        )
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err(format!("Attività {} non trovata", id));
    }
    get_activity_db(conn, id)
}

pub fn update_activity_status_db(
    conn: &Connection,
    id: i64,
    status: &str,
) -> Result<Activity, String> {
    validate_status(status)?;
    let n = conn
        .execute(
            "UPDATE activities SET status = ?1 WHERE id = ?2",
            params![status, id],
        )
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err(format!("Attività {} non trovata", id));
    }
    get_activity_db(conn, id)
}

/// Elimina l'attività. Le sessioni collegate tornano "non assegnate":
/// lo facciamo a mano perché `PRAGMA foreign_keys` non è attivo.
pub fn delete_activity_db(conn: &mut Connection, id: i64) -> Result<(), String> {
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    tx.execute(
        "UPDATE session_meta SET activity_id = NULL WHERE activity_id = ?1",
        params![id],
    )
    .map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM activities WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())
}

/// Collega una sessione a un'attività (o la scollega con `None`).
/// Il `project_id` della sessione si ricava dall'attività.
pub fn assign_session_db(
    conn: &Connection,
    session_id: &str,
    activity_id: Option<i64>,
) -> Result<(), String> {
    match activity_id {
        None => {
            conn.execute(
                "UPDATE session_meta SET activity_id = NULL WHERE session_id = ?1",
                params![session_id],
            )
            .map_err(|e| e.to_string())?;
        }
        Some(aid) => {
            let activity = get_activity_db(conn, aid)?;
            let existing_project: Option<String> = conn
                .query_row(
                    "SELECT project_id FROM session_meta WHERE session_id = ?1",
                    params![session_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if let Some(p) = existing_project {
                if p != activity.project_id {
                    return Err(
                        "La sessione appartiene a un altro progetto rispetto all'attività".into(),
                    );
                }
            }
            conn.execute(
                "INSERT INTO session_meta (session_id, project_id, activity_id)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(session_id) DO UPDATE SET activity_id = excluded.activity_id",
                params![session_id, activity.project_id, aid],
            )
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

// --- Comandi Tauri ---

#[tauri::command]
pub async fn list_activities(
    db: State<'_, AgentDb>,
    project_id: String,
) -> Result<Vec<Activity>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    list_activities_db(&conn, &project_id)
}

#[tauri::command]
pub async fn create_activity(
    db: State<'_, AgentDb>,
    project_id: String,
    title: String,
    status: Option<String>,
) -> Result<Activity, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    create_activity_db(&conn, &project_id, &title, status.as_deref())
}

#[tauri::command]
pub async fn rename_activity(
    db: State<'_, AgentDb>,
    id: i64,
    title: String,
) -> Result<Activity, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    rename_activity_db(&conn, id, &title)
}

#[tauri::command]
pub async fn delete_activity(db: State<'_, AgentDb>, id: i64) -> Result<(), String> {
    let mut conn = db.0.lock().map_err(|e| e.to_string())?;
    delete_activity_db(&mut conn, id)
}

#[tauri::command]
pub async fn update_activity_status(
    db: State<'_, AgentDb>,
    id: i64,
    status: String,
) -> Result<Activity, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    update_activity_status_db(&conn, id, &status)
}

#[tauri::command]
pub async fn assign_session(
    db: State<'_, AgentDb>,
    session_id: String,
    activity_id: Option<i64>,
) -> Result<(), String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    assign_session_db(&conn, &session_id, activity_id)
}

/// Crea (se mancano) le tabelle `activities` e `session_meta`.
/// Migrazione solo additiva: non tocca dati esistenti.
pub fn init_activities_tables(conn: &Connection) -> SqliteResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS activities (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            project_id TEXT NOT NULL,
            title TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'todo',
            summary TEXT,
            position INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE INDEX IF NOT EXISTS idx_activities_project
            ON activities(project_id);

        CREATE TRIGGER IF NOT EXISTS update_activity_timestamp
            AFTER UPDATE ON activities
            FOR EACH ROW
            WHEN NEW.updated_at = OLD.updated_at
            BEGIN
                UPDATE activities SET updated_at = CURRENT_TIMESTAMP WHERE id = NEW.id;
            END;

        CREATE TABLE IF NOT EXISTS session_meta (
            session_id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL,
            activity_id INTEGER REFERENCES activities(id) ON DELETE SET NULL,
            custom_title TEXT,
            summary TEXT,
            jsonl_mtime INTEGER
        );

        CREATE INDEX IF NOT EXISTS idx_session_meta_project
            ON session_meta(project_id);
        CREATE INDEX IF NOT EXISTS idx_session_meta_activity
            ON session_meta(activity_id);",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_is_idempotent_and_creates_tables() {
        let conn = Connection::open_in_memory().unwrap();
        init_activities_tables(&conn).unwrap();
        init_activities_tables(&conn).unwrap();

        conn.execute(
            "INSERT INTO activities (project_id, title) VALUES ('p', 'Refactor login')",
            [],
        )
        .unwrap();
        let (status, position): (String, i64) = conn
            .query_row(
                "SELECT status, position FROM activities WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(status, "todo");
        assert_eq!(position, 0);

        conn.execute(
            "INSERT INTO session_meta (session_id, project_id, activity_id) VALUES ('s1', 'p', 1)",
            [],
        )
        .unwrap();
        let activity_id: Option<i64> = conn
            .query_row(
                "SELECT activity_id FROM session_meta WHERE session_id = 's1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(activity_id, Some(1));
    }

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_activities_tables(&conn).unwrap();
        conn
    }

    #[test]
    fn create_list_rename_status() {
        let conn = db();
        let a = create_activity_db(&conn, "p", "  Login  ", None).unwrap();
        let b = create_activity_db(&conn, "p", "Deploy", Some("waiting")).unwrap();
        create_activity_db(&conn, "altro", "X", None).unwrap();
        assert_eq!(a.title, "Login");
        assert_eq!((a.position, b.position), (0, 1));
        assert_eq!(b.status, "waiting");

        let list = list_activities_db(&conn, "p").unwrap();
        assert_eq!(list.iter().map(|x| x.id).collect::<Vec<_>>(), vec![a.id, b.id]);

        assert_eq!(rename_activity_db(&conn, a.id, "Auth").unwrap().title, "Auth");
        assert!(rename_activity_db(&conn, a.id, "   ").is_err());
        assert_eq!(
            update_activity_status_db(&conn, a.id, "done").unwrap().status,
            "done"
        );
        assert!(update_activity_status_db(&conn, a.id, "boh").is_err());
        assert!(create_activity_db(&conn, "p", "Y", Some("boh")).is_err());
        assert!(rename_activity_db(&conn, 999, "Z").is_err());
    }

    #[test]
    fn assign_and_delete() {
        let mut conn = db();
        let a = create_activity_db(&conn, "p", "A", None).unwrap();
        let other = create_activity_db(&conn, "q", "B", None).unwrap();

        assign_session_db(&conn, "s1", Some(a.id)).unwrap();
        assign_session_db(&conn, "s2", Some(a.id)).unwrap();
        assert_eq!(get_activity_db(&conn, a.id).unwrap().session_count, 2);

        // Non si sposta una sessione tra progetti
        assert!(assign_session_db(&conn, "s1", Some(other.id)).is_err());
        // Attività inesistente
        assert!(assign_session_db(&conn, "s3", Some(999)).is_err());

        assign_session_db(&conn, "s2", None).unwrap();
        assert_eq!(get_activity_db(&conn, a.id).unwrap().session_count, 1);
        // Scollegare una sessione mai vista non è un errore
        assign_session_db(&conn, "mai-vista", None).unwrap();

        delete_activity_db(&mut conn, a.id).unwrap();
        assert!(get_activity_db(&conn, a.id).is_err());
        let aid: Option<i64> = conn
            .query_row(
                "SELECT activity_id FROM session_meta WHERE session_id = 's1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(aid, None);
    }
}
