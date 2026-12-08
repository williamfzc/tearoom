// Active Task Worker bar: the only top-of-peek Worker surface; settled runs stay in Activity.
import { ACTIVE_WORKER_STATES, liveDot, liveElapsed, workerStateInfo } from "./live-state.js";
import { transport } from "./src/ipc/transport.ts";
import { agentDisplayName, element, icon } from "./ui.js";

function button(text, className, action) {
  const node = element("button", className, text);
  node.type = "button";
  if (action) node.addEventListener("click", action);
  return node;
}

const firstLine = (text) => String(text || "").split("\n").map((line) => line.trim()).find(Boolean) || "";

export function renderActiveWorkers(task, workers = [], onTerminal, mutate) {
  const active = workers.filter((worker) => ACTIVE_WORKER_STATES.has(worker.state));
  if (!active.length) return null;

  const activeIds = new Set(active.map((worker) => worker.id));
  const blockedEntry = (task.needsYou || []).find((item) => item?.reason === "blocked" && activeIds.has(item.worker));
  const blockedWorker = active.find((worker) => ["blocked", "error"].includes(worker.panelStatus));
  const blockedId = blockedEntry?.worker || blockedWorker?.id;
  const box = element("section", `active-workers${blockedId ? " is-needs" : ""}`);

  for (const worker of active) {
    const info = workerStateInfo(worker);
    const agent = agentDisplayName(worker.command) || "worker";
    const row = element("div", "active-worker-row");
    row.dataset.workerId = worker.id;
    row.append(liveDot(info.tone, info.label));
    const name = element("span", "active-worker-name", agent);
    name.title = worker.id;
    const summary = element("span", "active-worker-summary", worker.panelActivity || firstLine(worker.prompt) || info.label);
    summary.title = worker.prompt || worker.id;
    row.append(name, summary);
    const elapsedSince = worker.started_ms ?? worker.startedMs ?? Date.parse(worker.created);
    const elapsed = liveElapsed(elapsedSince, "worker-duration");
    if (elapsed) row.append(elapsed);

    if (onTerminal) {
      const attach = button(">_", "terminal-trigger", () => onTerminal(worker.id, `${agent} · ${worker.id}`));
      attach.setAttribute("aria-label", "Open Worker terminal");
      row.append(attach);
    }
    if (mutate) {
      const stop = button("Stop", "danger-btn", async () => {
        stop.disabled = true;
        if (!await mutate(() => transport.workerStop({ worker: worker.id }))) stop.disabled = false;
      });
      stop.disabled = Boolean(worker.stop_requested);
      row.append(stop);
    }
    box.append(row);
  }

  if (blockedId) {
    const state = blockedEntry?.state || blockedWorker?.panelStatus;
    const strip = element("div", "needs-strip active-worker-needs");
    const info = element("div", "needs-strip-info");
    info.append(icon("alert", 15), element("span", "needs-strip-text",
      `Needs you · ${state === "error" ? "Worker terminal error" : "Blocked terminal"}`));
    strip.append(info);
    if (onTerminal) {
      strip.append(button("Open terminal", "secondary", () => {
        const worker = active.find((item) => item.id === blockedId);
        const agent = agentDisplayName(worker?.command) || "worker";
        onTerminal(blockedId, `${agent} · ${blockedId}`);
      }));
    }
    box.append(strip);
  }
  return box;
}
