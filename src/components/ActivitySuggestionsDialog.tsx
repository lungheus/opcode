/**
 * Fork: revisione delle proposte di Claude (passo 4.2).
 * L'utente sceglie cosa applicare; solo allora si creano attività e assegnazioni.
 */
import React, { useEffect, useMemo, useState } from "react";
import { Loader2, Plus, Sparkles } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { api, type Activity, type ActivitySuggestion, type Session } from "@/lib/api";
import { formatDate, sessionDate, sessionTitle } from "@/lib/activityUtils";

interface Group {
  key: string;
  activityId: number | null;
  title: string;
  sessionIds: string[];
}

interface ActivitySuggestionsDialogProps {
  projectId: string;
  /** `null` chiude il dialog */
  suggestions: ActivitySuggestion[] | null;
  sessions: Session[];
  activities: Activity[];
  onClose: () => void;
  /** Dopo l'applicazione: sessione -> attività assegnata */
  onApplied: (assigned: Record<string, number>) => void;
}

function groupSuggestions(suggestions: ActivitySuggestion[], activities: Activity[]): Group[] {
  const groups = new Map<string, Group>();
  for (const s of suggestions) {
    const existing = s.activity_id != null ? activities.find((a) => a.id === s.activity_id) : undefined;
    if (s.activity_id != null && !existing) continue;
    const key = existing ? `a:${existing.id}` : `n:${s.new_title}`;
    if (!groups.has(key)) {
      groups.set(key, {
        key,
        activityId: existing?.id ?? null,
        title: existing?.title ?? s.new_title ?? "",
        sessionIds: [],
      });
    }
    groups.get(key)!.sessionIds.push(s.session_id);
  }
  // prima le attività esistenti, poi le nuove; dentro, per numero di sessioni
  return [...groups.values()].sort(
    (a, b) =>
      Number(a.activityId == null) - Number(b.activityId == null) ||
      b.sessionIds.length - a.sessionIds.length
  );
}

export const ActivitySuggestionsDialog: React.FC<ActivitySuggestionsDialogProps> = ({
  projectId,
  suggestions,
  sessions,
  activities,
  onClose,
  onApplied,
}) => {
  const groups = useMemo(
    () => groupSuggestions(suggestions ?? [], activities),
    [suggestions, activities]
  );
  const sessionById = useMemo(() => new Map(sessions.map((s) => [s.id, s])), [sessions]);

  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [applying, setApplying] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Tutte selezionate all'apertura
  useEffect(() => {
    setSelected(new Set(groups.flatMap((g) => g.sessionIds)));
    setError(null);
  }, [groups]);

  const toggle = (id: string) =>
    setSelected((prev) => {
      const next = new Set(prev);
      next.has(id) ? next.delete(id) : next.add(id);
      return next;
    });

  const toggleGroup = (g: Group) =>
    setSelected((prev) => {
      const next = new Set(prev);
      const all = g.sessionIds.every((id) => next.has(id));
      g.sessionIds.forEach((id) => (all ? next.delete(id) : next.add(id)));
      return next;
    });

  const apply = async () => {
    setApplying(true);
    setError(null);
    const assigned: Record<string, number> = {};
    try {
      for (const g of groups) {
        const ids = g.sessionIds.filter((id) => selected.has(id));
        if (ids.length === 0) continue;
        const activityId = g.activityId ?? (await api.createActivity(projectId, g.title)).id;
        for (const id of ids) {
          await api.assignSession(id, activityId);
          assigned[id] = activityId;
        }
      }
      onApplied(assigned);
    } catch (err) {
      setError(`Applicazione interrotta: ${err}`);
      if (Object.keys(assigned).length > 0) onApplied(assigned);
    } finally {
      setApplying(false);
    }
  };

  const newCount = groups.filter(
    (g) => g.activityId == null && g.sessionIds.some((id) => selected.has(id))
  ).length;

  return (
    <Dialog open={suggestions !== null} onOpenChange={(open) => !open && !applying && onClose()}>
      <DialogContent className="max-w-2xl max-h-[85vh] flex flex-col">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <Sparkles className="h-4 w-4" />
            Attività suggerite
          </DialogTitle>
          <DialogDescription>
            Proposte di Claude per le sessioni non assegnate. Scegli quali applicare: niente
            cambia finché non premi "Applica".
          </DialogDescription>
        </DialogHeader>

        {error && (
          <div className="rounded-lg border border-destructive/50 bg-destructive/10 p-3 text-xs text-destructive">
            {error}
          </div>
        )}

        <div className="flex-1 overflow-y-auto space-y-3 pr-1">
          {groups.length === 0 && (
            <p className="text-caption text-muted-foreground/60 italic">
              Nessuna proposta: le sessioni non sembrano appartenere a un filone di lavoro.
            </p>
          )}
          {groups.map((g) => {
            const all = g.sessionIds.every((id) => selected.has(id));
            return (
              <div key={g.key} className="rounded-lg border">
                <label className="flex items-center gap-2 px-3 py-2 border-b cursor-pointer">
                  <input
                    type="checkbox"
                    className="accent-primary"
                    checked={all}
                    onChange={() => toggleGroup(g)}
                  />
                  <span className="flex-1 min-w-0 text-body-small font-medium truncate">{g.title}</span>
                  {g.activityId == null ? (
                    <Badge variant="outline" className="gap-1">
                      <Plus className="h-3 w-3" />
                      nuova
                    </Badge>
                  ) : (
                    <Badge variant="secondary">esistente</Badge>
                  )}
                </label>
                <ul className="divide-y">
                  {g.sessionIds.map((id) => {
                    const s = sessionById.get(id);
                    return (
                      <li key={id}>
                        <label className="flex items-center gap-2 px-3 py-1.5 cursor-pointer hover:bg-accent/40">
                          <input
                            type="checkbox"
                            className="accent-primary"
                            checked={selected.has(id)}
                            onChange={() => toggle(id)}
                          />
                          <span className="flex-1 min-w-0 text-caption truncate">
                            {s ? sessionTitle(s) : `Sessione ${id.slice(-8)}`}
                          </span>
                          {s && (
                            <span className="text-caption text-muted-foreground shrink-0">
                              {formatDate(sessionDate(s))}
                            </span>
                          )}
                        </label>
                      </li>
                    );
                  })}
                </ul>
              </div>
            );
          })}
        </div>

        <DialogFooter className="items-center gap-2">
          <span className="text-caption text-muted-foreground mr-auto">
            {selected.size} sessioni
            {newCount > 0 && ` · ${newCount} nuov${newCount === 1 ? "a attività" : "e attività"}`}
          </span>
          <Button variant="ghost" onClick={onClose} disabled={applying}>
            Annulla
          </Button>
          <Button onClick={apply} disabled={applying || selected.size === 0}>
            {applying && <Loader2 className="h-4 w-4 mr-1 animate-spin" />}
            Applica
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};
