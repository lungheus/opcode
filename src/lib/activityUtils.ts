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

export function byDateDesc(a: Session, b: Session): number {
  return sessionDate(b).getTime() - sessionDate(a).getTime();
}
