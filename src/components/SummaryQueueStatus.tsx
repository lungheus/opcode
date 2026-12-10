/**
 * Fork: avanzamento della coda dei riepiloghi (passo 3.3).
 */
import React from "react";
import { AlertTriangle, Loader2, RotateCw, Sparkles, Square } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { SummaryQueueState } from "@/hooks/useSummaryQueue";

interface SummaryQueueStatusProps {
  state: SummaryQueueState;
  onStop: () => void;
  onRestart: () => void;
}

export const SummaryQueueStatus: React.FC<SummaryQueueStatusProps> = ({
  state,
  onStop,
  onRestart,
}) => {
  const { phase, done, total, errors, lastError } = state;
  const running = phase === "sessions" || phase === "activities";

  if (phase === "idle" || (phase === "done" && total === 0 && errors === 0)) return null;

  return (
    <div className="inline-flex items-center gap-2 text-caption text-muted-foreground">
      {running ? (
        <>
          <Loader2 className="h-3.5 w-3.5 animate-spin" />
          {phase === "sessions" ? (
            <span>
              Riepiloghi sessioni {done}/{total}
            </span>
          ) : (
            <span>Aggiorno i riepiloghi delle attività…</span>
          )}
          <Button variant="ghost" size="sm" className="h-6 px-2" onClick={onStop} title="Ferma la coda">
            <Square className="h-3 w-3 mr-1" />
            Ferma
          </Button>
        </>
      ) : phase === "stopped" ? (
        <>
          <span>
            Riepiloghi fermati ({done}/{total})
          </span>
          <Button variant="ghost" size="sm" className="h-6 px-2" onClick={onRestart}>
            <RotateCw className="h-3 w-3 mr-1" />
            Riprendi
          </Button>
        </>
      ) : (
        <>
          <Sparkles className="h-3.5 w-3.5" />
          <span>Riepiloghi aggiornati ({total})</span>
        </>
      )}
      {errors > 0 && (
        <span className="inline-flex items-center gap-1 text-destructive" title={lastError ?? undefined}>
          <AlertTriangle className="h-3.5 w-3.5" />
          {errors} non riuscit{errors === 1 ? "o" : "i"}
        </span>
      )}
    </div>
  );
};
