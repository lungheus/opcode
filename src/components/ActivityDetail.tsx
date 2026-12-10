/**
 * Fork: dettaglio di un'attività (dialog).
 * Riepilogo completo, sessioni con "Riprendi", cambio stato, rinomina, eliminazione.
 */
import React, { useEffect, useMemo, useState } from "react";
import { Check, GitBranch, Pencil, Play, Plus, Trash2, X } from "lucide-react";
import { Textarea } from "@/components/ui/textarea";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import { SessionAssignMenu } from "@/components/SessionAssignMenu";
import {
  api,
  parseActivitySummary,
  type Activity,
  type ActivityStatus,
  type Session,
} from "@/lib/api";
import {
  ACTIVITY_STATUS_SINGULAR,
  STATUS_ORDER,
  byDateDesc,
  displayBranch,
  formatDate,
  parseSqliteDate,
  sessionDate,
  sessionTitle,
  suggestedStatus,
} from "@/lib/activityUtils";
import { SuggestedStatusBadge } from "@/components/SuggestedStatusBadge";

interface ActivityDetailProps {
  /** Attività da mostrare; `null` chiude il dialog */
  activity: Activity | null;
  /** Tutte le attività del progetto (per "Sposta in") */
  activities: Activity[];
  /** Tutte le sessioni del progetto: si filtrano quelle dell'attività */
  sessions: Session[];
  /** Sposta o toglie una sessione */
  onAssign: (session: Session, activityId: number | null) => void;
  onClose: () => void;
  /** Dopo rinomina o cambio stato */
  onUpdated: (activity: Activity) => void;
  /** Dopo l'eliminazione (le sessioni tornano non assegnate) */
  onDeleted: (id: number) => void;
  /** "Riprendi" su una sessione */
  onResumeSession?: (session: Session) => void;
  /** "Nuova sessione": avvia Claude con il contesto dell'attività */
  onNewSession?: (activity: Activity, request: string) => void;
}

const SummaryList: React.FC<{ title: string; items: string[]; mono?: boolean }> = ({
  title,
  items,
  mono,
}) =>
  items.length === 0 ? null : (
    <div>
      <p className="text-caption font-medium text-muted-foreground mb-1">{title}</p>
      <ul className="list-disc pl-5 space-y-0.5 text-body-small">
        {items.map((item, i) => (
          <li key={i} className={mono ? "font-mono text-caption break-all" : "break-words"}>
            {item}
          </li>
        ))}
      </ul>
    </div>
  );

export const ActivityDetail: React.FC<ActivityDetailProps> = ({
  activity,
  activities,
  sessions,
  onAssign,
  onClose,
  onUpdated,
  onDeleted,
  onResumeSession,
  onNewSession,
}) => {
  const [editing, setEditing] = useState(false);
  const [composing, setComposing] = useState(false);
  const [request, setRequest] = useState("");
  const [title, setTitle] = useState("");
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Reset quando si apre un'altra attività
  useEffect(() => {
    setEditing(false);
    setTitle(activity?.title ?? "");
    setConfirmDelete(false);
    setError(null);
    setComposing(false);
    setRequest("");
  }, [activity?.id]);

  const startSession = () => {
    if (!activity || !onNewSession) return;
    onNewSession(activity, request);
  };

  const activitySessions = useMemo(
    () =>
      activity
        ? sessions.filter((s) => s.activity_id === activity.id).sort(byDateDesc)
        : [],
    [activity, sessions]
  );

  const summary = parseActivitySummary(activity?.summary);
  const suggested = activity ? suggestedStatus(activity) : null;

  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await fn();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const saveTitle = () =>
    run(async () => {
      if (!activity) return;
      const t = title.trim();
      if (!t || t === activity.title) {
        setEditing(false);
        setTitle(activity.title);
        return;
      }
      onUpdated(await api.renameActivity(activity.id, t));
      setEditing(false);
    });

  const changeStatus = (status: string) =>
    run(async () => {
      if (!activity || status === activity.status) return;
      onUpdated(await api.updateActivityStatus(activity.id, status as ActivityStatus));
    });

  const remove = () =>
    run(async () => {
      if (!activity) return;
      await api.deleteActivity(activity.id);
      onDeleted(activity.id);
    });

  return (
    <Dialog open={activity !== null} onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-w-2xl max-h-[85vh] overflow-y-auto">
        {activity && (
          <>
            <DialogHeader>
              {editing ? (
                <div className="flex items-center gap-1 pr-6">
                  <Input
                    autoFocus
                    value={title}
                    disabled={busy}
                    onChange={(e) => setTitle(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") saveTitle();
                      if (e.key === "Escape") {
                        e.stopPropagation();
                        setEditing(false);
                        setTitle(activity.title);
                      }
                    }}
                  />
                  <Button variant="ghost" size="icon" onClick={saveTitle} disabled={busy} title="Salva">
                    <Check className="h-4 w-4" />
                  </Button>
                </div>
              ) : (
                <DialogTitle className="flex items-center gap-2 pr-6">
                  <span className="break-words">{activity.title}</span>
                  <Button
                    variant="ghost"
                    size="icon"
                    className="h-7 w-7 shrink-0"
                    title="Rinomina"
                    onClick={() => setEditing(true)}
                  >
                    <Pencil className="h-3.5 w-3.5" />
                  </Button>
                </DialogTitle>
              )}
              <DialogDescription>
                Creata il {formatDate(parseSqliteDate(activity.created_at))} · aggiornata il{" "}
                {formatDate(parseSqliteDate(activity.updated_at))}
              </DialogDescription>
            </DialogHeader>

            {error && (
              <div className="rounded-lg border border-destructive/50 bg-destructive/10 p-3 text-xs text-destructive">
                {error}
              </div>
            )}

            {/* Stato */}
            <div className="flex items-center gap-3">
              <span className="text-body-small text-muted-foreground">Stato</span>
              <Select value={activity.status} onValueChange={changeStatus} disabled={busy}>
                <SelectTrigger className="w-40 h-8">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {STATUS_ORDER.map((s) => (
                    <SelectItem key={s} value={s}>
                      {ACTIVITY_STATUS_SINGULAR[s]}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
              {suggested && (
                <div className="flex items-center gap-1.5">
                  <span className="text-caption text-muted-foreground">Suggerito</span>
                  <SuggestedStatusBadge status={suggested} />
                  <Button
                    size="sm"
                    variant="ghost"
                    className="h-7 px-2"
                    disabled={busy}
                    onClick={() => changeStatus(suggested)}
                  >
                    Applica
                  </Button>
                </div>
              )}
            </div>

            {/* Riepilogo */}
            <section className="space-y-3">
              <h3 className="text-body-small font-medium">Riepilogo</h3>
              {summary ? (
                <div className="space-y-3 rounded-lg border p-3">
                  {summary.obiettivo && (
                    <div>
                      <p className="text-caption font-medium text-muted-foreground mb-1">Obiettivo</p>
                      <p className="text-body-small break-words">{summary.obiettivo}</p>
                    </div>
                  )}
                  <SummaryList title="Fatto" items={summary.fatto} />
                  <SummaryList title="Da fare" items={summary.da_fare} />
                  <SummaryList title="File toccati" items={summary.file_toccati} mono />
                  <p className="text-caption text-muted-foreground">
                    Stato suggerito:{" "}
                    <Badge variant="outline">{ACTIVITY_STATUS_SINGULAR[summary.stato_suggerito]}</Badge>
                  </p>
                </div>
              ) : (
                <p className="text-caption text-muted-foreground/60 italic">
                  Nessun riepilogo ancora disponibile
                </p>
              )}
            </section>

            {/* Sessioni */}
            <section className="space-y-2">
              <div className="flex items-center justify-between gap-2">
                <h3 className="text-body-small font-medium">
                  Sessioni <Badge variant="secondary">{activitySessions.length}</Badge>
                </h3>
                {onNewSession && !composing && (
                  <Button size="sm" variant="outline" onClick={() => setComposing(true)}>
                    <Plus className="h-3.5 w-3.5 mr-1" />
                    Nuova sessione
                  </Button>
                )}
              </div>
              {composing && (
                <div className="space-y-2 rounded-lg border p-3">
                  <p className="text-caption text-muted-foreground">
                    Claude riceverà titolo e riepilogo dell'attività, seguiti da questa richiesta. Se
                    la lasci vuota, gli chiedo di verificare lo stato e proporre il prossimo passo.
                  </p>
                  <Textarea
                    autoFocus
                    rows={3}
                    value={request}
                    placeholder="Cosa vuoi fare in questa sessione?"
                    onChange={(e) => setRequest(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) startSession();
                      if (e.key === "Escape") {
                        e.stopPropagation();
                        setComposing(false);
                      }
                    }}
                  />
                  <div className="flex items-center justify-end gap-2">
                    <span className="text-caption text-muted-foreground mr-auto">Ctrl+Invio per avviare</span>
                    <Button size="sm" variant="ghost" onClick={() => setComposing(false)}>
                      Annulla
                    </Button>
                    <Button size="sm" onClick={startSession}>
                      <Play className="h-3.5 w-3.5 mr-1" />
                      Avvia
                    </Button>
                  </div>
                </div>
              )}
              {activitySessions.length === 0 ? (
                <p className="text-caption text-muted-foreground/60 italic">
                  Nessuna sessione assegnata
                </p>
              ) : (
                <ul className="divide-y rounded-lg border">
                  {activitySessions.map((s) => {
                    const branch = displayBranch(s);
                    return (
                      <li key={s.id} className="flex items-center gap-3 p-2">
                        <div className="flex-1 min-w-0">
                          <p className="text-body-small truncate">{sessionTitle(s)}</p>
                          <p className="text-caption text-muted-foreground flex items-center gap-2">
                            <span>{formatDate(sessionDate(s))}</span>
                            {branch && (
                              <span className="inline-flex items-center gap-1 font-mono truncate">
                                <GitBranch className="h-3 w-3 shrink-0" />
                                {branch}
                              </span>
                            )}
                          </p>
                        </div>
                        <SessionAssignMenu
                          session={s}
                          activities={activities}
                          onAssign={onAssign}
                          className="h-8 w-8"
                        />
                        {onResumeSession && (
                          <Button size="sm" variant="outline" onClick={() => onResumeSession(s)}>
                            <Play className="h-3.5 w-3.5 mr-1" />
                            Riprendi
                          </Button>
                        )}
                      </li>
                    );
                  })}
                </ul>
              )}
            </section>

            {/* Eliminazione */}
            <div className="flex items-center justify-end gap-2 pt-2 border-t">
              {confirmDelete ? (
                <>
                  <span className="text-caption text-muted-foreground mr-auto">
                    Le sessioni torneranno tra le non assegnate.
                  </span>
                  <Button size="sm" variant="ghost" onClick={() => setConfirmDelete(false)} disabled={busy}>
                    <X className="h-3.5 w-3.5 mr-1" />
                    Annulla
                  </Button>
                  <Button size="sm" variant="destructive" onClick={remove} disabled={busy}>
                    Conferma eliminazione
                  </Button>
                </>
              ) : (
                <Button size="sm" variant="ghost" onClick={() => setConfirmDelete(true)}>
                  <Trash2 className="h-3.5 w-3.5 mr-1" />
                  Elimina attività
                </Button>
              )}
            </div>
          </>
        )}
      </DialogContent>
    </Dialog>
  );
};
