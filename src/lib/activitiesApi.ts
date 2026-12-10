/**
 * Fork: API delle Attività (Progetto → Attività → Sessioni).
 * Wrapper dei comandi Tauri in `src-tauri/src/commands/activities.rs`.
 * Viene unito all'oggetto `api` in `api.ts`.
 */
import { apiCall } from './apiAdapter';

/** Stati possibili di un'attività */
export type ActivityStatus = 'todo' | 'in_progress' | 'waiting' | 'done';

export const ACTIVITY_STATUSES: ActivityStatus[] = ['todo', 'in_progress', 'waiting', 'done'];

/** Riepilogo (di sessione o di attività) generato da Claude */
export interface ActivitySummary {
  obiettivo: string;
  fatto: string[];
  da_fare: string[];
  file_toccati: string[];
  stato_suggerito: ActivityStatus;
}

export interface Activity {
  id: number;
  /** Nome della cartella in ~/.claude/projects */
  project_id: string;
  title: string;
  status: ActivityStatus;
  /** JSON del riepilogo aggregato: usa `parseActivitySummary` */
  summary: string | null;
  position: number;
  created_at: string;
  updated_at: string;
  /** Numero di sessioni assegnate */
  session_count: number;
}

/** Interpreta il JSON di un riepilogo; `null` se assente o non valido */
export function parseActivitySummary(summary: string | null | undefined): ActivitySummary | null {
  if (!summary) return null;
  try {
    const raw = JSON.parse(summary);
    if (!raw || typeof raw !== 'object') return null;
    const list = (v: unknown) => (Array.isArray(v) ? v.map(String) : []);
    const status = ACTIVITY_STATUSES.includes(raw.stato_suggerito)
      ? (raw.stato_suggerito as ActivityStatus)
      : 'in_progress';
    return {
      obiettivo: typeof raw.obiettivo === 'string' ? raw.obiettivo : '',
      fatto: list(raw.fatto),
      da_fare: list(raw.da_fare),
      file_toccati: list(raw.file_toccati),
      stato_suggerito: status,
    };
  } catch {
    return null;
  }
}

export interface SessionSummaryResult {
  session_id: string;
  /** JSON del riepilogo: usa `parseActivitySummary` */
  summary: string | null;
  /** true se rigenerato, false se il JSONL non era cambiato */
  updated: boolean;
}

export interface ActivitySummaryResult {
  /** Attività aggiornata, con il nuovo `summary` */
  activity: Activity;
  /** true se rigenerato, false se i riepiloghi delle sessioni non erano cambiati */
  updated: boolean;
  /** Sessioni assegnate all'attività */
  sessions_total: number;
  /** Sessioni con un riepilogo, cioè quelle usate */
  sessions_summarized: number;
}

/** Proposta di Claude per una sessione non assegnata (passo 4.2) */
export interface ActivitySuggestion {
  session_id: string;
  /** Attività esistente proposta */
  activity_id: number | null;
  /** Oppure titolo di una nuova attività (uguale per le sessioni da raggruppare) */
  new_title: string | null;
}

export const activitiesApi = {
  /** Chiede a Claude un'assegnazione per le sessioni non assegnate. Non scrive nulla. */
  async suggestActivities(projectId: string): Promise<ActivitySuggestion[]> {
    try {
      return await apiCall<ActivitySuggestion[]>('suggest_activities', { projectId });
    } catch (error) {
      console.error('Failed to suggest activities:', error);
      throw error;
    }
  },

  /** Id delle sessioni nuove o modificate dall'ultimo riepilogo, dalla più recente */
  async sessionsNeedingSummary(projectId: string): Promise<string[]> {
    try {
      return await apiCall<string[]>('sessions_needing_summary', { projectId });
    } catch (error) {
      console.error('Failed to list sessions needing summary:', error);
      throw error;
    }
  },

  /**
   * Unisce i riepiloghi delle sessioni dell'attività in quello dell'attività.
   * Non rigenera se i riepiloghi di partenza non sono cambiati, salvo `force`.
   */
  async summarizeActivity(activityId: number, force = false): Promise<ActivitySummaryResult> {
    try {
      return await apiCall<ActivitySummaryResult>('summarize_activity', { activityId, force });
    } catch (error) {
      console.error('Failed to summarize activity:', error);
      throw error;
    }
  },

  /**
   * Riassume una sessione con `claude -p` (modello economico) e salva il risultato.
   * Se il JSONL non è cambiato restituisce il riepilogo salvato, salvo `force`.
   */
  async summarizeSession(projectId: string, sessionId: string, force = false): Promise<SessionSummaryResult> {
    try {
      return await apiCall<SessionSummaryResult>('summarize_session', { projectId, sessionId, force });
    } catch (error) {
      console.error('Failed to summarize session:', error);
      throw error;
    }
  },

  /** Attività di un progetto, ordinate per posizione */
  async listActivities(projectId: string): Promise<Activity[]> {
    try {
      return await apiCall<Activity[]>('list_activities', { projectId });
    } catch (error) {
      console.error('Failed to list activities:', error);
      throw error;
    }
  },

  /** Crea un'attività in fondo alla lista del progetto */
  async createActivity(projectId: string, title: string, status?: ActivityStatus): Promise<Activity> {
    try {
      return await apiCall<Activity>('create_activity', { projectId, title, status: status ?? null });
    } catch (error) {
      console.error('Failed to create activity:', error);
      throw error;
    }
  },

  async renameActivity(id: number, title: string): Promise<Activity> {
    try {
      return await apiCall<Activity>('rename_activity', { id, title });
    } catch (error) {
      console.error('Failed to rename activity:', error);
      throw error;
    }
  },

  /** Elimina l'attività; le sue sessioni tornano "non assegnate" */
  async deleteActivity(id: number): Promise<void> {
    try {
      return await apiCall<void>('delete_activity', { id });
    } catch (error) {
      console.error('Failed to delete activity:', error);
      throw error;
    }
  },

  async updateActivityStatus(id: number, status: ActivityStatus): Promise<Activity> {
    try {
      return await apiCall<Activity>('update_activity_status', { id, status });
    } catch (error) {
      console.error('Failed to update activity status:', error);
      throw error;
    }
  },

  /** Collega una sessione a un'attività, o la scollega con `null` */
  async assignSession(sessionId: string, activityId: number | null): Promise<void> {
    try {
      return await apiCall<void>('assign_session', { sessionId, activityId });
    } catch (error) {
      console.error('Failed to assign session:', error);
      throw error;
    }
  },
};
