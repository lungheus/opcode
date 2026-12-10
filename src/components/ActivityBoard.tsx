/**
 * Fork: kanban delle attività di un progetto.
 * 4 colonne per stato più "Non assegnate" con le sessioni senza attività.
 */
import React, { useCallback, useEffect, useMemo, useState } from "react";
import { Check, GitBranch, Layers, Loader2, MessageSquare, Plus, Sparkles, X } from "lucide-react";
import { ActivitySuggestionsDialog } from "@/components/ActivitySuggestionsDialog";
import { Card } from "@/components/ui/card";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import { cn } from "@/lib/utils";
import { truncateText } from "@/lib/date-utils";
import {
  api,
  parseActivitySummary,
  type Activity,
  type ActivityStatus,
  type ActivitySuggestion,
  type Session,
} from "@/lib/api";
import {
  ACTIVITY_STATUS_LABELS,
  STATUS_ORDER,
  branchProposals,
  byDateDesc,
  displayBranch,
  formatDate,
  parseSqliteDate,
  sessionDate,
  sessionTitle,
  suggestedStatus,
} from "@/lib/activityUtils";
import { SuggestedStatusBadge } from "@/components/SuggestedStatusBadge";
import { ActivityDetail } from "@/components/ActivityDetail";
import { SessionAssignMenu } from "@/components/SessionAssignMenu";

/** Quante sessioni non assegnate mostrare prima di "Mostra altre" */
const UNASSIGNED_PAGE = 30;

interface ActivityBoardProps {
  /** Nome della cartella del progetto in ~/.claude/projects */
  projectId: string;
  /** Sessioni del progetto (da `getProjectSessions`) */
  sessions: Session[];
  /** Apertura/ripresa di una sessione (card non assegnata o "Riprendi") */
  onSessionClick?: (session: Session) => void;
  /**
   * Le assegnazioni delle sessioni sono cambiate (es. attività eliminata):
   * il genitore dovrebbe ricaricare `sessions`.
   */
  onSessionsChanged?: () => void;
  /** Quando cambia, ricarica le attività in silenzio (es. nuovi riepiloghi) */
  refreshKey?: number;
  /** "Nuova sessione" dal dettaglio di un'attività */
  onNewActivitySession?: (activity: Activity, request: string) => void;
  className?: string;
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
  const suggested = suggestedStatus(activity);
  return (
    <Card
      className={cn(
        "p-3 transition-all duration-200",
        onClick && "cursor-pointer hover:bg-accent/50"
      )}
      onClick={onClick}
    >
      <div className="flex items-start justify-between gap-2">
        <p className="text-body-small font-medium break-words min-w-0">{activity.title}</p>
        {suggested && <SuggestedStatusBadge status={suggested} className="shrink-0" />}
      </div>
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

const SessionCard: React.FC<{
  session: Session;
  activities: Activity[];
  onAssign: (session: Session, activityId: number | null) => void;
  /** Attività proposte per branch git (passo 4.1) */
  proposals?: Activity[];
  onDismissProposal?: (activityId: number) => void;
  onClick?: () => void;
}> = ({ session, activities, onAssign, proposals, onDismissProposal, onClick }) => (
  <Card
    className={cn(
      "p-3 transition-all duration-200",
      onClick && "cursor-pointer hover:bg-accent/50",
      proposals && proposals.length > 0 && "border-primary/40"
    )}
    onClick={onClick}
  >
    <div className="flex items-start gap-1">
      <p className="flex-1 text-caption line-clamp-2 break-words">{sessionTitle(session)}</p>
      <SessionAssignMenu session={session} activities={activities} onAssign={onAssign} />
    </div>
    {proposals?.map((a) => (
      <div
        key={a.id}
        className="flex items-center gap-1 mt-2 rounded-md bg-primary/5 px-2 py-1 text-caption"
        title={`Stesso branch git di "${a.title}"`}
        onClick={(e) => e.stopPropagation()}
      >
        <GitBranch className="h-3 w-3 shrink-0 text-primary" />
        <span className="flex-1 min-w-0 truncate">{a.title}</span>
        <Button
          variant="ghost"
          size="icon"
          className="h-5 w-5 shrink-0"
          title="Assegna a questa attività"
          onClick={() => onAssign(session, a.id)}
        >
          <Check className="h-3 w-3" />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          className="h-5 w-5 shrink-0"
          title="Scarta la proposta"
          onClick={() => onDismissProposal?.(a.id)}
        >
          <X className="h-3 w-3" />
        </Button>
      </div>
    ))}
    <div className="flex items-center justify-between gap-2 pt-2 mt-2 border-t text-caption text-muted-foreground">
      <span className="shrink-0">{formatDate(sessionDate(session))}</span>
      {displayBranch(session) && (
        <span className="inline-flex items-center gap-1 min-w-0 font-mono">
          <GitBranch className="h-3 w-3 shrink-0" />
          <span className="truncate">{displayBranch(session)}</span>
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
  <div className="flex flex-col flex-1 min-w-[210px] rounded-lg bg-muted/30 border">
    <div className="flex items-center justify-between h-11 px-3 border-b">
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
  onSessionClick,
  onSessionsChanged,
  refreshKey,
  onNewActivitySession,
  className,
}) => {
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [activities, setActivities] = useState<Activity[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [newTitle, setNewTitle] = useState("");
  const [unassignedLimit, setUnassignedLimit] = useState(UNASSIGNED_PAGE);

  /**
   * Assegnazioni fatte qui e non ancora riflesse in `sessions`
   * (si azzerano quando il genitore ricarica le sessioni).
   */
  const [overrides, setOverrides] = useState<Record<string, number | null>>({});

  const loadActivities = useCallback(
    async (silent = false) => {
      try {
        if (!silent) setLoading(true);
        setError(null);
        setActivities(await api.listActivities(projectId));
      } catch (err) {
        setError(`Impossibile caricare le attività: ${err}`);
      } finally {
        if (!silent) setLoading(false);
      }
    },
    [projectId]
  );

  useEffect(() => {
    loadActivities();
  }, [loadActivities]);

  useEffect(() => {
    if (refreshKey) loadActivities(true);
  }, [refreshKey, loadActivities]);

  useEffect(() => {
    setOverrides({});
  }, [sessions]);

  const effectiveSessions = useMemo(
    () =>
      sessions.map((s) =>
        s.id in overrides ? { ...s, activity_id: overrides[s.id] } : s
      ),
    [sessions, overrides]
  );

  const handleAssign = async (session: Session, activityId: number | null) => {
    try {
      setError(null);
      await api.assignSession(session.id, activityId);
      setOverrides((prev) => ({ ...prev, [session.id]: activityId }));
      await loadActivities(true); // aggiorna i conteggi
      onSessionsChanged?.();
    } catch (err) {
      setError(`Impossibile assegnare la sessione: ${err}`);
    }
  };

  // --- Proposte per branch git (passo 4.1) ---
  const dismissedKey = `opcode.dismissedProposals.${projectId}`;
  const [dismissed, setDismissed] = useState<Set<string>>(() => {
    try {
      return new Set(JSON.parse(localStorage.getItem(dismissedKey) ?? "[]"));
    } catch {
      return new Set();
    }
  });

  const dismissProposal = (sessionId: string, activityId: number) => {
    setDismissed((prev) => {
      const next = new Set(prev).add(`${sessionId}:${activityId}`);
      try {
        localStorage.setItem(dismissedKey, JSON.stringify([...next]));
      } catch {
        /* ignora */
      }
      return next;
    });
  };

  const proposals = useMemo(
    () => branchProposals(effectiveSessions, dismissed),
    [effectiveSessions, dismissed]
  );

  const proposedActivities = (sessionId: string): Activity[] =>
    (proposals.get(sessionId) ?? [])
      .map((id) => activities.find((a) => a.id === id))
      .filter((a): a is Activity => a !== undefined);

  /** Sessioni con una sola proposta: si possono accettare tutte insieme */
  const singleProposals = [...proposals].filter(([, ids]) => ids.length === 1);

  const acceptAllProposals = async () => {
    try {
      setError(null);
      const assigned: Record<string, number> = {};
      for (const [sessionId, [activityId]] of singleProposals) {
        await api.assignSession(sessionId, activityId);
        assigned[sessionId] = activityId;
      }
      setOverrides((prev) => ({ ...prev, ...assigned }));
      await loadActivities(true);
      onSessionsChanged?.();
    } catch (err) {
      setError(`Impossibile assegnare le sessioni proposte: ${err}`);
      await loadActivities(true);
      onSessionsChanged?.();
    }
  };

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
      effectiveSessions
        .filter((s) => s.activity_id == null)
        // prima le sessioni con una proposta, poi per data
        .sort((a, b) => Number(proposals.has(b.id)) - Number(proposals.has(a.id)) || byDateDesc(a, b)),
    [effectiveSessions, proposals]
  );

  // --- Suggerimenti di Claude (passo 4.2) ---
  const [suggesting, setSuggesting] = useState(false);
  const [suggestions, setSuggestions] = useState<ActivitySuggestion[] | null>(null);

  const requestSuggestions = async () => {
    setSuggesting(true);
    setError(null);
    try {
      setSuggestions(await api.suggestActivities(projectId));
    } catch (err) {
      setError(`Impossibile ottenere i suggerimenti: ${err}`);
    } finally {
      setSuggesting(false);
    }
  };

  const handleSuggestionsApplied = async (assigned: Record<string, number>) => {
    setSuggestions(null);
    setOverrides((prev) => ({ ...prev, ...assigned }));
    await loadActivities(true);
    onSessionsChanged?.();
  };

  const selected = activities.find((a) => a.id === selectedId) ?? null;

  const handleUpdated = (updated: Activity) =>
    setActivities((prev) => prev.map((a) => (a.id === updated.id ? updated : a)));

  const handleDeleted = (id: number) => {
    setSelectedId(null);
    setActivities((prev) => prev.filter((a) => a.id !== id));
    // Le sessioni dell'attività tornano non assegnate
    setOverrides((prev) => {
      const next = { ...prev };
      for (const s of effectiveSessions) if (s.activity_id === id) next[s.id] = null;
      return next;
    });
    onSessionsChanged?.();
  };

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
          <Column
            title="Non assegnate"
            count={unassigned.length}
            action={
              <div className="flex items-center">
                {singleProposals.length > 0 && (
                  <Button
                    variant="ghost"
                    size="sm"
                    className="h-7 px-2 text-caption"
                    title="Assegna ogni sessione all'attività con lo stesso branch git"
                    onClick={acceptAllProposals}
                  >
                    <Check className="h-3.5 w-3.5 mr-1" />
                    Accetta {singleProposals.length}
                  </Button>
                )}
                {unassigned.length > 0 && (
                  <Button
                    variant="ghost"
                    size="icon"
                    className="h-7 w-7"
                    title="Suggerisci attività (Claude propone, tu confermi)"
                    disabled={suggesting}
                    onClick={requestSuggestions}
                  >
                    {suggesting ? (
                      <Loader2 className="h-4 w-4 animate-spin" />
                    ) : (
                      <Sparkles className="h-4 w-4" />
                    )}
                  </Button>
                )}
              </div>
            }
          >
            {unassigned.length === 0 && (
              <p className="text-caption text-muted-foreground/60 italic px-1">
                Tutte le sessioni sono assegnate
              </p>
            )}
            {unassigned.slice(0, unassignedLimit).map((s) => (
              <SessionCard
                key={s.id}
                session={s}
                activities={activities}
                onAssign={handleAssign}
                proposals={proposedActivities(s.id)}
                onDismissProposal={(activityId) => dismissProposal(s.id, activityId)}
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
                  onClick={() => setSelectedId(a.id)}
                />
              ))}
            </Column>
          ))}
        </div>
      )}

      <ActivitySuggestionsDialog
        projectId={projectId}
        suggestions={suggestions}
        sessions={effectiveSessions}
        activities={activities}
        onClose={() => setSuggestions(null)}
        onApplied={handleSuggestionsApplied}
      />

      <ActivityDetail
        activity={selected}
        activities={activities}
        sessions={effectiveSessions}
        onAssign={handleAssign}
        onClose={() => setSelectedId(null)}
        onUpdated={handleUpdated}
        onDeleted={handleDeleted}
        onResumeSession={
          onSessionClick
            ? (s) => {
                setSelectedId(null);
                onSessionClick(s);
              }
            : undefined
        }
        onNewSession={
          onNewActivitySession
            ? (a, request) => {
                setSelectedId(null);
                onNewActivitySession(a, request);
              }
            : undefined
        }
      />
    </div>
  );
};
