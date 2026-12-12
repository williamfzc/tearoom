// Bot state labels and send expectations shared by navigation, Direct Chat,
// and Task comments. Reads the IPC status string and the state object used by
// renderer fixtures.
import type { BotSession, BotSummary, LivePanelState } from "../ipc/types";
import type { SendMode } from "./sendMode";

type LiveBot = Partial<Pick<BotSummary, "status" | "activity" | "unread" | "attention" | "activeCount">>;

function stateName(value: LivePanelState | undefined) {
  return typeof value === "string" ? value : value?.state || value?.status || "";
}

/** Whether an observed session has a turn that can be stopped. */
export function botSessionStoppable(session?: BotSession | null) {
  const state = stateName(session?.status);
  return state === "working" || state === "blocked";
}

export function botLiveState(bot?: LiveBot | null, session?: BotSession | null) {
  const state = stateName(session?.status) || stateName(bot?.status);
  const activity = String(session?.activity ?? bot?.activity ?? "").trim();
  const unread = session?.unread ?? bot?.unread ?? 0;
  const attention = String(session?.attention ?? bot?.attention ?? "").trim();
  const activeCount = bot?.activeCount ?? 0;
  if (attention) return { tone: "needs", label: "Needs attention", detail: attention, live: true };
  if (state === "blocked" || state === "error") {
    return { tone: "needs", label: state === "error" ? "Terminal error" : "Blocked", detail: activity, live: true };
  }
  if (state === "working") return { tone: "working", label: "Working", detail: activity, live: true };
  if (unread > 0) return { tone: "working", label: "Working", detail: "", live: true };
  if (activeCount > 0) {
    return { tone: "working", label: `${activeCount} worker${activeCount > 1 ? "s" : ""} running`, detail: "", live: true };
  }
  if (state === "idle" || state === "done") return { tone: "ready", label: "Ready", detail: "", live: false };
  return { tone: "off", label: "Not running", detail: "", live: false };
}

/** One Bot a send will reach, and whether that Bot is working right now. */
export interface SendTarget {
  name: string;
  working: boolean;
}

/**
 * What pressing send will do, stated before anything is queued.
 * Chat reaches one Bot; a Task comment reaches every mentioned or assigned Bot.
 */
export function deliveryHint(targets: SendTarget[], mode: "chat" | "comment", sendMode: SendMode = "enter_queue"): string {
  if (!targets.length) return "";
  const follow = sendMode === "enter_followup";
  if (mode === "chat") return targets[0]!.working ? (follow ? "Enter to follow up · ⌘↵ queue" : "Enter to queue · ⌘↵ follow-up") : "";
  const idle = targets.filter((target) => !target.working).map((target) => `@${target.name}`);
  const busy = targets.filter((target) => target.working).map((target) => `@${target.name}`);
  if (!busy.length) return `Wakes ${idle.join(", ")}`;
  if (!idle.length) return follow ? `Follows up ${busy.join(", ")} · ⌘↵ queue` : `Queues for ${busy.join(", ")} · ⌘↵ follow-up`;
  return `Wakes ${idle.join(", ")} · ${follow ? "follows up" : "queues for"} ${busy.join(", ")}`;
}
