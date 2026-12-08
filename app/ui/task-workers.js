// Task Workers section: flat status rows with elapsed duration and live terminal/stop controls.
import { ACTIVE_WORKER_STATES, liveDot, liveElapsed, statePill, workerStateInfo } from "./live-state.js";
import { transport } from "./transport.js";
import { agentDisplayName, element, formatDuration } from "./ui.js";

const openHistory = new Set();

function button(text, className, action) {
  const node = element("button", className, text);
  node.type = "button";
  if (action) node.addEventListener("click", action);
  return node;
}

function workerLabel(worker) {
  const firstLine = String(worker.prompt || "").split("\n").find((l) => l.trim());
  return firstLine ? firstLine.trim() : worker.id;
}

export function renderWorkersPanel(task, workers = [], onTerminal, mutate) {
  const section = element("section", "workers-section");
  if (!workers.length) {
    section.append(element("p", "muted workers-empty", "No workers yet."));
    return section;
  }

  const list = element("div", "worker-list");
  const history = element("details", "worker-history");
  const past = element("div", "worker-list");
  history.open = openHistory.has(task.id);
  history.addEventListener("toggle", () => {
    if (history.open) openHistory.add(task.id);
    else openHistory.delete(task.id);
  });
  for (const worker of [...workers].reverse()) {
    const active = ACTIVE_WORKER_STATES.has(worker.state);
    const row = element("div", "worker-row");
    row.dataset.workerId = worker.id;
    const state = worker.panelStatus || worker.state;
    const info = workerStateInfo(worker);
    const agent = agentDisplayName(worker.command);
    const startedMs = worker.started_ms ?? worker.startedMs;
    const finishedMs = worker.finished_ms ?? worker.finishedMs;
    const duration = active ? liveElapsed(startedMs, "worker-duration") : formatDuration(startedMs, finishedMs);

    row.append(liveDot(info.tone, info.label));
    const title = element("span", "worker-summary", workerLabel(worker));
    title.title = worker.id;
    row.append(title);
    if (duration) row.append(typeof duration === "string" ? element("span", "worker-duration", duration) : duration);
    row.append(statePill(info.tone, info.label, { compact: true }));

    if (active) {
      const attach = button(">_", "terminal-trigger", () => onTerminal(worker.id, agent ? `${agent} · ${worker.id}` : worker.id));
      attach.setAttribute("aria-label", "Open Worker terminal");
      const stop = button("Stop", "danger-btn", async () => {
        stop.disabled = true;
        if (!await mutate(() => transport.workerStop({ worker: worker.id }))) stop.disabled = false;
      });
      stop.disabled = Boolean(worker.stop_requested);
      row.append(attach, stop);
      if (["blocked", "error"].includes(state)) {
        const banner = element("div", "attention-banner", state === "error" ? "Worker terminal reported an error" : "Worker terminal is blocked");
        banner.append(button("Open terminal", "secondary", () => onTerminal(worker.id, agent ? `${agent} · ${worker.id}` : worker.id)));
        row.append(banner);
      }
    }
    if (worker.error) row.append(element("span", "error", worker.error));
    if (worker.exit_code != null || worker.signal != null) {
      const exit = worker.exit_code == null ? "" : `Exit ${worker.exit_code}`;
      const signal = worker.signal == null ? "" : `Signal ${worker.signal}`;
      row.append(element("span", "muted worker-state", [exit, signal].filter(Boolean).join(" · ")));
    }
    const tail = worker.diagnostic_tail ?? worker.diagnosticTail;
    if (tail) {
      const raw = element("details", "diagnostic");
      raw.append(element("summary", "", "Diagnostic tail"), element("pre", "", tail));
      row.append(raw);
    }
    (active ? list : past).append(row);
  }
  if (list.childElementCount) section.append(list);
  if (past.childElementCount) {
    history.append(element("summary", "", `Past runs (${past.childElementCount})`), past);
    section.append(history);
  }
  return section;
}
