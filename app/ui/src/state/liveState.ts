// Bot state labels shared by navigation and Direct Chat.
// Reads the IPC status string and the state object used by renderer fixtures.
import type { BotSession, BotSummary, LivePanelState } from "../ipc/types";

type LiveBot = Partial<Pick<BotSummary, "status" | "activity" | "unread" | "attention" | "activeCount">>;

function stateName(value: LivePanelState | undefined) {
  return typeof value === "string" ? value : value?.state || value?.status || "";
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
  if (unread > 0) return { tone: "waking", label: "Waking…", detail: "", live: true };
  if (activeCount > 0) {
    return { tone: "working", label: `${activeCount} worker${activeCount > 1 ? "s" : ""} running`, detail: "", live: true };
  }
  if (state === "idle" || state === "done") return { tone: "ready", label: "Ready", detail: "", live: false };
  return { tone: "off", label: "Not running", detail: "", live: false };
}
