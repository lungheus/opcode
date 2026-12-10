//! Attività: organizzazione Progetto → Attività → Sessioni.
//!
//! I dati stanno solo in `agents.db`; i JSONL di Claude Code restano di sola lettura.

use rusqlite::{Connection, Result as SqliteResult};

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
}
