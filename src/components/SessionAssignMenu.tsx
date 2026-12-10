/**
 * Fork: menu per assegnare una sessione a un'attività (o toglierla).
 * Niente drag & drop: su Windows l'HTML5 DnD è disattivato dal file-drop di Tauri.
 */
import React from "react";
import { FolderInput, FolderMinus } from "lucide-react";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import type { Activity, Session } from "@/lib/api";
import { ACTIVITY_STATUS_SINGULAR, STATUS_ORDER } from "@/lib/activityUtils";

interface SessionAssignMenuProps {
  session: Session;
  activities: Activity[];
  onAssign: (session: Session, activityId: number | null) => void;
  className?: string;
}

export const SessionAssignMenu: React.FC<SessionAssignMenuProps> = ({
  session,
  activities,
  onAssign,
  className,
}) => {
  const targets = activities
    .filter((a) => a.id !== session.activity_id)
    .sort(
      (a, b) =>
        STATUS_ORDER.indexOf(a.status) - STATUS_ORDER.indexOf(b.status) ||
        a.position - b.position
    );

  // I click nel menu (anche nel portal) non devono arrivare alla card sotto
  const stop = (e: React.SyntheticEvent) => e.stopPropagation();

  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild onClick={stop}>
        <Button
          variant="ghost"
          size="icon"
          className={cn("h-6 w-6 shrink-0", className)}
          title={session.activity_id == null ? "Assegna a un'attività" : "Sposta in un'altra attività"}
        >
          <FolderInput className="h-3.5 w-3.5" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="end"
        className="max-h-80 overflow-y-auto w-64"
        onClick={stop}
      >
        <DropdownMenuLabel className="text-caption">
          {session.activity_id == null ? "Assegna a" : "Sposta in"}
        </DropdownMenuLabel>
        {targets.length === 0 && (
          <DropdownMenuItem disabled className="text-caption italic">
            Nessuna altra attività: creane una in "Da fare"
          </DropdownMenuItem>
        )}
        {targets.map((a) => (
          <DropdownMenuItem
            key={a.id}
            onSelect={() => onAssign(session, a.id)}
            className="flex items-center justify-between gap-2"
          >
            <span className="truncate">{a.title}</span>
            <span className="text-caption text-muted-foreground shrink-0">
              {ACTIVITY_STATUS_SINGULAR[a.status]}
            </span>
          </DropdownMenuItem>
        ))}
        {session.activity_id != null && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuItem onSelect={() => onAssign(session, null)}>
              <FolderMinus className="h-3.5 w-3.5 mr-2" />
              Togli dall'attività
            </DropdownMenuItem>
          </>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
};
