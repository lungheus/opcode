/**
 * Fork: badge dello stato suggerito dal riepilogo (passo 3.4).
 * Solo informativo: non cambia lo stato reale.
 */
import React from "react";
import { Sparkles } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { cn } from "@/lib/utils";
import type { ActivityStatus } from "@/lib/api";
import { ACTIVITY_STATUS_SINGULAR } from "@/lib/activityUtils";

export const SuggestedStatusBadge: React.FC<{ status: ActivityStatus; className?: string }> = ({
  status,
  className,
}) => (
  <Badge
    variant="outline"
    className={cn("gap-1 font-normal text-muted-foreground border-dashed", className)}
    title="Stato suggerito dal riepilogo. Lo stato reale lo cambi solo tu."
  >
    <Sparkles className="h-3 w-3" />
    {ACTIVITY_STATUS_SINGULAR[status]}
  </Badge>
);
