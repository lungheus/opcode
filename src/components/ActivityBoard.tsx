/**
 * Fork: kanban delle attività di un progetto.
 * 4 colonne per stato più "Non assegnate" con le sessioni senza attività.
 */
import React, { useCallback, useEffect, useMemo, useState } from "react";
import { GitBranch, Layers, Loader2, MessageSquare, Plus, X } from "lucide-react";
import { Card } from "@/components/ui/card";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import { cn } from "@/lib/utils";
import { truncateText, getFirstLine } from "@/lib/date-utils";
import {
  api,
  parseActivitySummary,
  type Activity,
  type ActivityStatus,
  type Session,
} from "@/lib/api";

export const ACTIVITY_STATUS_LABELS: Record<ActivityStatus, string> = {
  todo: "Da fare",
  in_progress: "In corso",
  waiting: "In attesa",
  done: "Chiuse",
};

const STATUS_ORDER: ActivityStatus[] = ["todo", "in_progress", "waiting", "done"];

/** Quante sessioni non assegnate mostrare prima di "Mostra altre" */
const UNASSIGNED_PAGE = 30;

interface ActivityBoardProps {
  /** Nome della cartella del progetto in ~/.claude/projects */
  projectId: string;
  /** Sessioni del progetto (da `getProjectSessions`) */
  sessions: Session[];
  /** Click su una card attività (dettaglio: passo 2.2) */
  onActivityClick?: (activity: Activity) => void;
  /** Click su una sessione non assegnata */
  onSessionClick?: (session: Session) => void;
  className?: string;
}

/** `CURRENT_TIMESTAMP` di SQLite è UTC senza fuso: "YYYY-MM-DD HH:MM:SS" */
function parseSqliteDate(value: string): Date {
  return new Date(value.includes("T") ? value : value.replace(" ", "T") + "Z");
}

function formatDate(date: Date): string {
  if (isNaN(date.getTime())) return "";
  return date.toLocaleDateString("it-IT", { day: "numeric", month: "short", year: "numeric" });
}

function sessionDate(session: Session): Date {
  return session.message_timestamp
    ? new Date(session.message_timestamp)
    : new Date(session.created_at * 1000);
}

export function sessionTitle(session: Session): string {
  if (session.custom_title) return session.custom_title;
  if (session.first_message) return truncateText(getFirstLine(session.first_message), 90);
  return `Sessione ${session.id.slice(-8)}`;
}

function summaryExcerpt(activity: Activity): string | null {
  const summary = parseActivitySummary(activity.summary);
  if (!summary) return null;
  const text = summary.obiettivo || summary.fatto[0] || summary.da_fare[0];
  return text ? truncateText(text, 140) : null;
}

const ActivityCard: React.FC<{ activity: Activity; onClick?: () => void }> = ({
  activity,
  onClick,
}) => {
  const excerpt = summaryExcerpt(activity);
  return (
    <Card
      className={cn(
        "p-3 transition-all duration-200",
        onClick && "cursor-pointer hover:bg-accent/50"
      )}
      onClick={onClick}
    >
      <p className="text-body-small font-medium break-words">{activity.title}</p>
      {excerpt ? (
        <p className="text-caption text-muted-foreground line-clamp-3 mt-1">{excerpt}</p>
      ) : (
        <p className="text-caption text-muted-foreground/60 italic mt-1">Nessun riepilogo</p>
      )}
      <div className="flex items-center justify-between pt-2 mt-2 border-t text-caption text-muted-foreground">
        <span className="inline-flex items-center gap-1">
          <MessageSquare className="h-3 w-3" />
          {activity.session_count} {activity.session_count === 1 ? "sessione" : "sessioni"}
        </span>
        <span>{formatDate(parseSqliteDate(activity.updated_at))}</span>
      </div>
    </Card>
  );
};

const SessionCard: React.FC<{ session: Session; onClick?: () => void }> = ({
  session,
  onClick,
}) => (
  <Card
    className={cn(
      "p-3 transition-all duration-200",
      onClick && "cursor-pointer hover:bg-accent/50"
    )}
    onClick={onClick}
  >
    <p className="text-caption line-clamp-2 break-words">{sessionTitle(session)}</p>
    <div className="flex items-center justify-between gap-2 pt-2 mt-2 border-t text-caption text-muted-foreground">
      <span className="shrink-0">{formatDate(sessionDate(session))}</span>
      {session.git_branch && session.git_branch !== "HEAD" && (
        <span className="inline-flex items-center gap-1 min-w-0 font-mono">
          <GitBranch className="h-3 w-3 shrink-0" />
          <span className="truncate">{session.git_branch}</span>
        </span>
      )}
    </div>
  </Card>
);

const Column: React.FC<{
  title: string;
  count: number;
  action?: React.ReactNode;
  children: React.ReactNode;
}> = ({ title, count, action, children }) => (
  <div className="flex flex-col min-w-[240px] w-[240px] shrink-0 rounded-lg bg-muted/30 border">
    <div className="flex items-center justify-between px-3 py-2 border-b">
      <div className="flex items-center gap-2">
        <span className="text-body-small font-medium">{title}</span>
        <Badge variant="secondary">{count}</Badge>
      </div>
      {action}
    </div>
    <div className="flex-1 overflow-y-auto p-2 space-y-2 max-h-[calc(100vh-260px)]">
      {children}
    </div>
  </div>
);

/**
 * ActivityBoard: kanban Progetto → Attività → Sessioni.
 *
 * @example
 * <ActivityBoard projectId={project.id} sessions={sessions} />
 */
export const ActivityBoard: React.FC<ActivityBoardProps> = ({
  projectId,
  sessions,
  onActivityClick,
  onSessionClick,
  className,
}) => {
  const [activities, setActivities] = useState<Activity[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [newTitle, setNewTitle] = useState("");
  const [unassignedLimit, setUnassignedLimit] = useState(UNASSIGNED_PAGE);

  const loadActivities = useCallback(async () => {
    try {
      setLoading(true);
      setError(null);
      setActivities(await api.listActivities(projectId));
    } catch (err) {
      setError(`Impossibile caricare le attività: ${err}`);
    } finally {
      setLoading(false);
    }
  }, [projectId]);

  useEffect(() => {
    loadActivities();
  }, [loadActivities]);

  const byStatus = useMemo(() => {
    const groups: Record<ActivityStatus, Activity[]> = {
      todo: [],
      in_progress: [],
      waiting: [],
      done: [],
    };
    for (const a of activities) (groups[a.status] ?? groups.todo).push(a);
    return groups;
  }, [activities]);

  const unassigned = useMemo(
    () =>
      sessions
        .filter((s) => s.activity_id == null)
        .sort((a, b) => sessionDate(b).getTime() - sessionDate(a).getTime()),
    [sessions]
  );

  const handleCreate = async () => {
    const title = newTitle.trim();
    if (!title) return;
    try {
      const created = await api.createActivity(projectId, title);
      setActivities((prev) => [...prev, created]);
      setNewTitle("");
      setCreating(false);
    } catch (err) {
      setError(`Impossibile creare l'attività: ${err}`);
    }
  };

  const cancelCreate = () => {
    setCreating(false);
    setNewTitle("");
  };

  return (
    <div className={cn("space-y-3", className)}>
      {error && (
        <div className="rounded-lg border border-destructive/50 bg-destructive/10 p-3 text-xs text-destructive">
          {error}
        </div>
      )}

      {loading ? (
        <div className="flex items-center justify-center py-8">
          <Loader2 className="h-6 w-6 animate-spin text-muted-foreground" />
        </div>
      ) : (
        <div className="flex gap-3 overflow-x-auto pb-2">
          <Column title="Non assegnate" count={unassigned.length}>
            {unassigned.length === 0 && (
              <p className="text-caption text-muted-foreground/60 italic px-1">
                Tutte le sessioni sono assegnate
              </p>
            )}
            {unassigned.slice(0, unassignedLimit).map((s) => (
              <SessionCard
                key={s.id}
                session={s}
                onClick={onSessionClick ? () => onSessionClick(s) : undefined}
              />
            ))}
            {unassigned.length > unassignedLimit && (
              <Button
                variant="ghost"
                size="sm"
                className="w-full"
                onClick={() => setUnassignedLimit((n) => n + UNASSIGNED_PAGE)}
              >
                Mostra altre ({unassigned.length - unassignedLimit})
              </Button>
            )}
          </Column>

          {STATUS_ORDER.map((status) => (
            <Column
              key={status}
              title={ACTIVITY_STATUS_LABELS[status]}
              count={byStatus[status].length}
              action={
                status === "todo" && !creating ? (
                  <Button
                    variant="ghost"
                    size="icon"
                    className="h-7 w-7"
                    title="Nuova attività"
                    onClick={() => setCreating(true)}
                  >
                    <Plus className="h-4 w-4" />
                  </Button>
                ) : undefined
              }
            >
              {status === "todo" && creating && (
                <div className="flex items-center gap-1">
                  <Input
                    autoFocus
                    value={newTitle}
                    placeholder="Titolo attività"
                    className="h-8 text-sm"
                    onChange={(e) => setNewTitle(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") handleCreate();
                      if (e.key === "Escape") cancelCreate();
                    }}
                  />
                  <Button variant="ghost" size="icon" className="h-8 w-8 shrink-0" onClick={cancelCreate}>
                    <X className="h-4 w-4" />
                  </Button>
                </div>
              )}
              {byStatus[status].length === 0 && !(status === "todo" && creating) && (
                <div className="flex flex-col items-center gap-1 py-4 text-caption text-muted-foreground/60">
                  <Layers className="h-4 w-4" />
                  Nessuna attività
                </div>
              )}
              {byStatus[status].map((a) => (
                <ActivityCard
                  key={a.id}
                  activity={a}
                  onClick={onActivityClick ? () => onActivityClick(a) : undefined}
                />
              ))}
            </Column>
          ))}
        </div>
      )}
    </div>
  );
};
