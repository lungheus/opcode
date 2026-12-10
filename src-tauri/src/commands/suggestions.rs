//! "Suggerisci attività" (passo 4.2): Claude propone un'assegnazione per ogni
//! sessione non assegnata (attività esistente o nuova). Non scrive nulla:
//! è il frontend ad applicare ciò che l'utente conferma.

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tauri::{AppHandle, State};

use super::activities::list_activities_db;
use super::agents::AgentDb;
use super::summaries::{
    claude_result_text, extract_json_object, run_claude, summary_workdir, InFlightGuard,
    SummaryData,
};

/// Sessioni (le più recenti) inviate al massimo in una richiesta.
const MAX_SUGGEST_SESSIONS: usize = 150;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ActivitySuggestion {
    pub session_id: String,
    /// Attività esistente proposta
    pub activity_id: Option<i64>,
    /// Oppure titolo di una nuova attività (uguale per sessioni da raggruppare)
    pub new_title: Option<String>,
}

/// Sessione non assegnata con il suo riepilogo.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub session_id: String,
    pub summary: SummaryData,
}

/// Sessioni del progetto senza attività ma con un riepilogo, dalla più recente.
pub fn unassigned_candidates(conn: &Connection, project_id: &str) -> rusqlite::Result<Vec<Candidate>> {
    let mut stmt = conn.prepare(
        "SELECT session_id, summary FROM session_meta
         WHERE project_id = ?1 AND activity_id IS NULL AND summary IS NOT NULL
         ORDER BY COALESCE(jsonl_mtime, 0) DESC
         LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![project_id, MAX_SUGGEST_SESSIONS as i64], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (session_id, json) = row?;
        if let Ok(summary) = serde_json::from_str::<SummaryData>(&json) {
            out.push(Candidate { session_id, summary });
        }
    }
    Ok(out)
}

fn short(s: &str, max: usize) -> String {
    let s = s.replace('\n', " ");
    if s.chars().count() <= max {
        s
    } else {
        format!("{}…", s.chars().take(max).collect::<String>())
    }
}

fn build_prompt() -> String {
    "Organizzi le sessioni di lavoro di Claude Code di un progetto in attività (filoni di lavoro). \
Riceverai le attività esistenti (A<id>) e le sessioni da assegnare (S<n>) con il loro riepilogo. \
Per ogni sessione scegli:\n\
- un'attività esistente se riguarda chiaramente lo stesso lavoro;\n\
- altrimenti una nuova attività: dai lo STESSO titolo a tutte le sessioni dello stesso filone, \
così finiscono insieme. Titoli brevi (massimo 6 parole), in italiano, che descrivono il lavoro;\n\
- nessuna assegnazione se è una domanda isolata che non appartiene a nessun filone.\n\
Non creare un'attività per ogni sessione: raggruppa quando ha senso.\n\
Rispondi SOLO con un oggetto JSON valido, senza testo prima o dopo e senza blocchi di codice:\n\
{\"assegnazioni\": [{\"sessione\": \"S1\", \"attivita\": \"A12\"}, {\"sessione\": \"S2\", \"nuova\": \"Titolo\"}, {\"sessione\": \"S3\"}]}\n\
Dati:"
        .to_string()
}

fn build_input(activities: &[(i64, String, Option<String>)], candidates: &[Candidate]) -> String {
    let mut out = String::from("ATTIVITÀ ESISTENTI:\n");
    if activities.is_empty() {
        out.push_str("(nessuna)\n");
    }
    for (id, title, obiettivo) in activities {
        out.push_str(&format!("A{} | {}", id, short(title, 80)));
        if let Some(o) = obiettivo.as_deref().filter(|o| !o.is_empty()) {
            out.push_str(&format!(" | {}", short(o, 200)));
        }
        out.push('\n');
    }
    out.push_str("\nSESSIONI DA ASSEGNARE:\n");
    for (i, c) in candidates.iter().enumerate() {
        let s = &c.summary;
        out.push_str(&format!("S{} | {}", i + 1, short(&s.obiettivo, 200)));
        if !s.fatto.is_empty() {
            let fatto: Vec<String> = s.fatto.iter().take(3).map(|f| short(f, 100)).collect();
            out.push_str(&format!(" | fatto: {}", fatto.join("; ")));
        }
        if !s.file_toccati.is_empty() {
            let files: Vec<&str> = s.file_toccati.iter().take(5).map(String::as_str).collect();
            out.push_str(&format!(" | file: {}", files.join(", ")));
        }
        out.push('\n');
    }
    out
}

#[derive(Deserialize)]
struct RawResponse {
    #[serde(default)]
    assegnazioni: Vec<RawAssignment>,
}

#[derive(Deserialize)]
struct RawAssignment {
    sessione: Option<String>,
    attivita: Option<serde_json::Value>,
    nuova: Option<String>,
}

/// Dalla risposta di Claude alle proposte valide: ignora riferimenti
/// sconosciuti, attività di altri progetti e sessioni ripetute.
pub fn parse_suggestions(
    text: &str,
    candidates: &[Candidate],
    activity_ids: &[i64],
) -> Result<Vec<ActivitySuggestion>, String> {
    let raw: RawResponse = serde_json::from_str(extract_json_object(text)?)
        .map_err(|e| format!("Proposte non valide: {}", e))?;

    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for a in raw.assegnazioni {
        let Some(n) = a
            .sessione
            .as_deref()
            .and_then(|s| s.trim().trim_start_matches(['S', 's']).parse::<usize>().ok())
        else {
            continue;
        };
        let Some(candidate) = n.checked_sub(1).and_then(|i| candidates.get(i)) else {
            continue;
        };
        if !seen.insert(candidate.session_id.clone()) {
            continue;
        }

        let activity_id = a.attivita.as_ref().and_then(|v| match v {
            serde_json::Value::String(s) => s.trim().trim_start_matches(['A', 'a']).parse::<i64>().ok(),
            serde_json::Value::Number(n) => n.as_i64(),
            _ => None,
        });
        let new_title = a
            .nuova
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .map(|t| short(&t, 80));

        if let Some(id) = activity_id.filter(|id| activity_ids.contains(id)) {
            out.push(ActivitySuggestion {
                session_id: candidate.session_id.clone(),
                activity_id: Some(id),
                new_title: None,
            });
        } else if let Some(title) = new_title {
            out.push(ActivitySuggestion {
                session_id: candidate.session_id.clone(),
                activity_id: None,
                new_title: Some(title),
            });
        }
    }
    Ok(out)
}

/// Chiede a Claude un'assegnazione per le sessioni non assegnate del progetto
/// (solo quelle con un riepilogo). Restituisce proposte, non scrive nulla.
#[tauri::command]
pub async fn suggest_activities(
    app: AppHandle,
    db: State<'_, AgentDb>,
    project_id: String,
) -> Result<Vec<ActivitySuggestion>, String> {
    let (candidates, activities) = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        let candidates = unassigned_candidates(&conn, &project_id).map_err(|e| e.to_string())?;
        let activities: Vec<(i64, String, Option<String>)> = list_activities_db(&conn, &project_id)?
            .into_iter()
            .map(|a| {
                let obiettivo = a
                    .summary
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<SummaryData>(s).ok())
                    .map(|s| s.obiettivo);
                (a.id, a.title, obiettivo)
            })
            .collect();
        (candidates, activities)
    };

    if candidates.is_empty() {
        return Ok(Vec::new());
    }

    let _guard = InFlightGuard::acquire(&format!("suggest:{}", project_id))
        .ok_or("Suggerimenti già in corso per questo progetto")?;

    let claude_path = crate::claude_binary::find_claude_binary(&app)?;
    let workdir = summary_workdir(&app)?;
    let stdout = run_claude(
        &claude_path,
        &workdir,
        &build_prompt(),
        &build_input(&activities, &candidates),
    )
    .await?;
    let text = claude_result_text(&stdout)?;
    let ids: Vec<i64> = activities.iter().map(|(id, _, _)| *id).collect();
    let suggestions = parse_suggestions(&text, &candidates, &ids)?;

    let new_groups: HashMap<&str, usize> = suggestions
        .iter()
        .filter_map(|s| s.new_title.as_deref())
        .fold(HashMap::new(), |mut m, t| {
            *m.entry(t).or_default() += 1;
            m
        });
    log::info!(
        "Suggerimenti per {}: {} proposte, {} nuove attività",
        project_id,
        suggestions.len(),
        new_groups.len()
    );
    Ok(suggestions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::activities::{assign_session_db, create_activity_db, init_activities_tables};
    use crate::commands::summaries::store_summary;

    fn cand(id: &str, obiettivo: &str) -> Candidate {
        Candidate {
            session_id: id.into(),
            summary: SummaryData { obiettivo: obiettivo.into(), ..Default::default() },
        }
    }

    #[test]
    fn parses_and_validates_suggestions() {
        let candidates = vec![cand("s1", "a"), cand("s2", "b"), cand("s3", "c"), cand("s4", "d")];
        let text = r#"```json
{"assegnazioni":[
  {"sessione":"S1","attivita":"A7"},
  {"sessione":"S2","nuova":"  Import Excel  "},
  {"sessione":"S3"},
  {"sessione":"S4","attivita":"A99","nuova":"Fallback"},
  {"sessione":"S1","attivita":"A8"},
  {"sessione":"S9","attivita":"A7"},
  {"sessione":"boh","nuova":"x"},
  {"sessione":"S0","nuova":"x"}
]}
```"#;
        let got = parse_suggestions(text, &candidates, &[7, 8]).unwrap();
        assert_eq!(
            got,
            vec![
                ActivitySuggestion { session_id: "s1".into(), activity_id: Some(7), new_title: None },
                ActivitySuggestion { session_id: "s2".into(), activity_id: None, new_title: Some("Import Excel".into()) },
                ActivitySuggestion { session_id: "s4".into(), activity_id: None, new_title: Some("Fallback".into()) },
            ]
        );
        assert!(parse_suggestions("niente", &candidates, &[]).is_err());
    }

    #[test]
    fn candidates_are_unassigned_with_summary() {
        let conn = Connection::open_in_memory().unwrap();
        init_activities_tables(&conn).unwrap();
        let a = create_activity_db(&conn, "p", "A", None).unwrap();
        store_summary(&conn, "old", "p", Some(r#"{"obiettivo":"vecchia"}"#), 1).unwrap();
        store_summary(&conn, "new", "p", Some(r#"{"obiettivo":"nuova"}"#), 2).unwrap();
        store_summary(&conn, "empty", "p", None, 3).unwrap();
        store_summary(&conn, "assigned", "p", Some("{}"), 4).unwrap();
        assign_session_db(&conn, "assigned", Some(a.id)).unwrap();
        store_summary(&conn, "other", "q", Some("{}"), 5).unwrap();

        let c = unassigned_candidates(&conn, "p").unwrap();
        let ids: Vec<&str> = c.iter().map(|c| c.session_id.as_str()).collect();
        assert_eq!(ids, vec!["new", "old"]);
        assert_eq!(c[0].summary.obiettivo, "nuova");

        let input = build_input(&[(a.id, "A".into(), Some("obj".into()))], &c);
        assert!(input.contains(&format!("A{} | A | obj", a.id)));
        assert!(input.contains("S1 | nuova"));
        assert!(input.contains("S2 | vecchia"));
    }
}
