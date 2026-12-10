/**
 * Fork: interruttore tra la vista "Attività" (default) e la vista "Sessioni" originale.
 * Montato in `TabContent.tsx` al posto di `SessionList`.
 */
import React, { useState } from "react";
import { LayoutGrid, List } from "lucide-react";
import { Button } from "@/components/ui/button";
import { SessionList } from "@/components/SessionList";
import { ActivityBoard } from "@/components/ActivityBoard";
import { SummaryQueueStatus } from "@/components/SummaryQueueStatus";
import { useSummaryQueue } from "@/hooks/useSummaryQueue";
import { cn } from "@/lib/utils";
import type { Activity, ClaudeMdFile, Session } from "@/lib/api";
import { launchActivitySession } from "@/lib/activityLaunch";

type ViewMode = "activities" | "sessions";

const STORAGE_KEY = "opcode.projectView";

function loadViewMode(): ViewMode {
  try {
    return localStorage.getItem(STORAGE_KEY) === "sessions" ? "sessions" : "activities";
  } catch {
    return "activities";
  }
}

interface ProjectSessionsViewProps {
  projectId: string;
  projectPath: string;
  sessions: Session[];
  onSessionClick: (session: Session) => void;
  onEditClaudeFile?: (file: ClaudeMdFile) => void;
  /** Ricarica le sessioni del progetto (dopo assegnazioni) */
  onReloadSessions?: () => void;
  /** Apre una chat nuova nel progetto (come "New session") */
  onNewSession?: () => void;
}

export const ProjectSessionsView: React.FC<ProjectSessionsViewProps> = ({
  projectId,
  projectPath,
  sessions,
  onSessionClick,
  onEditClaudeFile,
  onReloadSessions,
  onNewSession,
}) => {
  const [mode, setMode] = useState<ViewMode>(loadViewMode);
  // Riepiloghi in background: parte all'apertura del progetto, in entrambe le viste
  const queue = useSummaryQueue(projectId);

  const handleSessionsChanged = () => {
    onReloadSessions?.();
    queue.scheduleActivityPass();
  };

  const changeMode = (next: ViewMode) => {
    setMode(next);
    try {
      localStorage.setItem(STORAGE_KEY, next);
    } catch {
      /* ignora */
    }
  };

  // Stesso comportamento del click in SessionList
  const openSession = (session: Session) => {
    window.dispatchEvent(
      new CustomEvent("claude-session-selected", { detail: { session, projectPath } })
    );
    onSessionClick(session);
  };

  // Passo 5.1: la chat nuova invierà il prompt dell'attività e la sessione verrà collegata
  const newActivitySession = async (activity: Activity, request: string) => {
    if (!onNewSession) return;
    await launchActivitySession(activity, projectPath, request);
    onNewSession();
  };

  const toggle = (value: ViewMode, label: string, Icon: typeof List) => (
    <Button
      variant="ghost"
      size="sm"
      onClick={() => changeMode(value)}
      className={cn("h-7 gap-1.5", mode === value && "bg-background shadow-sm")}
    >
      <Icon className="h-3.5 w-3.5" />
      {label}
    </Button>
  );

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-3">
        <div className="inline-flex items-center gap-0.5 rounded-md bg-muted p-0.5">
          {toggle("activities", "Attività", LayoutGrid)}
          {toggle("sessions", "Sessioni", List)}
        </div>
        <SummaryQueueStatus state={queue.state} onStop={queue.stop} onRestart={queue.restart} />
      </div>

      {mode === "activities" ? (
        <ActivityBoard
          projectId={projectId}
          sessions={sessions}
          onSessionClick={openSession}
          onSessionsChanged={handleSessionsChanged}
          refreshKey={queue.activitiesVersion}
          onNewActivitySession={onNewSession ? newActivitySession : undefined}
        />
      ) : (
        <SessionList
          sessions={sessions}
          projectPath={projectPath}
          onSessionClick={onSessionClick}
          onEditClaudeFile={onEditClaudeFile}
        />
      )}
    </div>
  );
};
