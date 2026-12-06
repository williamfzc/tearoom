// Task Workers section: flat status rows with elapsed duration and live terminal/stop controls.
import { transport } from "./transport.js";
import { agentDisplayName, element, formatDuration } from "./ui.js";

const activeStates = new Set(["pending", "launching", "running"]);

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

export function renderWorkersPanel(_task, workers = [], onTerminal, mutate) {
  const section = element("section", "workers-section");
  section.append(element("h2", "section-title", workers.length ? `Workers ${workers.length}` : "Workers"));
  if (!workers.length) {
    section.append(element("p", "muted workers-empty", "No workers yet."));
    return section;
  }

  const list = element("div", "worker-list");
  for (const worker of workers) {
    const active = activeStates.has(worker.state);
    const row = element("div", "worker-row");
    row.dataset.workerId = worker.id;
    const state = worker.panelStatus || worker.state;
    const agent = agentDisplayName(worker.command);
    const duration = formatDuration(worker.started_ms ?? worker.startedMs, worker.finished_ms ?? worker.finishedMs);

    row.append(element("span", `status-dot ${["blocked", "error"].includes(state) ? "needs-you" : worker.state}`));
    const title = element("span", "worker-summary", workerLabel(worker));
    title.title = worker.id;
    row.append(title);
    if (duration) row.append(element("span", "worker-duration", duration));
    row.append(element("span", "muted worker-state", worker.stop_requested ? "Stopping" : worker.state));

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
    list.append(row);
  }
  section.append(list);
  return section;
}
