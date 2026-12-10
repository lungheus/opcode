/**
 * Fork: coda dei riepiloghi in background (passo 3.3).
 *
 * All'apertura di un progetto riassume, una per volta, le sessioni nuove o
 * modificate; poi aggiorna i riepiloghi delle attività (gratis se i riepiloghi
 * di partenza non sono cambiati). Non blocca la UI: sono chiamate async.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "@/lib/api";

export type SummaryQueuePhase = "idle" | "sessions" | "activities" | "done" | "stopped";

export interface SummaryQueueState {
  phase: SummaryQueuePhase;
  /** Sessioni elaborate / da elaborare in questo giro */
  done: number;
  total: number;
  /** Riepiloghi non riusciti (sessioni o attività) */
  errors: number;
  lastError: string | null;
}

const INITIAL: SummaryQueueState = { phase: "idle", done: 0, total: 0, errors: 0, lastError: null };

/** Attesa dopo un'assegnazione prima di riaggiornare le attività */
const ACTIVITY_PASS_DELAY_MS = 4000;

/** Errori "attesi" che non contano come fallimenti */
function isBenign(err: unknown): boolean {
  const msg = String(err);
  return (
    msg.includes("già in corso") ||
    msg.includes("non ha sessioni assegnate") ||
    msg.includes("ancora un riepilogo")
  );
}

export function useSummaryQueue(projectId: string) {
  const [state, setState] = useState<SummaryQueueState>(INITIAL);
  /** Cresce quando cambia il riepilogo di qualche attività */
  const [activitiesVersion, setActivitiesVersion] = useState(0);

  const runIdRef = useRef(0);
  const runningRef = useRef(false);
  const pendingPassRef = useRef(false);
  const passTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const fail = (err: unknown) =>
    setState((s) => ({ ...s, errors: s.errors + 1, lastError: String(err) }));

  /** Aggiorna i riepiloghi delle attività con sessioni. */
  const activityPass = useCallback(
    async (runId: number) => {
      const activities = await api.listActivities(projectId);
      let changed = false;
      for (const a of activities) {
        if (runIdRef.current !== runId) return;
        if (a.session_count === 0) continue;
        try {
          const res = await api.summarizeActivity(a.id);
          if (res.updated) changed = true;
        } catch (err) {
          if (!isBenign(err)) fail(err);
        }
      }
      if (changed) setActivitiesVersion((v) => v + 1);
    },
    [projectId]
  );

  const run = useCallback(async () => {
    const runId = ++runIdRef.current;
    const alive = () => runIdRef.current === runId;
    runningRef.current = true;
    pendingPassRef.current = false;
    setState(INITIAL);

    try {
      const ids = await api.sessionsNeedingSummary(projectId);
      if (!alive()) return;
      setState((s) => ({ ...s, phase: "sessions", total: ids.length }));

      for (const id of ids) {
        if (!alive()) return;
        try {
          await api.summarizeSession(projectId, id);
        } catch (err) {
          if (!isBenign(err)) fail(err);
        }
        if (!alive()) return;
        setState((s) => ({ ...s, done: s.done + 1 }));
      }

      setState((s) => ({ ...s, phase: "activities" }));
      do {
        pendingPassRef.current = false;
        await activityPass(runId);
      } while (pendingPassRef.current && alive());

      if (alive()) setState((s) => ({ ...s, phase: "done" }));
    } catch (err) {
      if (alive()) {
        fail(err);
        setState((s) => ({ ...s, phase: "done" }));
      }
    } finally {
      if (alive()) runningRef.current = false;
    }
  }, [projectId, activityPass]);

  /** Ferma la coda dopo la chiamata in corso. */
  const stop = useCallback(() => {
    runIdRef.current++;
    runningRef.current = false;
    setState((s) => ({ ...s, phase: "stopped" }));
  }, []);

  /**
   * Da chiamare dopo un'assegnazione: riaggiorna i riepiloghi delle attività
   * dopo qualche secondo (se la coda gira, lo fa lei alla fine).
   */
  const scheduleActivityPass = useCallback(() => {
    if (runningRef.current) {
      pendingPassRef.current = true;
      return;
    }
    if (passTimerRef.current) clearTimeout(passTimerRef.current);
    passTimerRef.current = setTimeout(async () => {
      passTimerRef.current = null;
      if (runningRef.current) {
        pendingPassRef.current = true;
        return;
      }
      const runId = runIdRef.current;
      try {
        await activityPass(runId);
      } catch (err) {
        fail(err);
      }
    }, ACTIVITY_PASS_DELAY_MS);
  }, [activityPass]);

  // Avvio all'apertura del progetto; stop quando si cambia progetto o si esce
  useEffect(() => {
    run();
    return () => {
      runIdRef.current++;
      runningRef.current = false;
      if (passTimerRef.current) clearTimeout(passTimerRef.current);
    };
  }, [run]);

  return { state, activitiesVersion, stop, restart: run, scheduleActivityPass };
}
