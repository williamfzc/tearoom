// Task Workers tab panel: Agent provenance, elapsed duration, live terminal controls, and spawn form.
import { idempotency, transport } from "./transport.js";
import { agentDisplayName, element, formatDuration, parseCommandArgv } from "./ui.js";

const activeStates = new Set(["pending", "launching", "running"]);

function button(text, className, action) {
  const node = element("button", className, text);
  node.type = "button";
  if (action) node.addEventListener("click", action);
  return node;
}

function field(tag, name, label, value = "") {
  const node = document.createElement(tag);
  node.name = name;
  node.setAttribute("aria-label", label);
  node.placeholder = label;
  node.value = value;
  return node;
}

function workerLabel(worker) {
  const firstLine = String(worker.prompt || "").split("\n").find((l) => l.trim());
  return firstLine ? firstLine.trim() : worker.id;
}

export function renderWorkersPanel(task, workers = [], onTerminal, mutate, onError) {
  const host = element("div", "peek-tab-panel");
  const attended = new Set((task.needsYou || []).filter((item) => item?.reason === "attention" && item.worker).map((item) => item.worker));

  if (workers.length) {
    const card = element("div", "card-list");
    for (const worker of workers) {
      const active = activeStates.has(worker.state);
      const row = element("div", "worker-row");
      row.dataset.workerId = worker.id;
      const state = worker.panelStatus || worker.state;
      const agent = agentDisplayName(worker.command);
      const started = worker.started_ms ?? worker.startedMs;
      const finished = worker.finished_ms ?? worker.finishedMs;
      const duration = formatDuration(started, finished);

      row.append(element("span", `status-dot ${attended.has(worker.id) || ["blocked", "error"].includes(state) ? "needs-you" : worker.state}`));
      if (agent) row.append(element("span", "worker-agent", agent));
      const title = element("strong", "worker-summary", workerLabel(worker));
      title.title = worker.id;
      row.append(title);
      if (duration) row.append(element("span", "worker-duration", duration));
      row.append(element("span", "muted", worker.stop_requested ? "Stopping" : worker.state));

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
        row.append(element("span", "muted", [exit, signal].filter(Boolean).join(" · ")));
      }
      const tail = worker.diagnostic_tail ?? worker.diagnosticTail;
      if (tail) {
        const raw = element("details", "diagnostic");
        raw.append(element("summary", "", "Diagnostic tail"), element("pre", "", tail));
        row.append(raw);
      }
      card.append(row);
    }
    host.append(card);
  } else {
    host.append(element("p", "muted", "No Workers yet."));
  }

  if (!["delivered", "canceled"].includes(task.status)) {
    const spawn = button("Spawn worker", "secondary", () => {
      spawn.hidden = true;
      host.append(spawnForm(task.id, mutate, onError, () => { spawn.hidden = false; spawn.focus(); }));
    });
    host.append(spawn);
  }
  return host;
}

function spawnForm(task, mutate, onError, close) {
  const form = element("form", "worker-form");
  const prompt = field("textarea", "worker_prompt", "Worker prompt");
  prompt.required = true;
  const cwd = field("input", "worker_cwd", "Working directory (optional)");
  const agentChoice = field("select", "worker_agent", "Agent preset");
  const command = field("input", "worker_command", "Command argv");
  command.hidden = true;
  agentChoice.append(new Option("Custom command", "custom"));
  const submit = element("button", "primary", "Start worker");
  const showChoice = () => {
    command.hidden = agentChoice.value !== "custom";
    command.required = !command.hidden;
  };
  agentChoice.addEventListener("change", showChoice);
  transport.agents().then(({ agents }) => {
    const installed = (agents || []).filter((agent) => agent.installed);
    for (const agent of installed) {
      const key = agent.id || agent.name;
      agentChoice.add(new Option(agent.label || agent.name || key, key), agentChoice.lastElementChild);
    }
    if (installed.length && !command.value) agentChoice.selectedIndex = 0;
    showChoice();
  }).catch(() => showChoice());
  showChoice();
  let previous = "";
  let key;
  const cancel = () => { form.remove(); close(); };
  form.append(prompt, agentChoice, command, cwd, submit, button("Cancel", "secondary", cancel));
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    let args;
    try {
      args = {
        task,
        prompt: prompt.value.trim(),
        cwd: cwd.value.trim() || undefined,
        ...(agentChoice.value === "custom" ? { command: parseCommandArgv(command.value) } : { agent: agentChoice.value }),
      };
    } catch (error) {
      onError(error);
      return;
    }
    if (!args.prompt) return;
    const signature = JSON.stringify(args);
    if (signature !== previous) { previous = signature; key = idempotency("worker-spawn"); }
    submit.disabled = true;
    if (await mutate(() => transport.workerSpawn({ ...args, idempotencyKey: key }))) cancel();
    submit.disabled = false;
  });
  return form;
}
