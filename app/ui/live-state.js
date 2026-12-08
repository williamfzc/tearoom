// Canonical live-state presentation, indicator primitives, and ticking elapsed clock
// shared across the rail, Bot Direct Chat, Project Board, Task Peek, and Terminal.
import { element, formatDuration, formatRelativeTime } from "./ui.js";

export const ACTIVE_WORKER_STATES = new Set(["pending", "launching", "running"]);

const WORKER_STATES = {
  pending: { tone: "waking", label: "Queued", live: true },
  launching: { tone: "waking", label: "Launching…", live: true },
  running: { tone: "working", label: "Running", live: true },
  done: { tone: "done", label: "Completed", live: false },
  failed: { tone: "failed", label: "Failed", live: false },
  canceled: { tone: "warn", label: "Canceled", live: false },
  lost: { tone: "needs", label: "Needs review", live: false },
  unconfirmed: { tone: "needs", label: "Unconfirmed", live: false },
};

export function workerStateInfo(worker) {
  const active = ACTIVE_WORKER_STATES.has(worker?.state);
  if (active && worker?.stop_requested) return { tone: "warn", label: "Stopping…", live: true };
  if (active && worker?.panelStatus === "blocked") return { tone: "needs", label: "Blocked", live: true };
  if (active && worker?.panelStatus === "error") return { tone: "needs", label: "Error", live: true };
  return WORKER_STATES[worker?.state] || { tone: "off", label: String(worker?.state || "Unknown"), live: false };
}

export function botLiveState(bot, session = null) {
  const source = session || bot || {};
  const state = source.status?.state || source.status || bot?.status?.state || bot?.status || "";
  const activity = String(source.activity ?? bot?.activity ?? "").trim();
  const unread = Number(source.unread ?? bot?.unread ?? 0);
  const attention = String(source.attention ?? bot?.attention ?? "").trim();
  const activeCount = Number(bot?.activeCount ?? 0);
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

export function liveDot(tone, label = "") {
  const dot = element("span", `live-dot is-${tone || "off"}`);
  if (label) {
    dot.title = label;
    dot.setAttribute("role", "img");
    dot.setAttribute("aria-label", label);
  } else {
    dot.setAttribute("aria-hidden", "true");
  }
  return dot;
}

export function statePill(tone, label, { title = "", compact = false } = {}) {
  const pill = element("span", `state-pill is-${tone || "off"}${compact ? " is-compact" : ""}`);
  if (title) pill.title = title;
  pill.append(liveDot(tone), element("span", "state-pill-text", label));
  return pill;
}

export function liveElapsed(startedMs, className = "live-elapsed") {
  if (typeof startedMs !== "number" || Number.isNaN(startedMs)) return null;
  const node = element("span", className, formatDuration(startedMs));
  node.dataset.liveSince = String(startedMs);
  return node;
}

let clockTimer = null;
export function startLiveClock() {
  if (clockTimer) return;
  clockTimer = setInterval(() => {
    if (document.hidden) return;
    for (const node of document.querySelectorAll("[data-live-since]")) {
      const started = Number(node.dataset.liveSince);
      if (!Number.isNaN(started)) node.textContent = formatDuration(started);
    }
    for (const node of document.querySelectorAll("[data-relative-time]")) {
      const iso = node.dataset.relativeTime;
      if (iso) node.textContent = formatRelativeTime(iso);
    }
  }, 1000);
}
