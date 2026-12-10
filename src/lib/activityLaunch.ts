/**
 * Fork (passo 5.1): nuova sessione avviata da un'attività.
 *
 * 1. `launchActivitySession` prepara il primo prompt e si mette in ascolto.
 * 2. La chat appena aperta (`ClaudeCodeSession`) lo preleva con
 *    `takeActivityPrompt` e lo invia.
 * 3. Al primo messaggio `system:init` con la stessa cwd, la nuova sessione
 *    viene assegnata all'attività.
 *
 * Lo stato vive a livello di modulo perché la vista del progetto viene
 * smontata quando la scheda passa alla chat.
 */
import { listen, type UnlistenFn } from "@/lib/tauriEvents";
import { api, parseActivitySummary, type Activity } from "@/lib/api";

/** Dopo questo tempo la richiesta in sospeso viene abbandonata */
const PENDING_TTL_MS = 10 * 60 * 1000;

interface PendingLaunch {
  activityId: number;
  projectPath: string;
  prompt: string | null; // null una volta prelevato dalla chat
  createdAt: number;
}

let pending: PendingLaunch | null = null;
let unlisten: UnlistenFn | null = null;
let expiryTimer: ReturnType<typeof setTimeout> | null = null;

const normalizePath = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();

const DEFAULT_REQUEST =
  "Prima di modificare qualcosa, verifica lo stato attuale del codice, riassumilo in breve e proponi il prossimo passo.";

/** Primo prompt: titolo e riepilogo dell'attività, poi la richiesta dell'utente. */
export function buildActivityPrompt(activity: Activity, request: string): string {
  const lines = [`Continuiamo il lavoro sull'attività "${activity.title}".`];
  const s = parseActivitySummary(activity.summary);
  if (s) {
    lines.push("", "Contesto dalle sessioni precedenti (riepilogo automatico, può essere impreciso):");
    if (s.obiettivo) lines.push(`Obiettivo: ${s.obiettivo}`);
    if (s.fatto.length) lines.push("Fatto:", ...s.fatto.map((f) => `- ${f}`));
    if (s.da_fare.length) lines.push("Da fare:", ...s.da_fare.map((f) => `- ${f}`));
    if (s.file_toccati.length) lines.push(`File toccati: ${s.file_toccati.join(", ")}`);
  }
  lines.push("", request.trim() || DEFAULT_REQUEST);
  return lines.join("\n");
}

function clearPending() {
  pending = null;
  unlisten?.();
  unlisten = null;
  if (expiryTimer) clearTimeout(expiryTimer);
  expiryTimer = null;
}

/**
 * Prepara il prompt per la prossima chat nuova in `projectPath` e collega
 * all'attività la sessione che ne nascerà. Il chiamante poi apre la chat.
 */
export async function launchActivitySession(
  activity: Activity,
  projectPath: string,
  request: string
): Promise<void> {
  clearPending();
  const launch: PendingLaunch = {
    activityId: activity.id,
    projectPath: normalizePath(projectPath),
    prompt: buildActivityPrompt(activity, request),
    createdAt: Date.now(),
  };
  pending = launch;
  expiryTimer = setTimeout(clearPending, PENDING_TTL_MS);

  const stop = await listen<string>("claude-output", (event) => {
    // Si collega solo dopo che la chat ha inviato il prompt
    if (pending !== launch || launch.prompt !== null) return;
    let msg: any;
    try {
      msg = JSON.parse(event.payload);
    } catch {
      return;
    }
    if (msg?.type !== "system" || msg.subtype !== "init" || !msg.session_id) return;
    if (msg.cwd && normalizePath(msg.cwd) !== launch.projectPath) return;

    clearPending();
    api
      .assignSession(msg.session_id, launch.activityId)
      .then(() =>
        window.dispatchEvent(
          new CustomEvent("activity-session-linked", {
            detail: { sessionId: msg.session_id, activityId: launch.activityId },
          })
        )
      )
      .catch((err) => console.error("Collegamento della sessione all'attività non riuscito:", err));
  });
  // Nel frattempo potrebbe essere stato annullato o sostituito
  if (pending === launch) unlisten = stop;
  else stop();
}

/** Per una chat nuova: il prompt in sospeso per questo progetto, una volta sola. */
export function takeActivityPrompt(projectPath: string): string | null {
  if (!pending || pending.prompt === null) return null;
  if (Date.now() - pending.createdAt > PENDING_TTL_MS) {
    clearPending();
    return null;
  }
  if (normalizePath(projectPath) !== pending.projectPath) return null;
  const prompt = pending.prompt;
  pending.prompt = null;
  return prompt;
}
