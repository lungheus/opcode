/**
 * Fork: funzioni condivise dai componenti delle Attività.
 */
import { truncateText, getFirstLine } from "@/lib/date-utils";
import { parseActivitySummary, type Activity, type ActivityStatus, type Session } from "@/lib/api";

/**
 * Stato suggerito dal riepilogo, solo se diverso da quello reale.
 * È un suggerimento: lo stato reale lo cambia solo l'utente.
 */
export function suggestedStatus(activity: Activity): ActivityStatus | null {
  const s = parseActivitySummary(activity.summary)?.stato_suggerito;
  return s && s !== activity.status ? s : null;
}

export const ACTIVITY_STATUS_LABELS: Record<ActivityStatus, string> = {
  todo: "Da fare",
  in_progress: "In corso",
  waiting: "In attesa",
  done: "Chiuse",
};

/** Etichetta al singolare, per menu e badge */
export const ACTIVITY_STATUS_SINGULAR: Record<ActivityStatus, string> = {
  todo: "Da fare",
  in_progress: "In corso",
  waiting: "In attesa",
  done: "Chiusa",
};

export const STATUS_ORDER: ActivityStatus[] = ["todo", "in_progress", "waiting", "done"];

/** `CURRENT_TIMESTAMP` di SQLite è UTC senza fuso: "YYYY-MM-DD HH:MM:SS" */
export function parseSqliteDate(value: string): Date {
  return new Date(value.includes("T") ? value : value.replace(" ", "T") + "Z");
}

export function formatDate(date: Date): string {
  if (isNaN(date.getTime())) return "";
  return date.toLocaleDateString("it-IT", { day: "numeric", month: "short", year: "numeric" });
}

export function sessionDate(session: Session): Date {
  return session.message_timestamp
    ? new Date(session.message_timestamp)
    : new Date(session.created_at * 1000);
}

export function sessionTitle(session: Session): string {
  if (session.custom_title) return session.custom_title;
  if (session.first_message) return truncateText(getFirstLine(session.first_message), 90);
  return `Sessione ${session.id.slice(-8)}`;
}

/** Branch da mostrare: `HEAD` (detached) non dice nulla */
export function displayBranch(session: Session): string | null {
  return session.git_branch && session.git_branch !== "HEAD" ? session.git_branch : null;
}

/**
 * Branch troppo generici per dire a quale attività appartiene una sessione:
 * `HEAD` (detached o cartella fuori da un repo) e i branch principali.
 */
const GENERIC_BRANCHES = new Set(["HEAD", "main", "master", "develop", "dev"]);

/**
 * Proposte di assegnazione (passo 4.1): per ogni sessione non assegnata,
 * le attività che hanno già sessioni sullo stesso branch git.
 * `dismissed` contiene le coppie scartate dall'utente ("sessionId:activityId").
 */
export function branchProposals(
  sessions: Session[],
  dismissed: Set<string> = new Set()
): Map<string, number[]> {
  const byBranch = new Map<string, Set<number>>();
  for (const s of sessions) {
    if (s.activity_id == null || !s.git_branch || GENERIC_BRANCHES.has(s.git_branch)) continue;
    if (!byBranch.has(s.git_branch)) byBranch.set(s.git_branch, new Set());
    byBranch.get(s.git_branch)!.add(s.activity_id);
  }

  const proposals = new Map<string, number[]>();
  for (const s of sessions) {
    if (s.activity_id != null || !s.git_branch) continue;
    const ids = [...(byBranch.get(s.git_branch) ?? [])].filter(
      (id) => !dismissed.has(`${s.id}:${id}`)
    );
    if (ids.length > 0) proposals.set(s.id, ids);
  }
  return proposals;
}

export function byDateDesc(a: Session, b: Session): number {
  return sessionDate(b).getTime() - sessionDate(a).getTime();
}
