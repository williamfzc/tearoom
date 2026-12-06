// Task canvas and Side Peek: status, deliverables, one-shot Workers, and audit Records.
import { renderPreviewTrigger } from "./media-preview.js";
import { idempotency, transport } from "./transport.js";
import { copyText, element, needsYouLabel, parseCommandArgv, taskStatusLabels } from "./ui.js";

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

export function renderTaskInspector(task, options) {
  const { peek, records, workers, onExpand, onClose, onProject, onRefresh, onError } = options;
  const host = element("div", peek ? "peek-panel" : "f6-canvas task-full");
  if (!task?.id) return host;
  const project = task.project_id || task.projectId;
  const header = element("header", "f6-head");
  const title = element("div", "f6-title");
  const heading = element("h1", "room-title", task.title);
  title.append(element("span", "f6-number", `#${task.number}`), heading);
  const controls = element("div", "task-actions");
  header.append(title, controls);
  if (peek) {
    const expand = button("⤢", "icon-button", () => onExpand(task.id));
    expand.setAttribute("aria-label", "Expand Task");
    const close = button("×", "icon-button", onClose);
    close.setAttribute("aria-label", "Close Task");
    controls.append(expand, close);
  }
  host.append(header);
  // Mutations report refusals to the persistent workspace notice so a poll
  // re-render cannot detach the message mid-flight.
  const mutate = async (operation) => {
    onError?.(null);
    try {
      await operation();
      await onRefresh();
      return true;
    } catch (error) {
      onError?.(error);
      return false;
    }
  };

  const actions = element("div", "task-actions");
  if (project) actions.append(button("← Project", "crumb", () => onProject(project)));
  const status = field("select", "status", "Status");
  for (const [value, label] of Object.entries(taskStatusLabels)) {
    if (value === "reopened" && !["delivered", "canceled"].includes(task.status)) continue;
    status.append(new Option(label, value));
  }
  status.value = task.status;
  const statusKeys = new Map();
  status.addEventListener("change", async () => {
    const set = status.value;
    if (!statusKeys.has(set)) statusKeys.set(set, idempotency("task-status"));
    status.disabled = true;
    if (!await mutate(() => transport.taskStatus({
      task: task.id, set, text: `Set to ${taskStatusLabels[set]}`, idempotencyKey: statusKeys.get(set),
    }))) status.value = task.status;
    status.disabled = false;
  });
  actions.append(status, button("Open Task files", "secondary",
    () => transport.taskFilesOpen({ task: task.id }).catch(onError)));
  if (task.joinRecipe) actions.append(button("Copy CLI link", "secondary", () => copyText(task.joinRecipe).catch(onError)));
  host.append(actions);

  const needsLines = [...new Set((task.needsYou || []).flatMap((item) => {
    if (typeof item === "string") return item === "blocked" ? [] : [needsYouLabel(item)];
    if (item.reason === "attention" && item.worker) {
      return [`${needsYouLabel("attention")} · Worker ${item.worker}${item.state ? ` (${item.state})` : ""}`];
    }
    return item.reason === "blocked" ? [] : [needsYouLabel(item.reason)];
  }))];
  if (needsLines.length) host.append(element("div", "attention-banner", needsLines.join(" · ")));
  host.append(renderDetails(task, mutate), renderWorkers(task, workers, options.onTerminal, mutate, onError));

  if (task.files?.length) {
    const files = section("Deliverables");
    for (const file of task.files) files.append(renderPreviewTrigger(task.id, file));
    host.append(files);
  }
  host.append(renderAudit(task.id, records, mutate));
  return host;
}

function section(title) {
  const host = element("section", "inspector-section");
  host.append(element("h2", "section-title", title));
  return host;
}

function renderDetails(task, mutate) {
  const host = element("div", "task-details");
  if (task.description) host.append(element("p", "task-description", task.description));
  if (task.tags?.length) host.append(element("div", "tag-line", task.tags.map((tag) => `#${tag}`).join(" ")));
  const details = element("details", "task-edit");
  details.append(element("summary", "", "Edit Task details"));
  const form = element("form", "worker-form");
  const title = field("input", "title", "Task title", task.title);
  title.required = true;
  const description = field("textarea", "description", "Task description", task.description || "");
  const tags = field("input", "tags", "Tags, separated by commas", (task.tags || []).join(", "));
  const save = element("button", "secondary", "Save Task details");
  form.append(title, description, tags, save);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const existing = task.tags || [];
    const current = [...new Set(tags.value.split(",").map((tag) => tag.trim().replace(/^#/, "")).filter(Boolean))];
    save.disabled = true;
    if (await mutate(() => transport.taskUpdate({
      task: task.id, title: title.value.trim(), description: description.value,
      addTags: current.filter((tag) => !existing.includes(tag)),
      removeTags: existing.filter((tag) => !current.includes(tag)),
    }))) details.open = false;
    save.disabled = false;
  });
  details.append(form);
  host.append(details);
  return host;
}

function renderWorkers(task, workers = [], onTerminal, mutate, onError) {
  const host = section("Workers");
  const attended = new Set((task.needsYou || []).filter((item) => item?.reason === "attention" && item.worker).map((item) => item.worker));
  for (const worker of workers) {
    const active = activeStates.has(worker.state);
    const label = worker.id;
    const row = element("div", "worker-row");
    row.dataset.workerId = worker.id;
    const state = worker.panelStatus || worker.state;
    row.append(element("span", `status-dot ${attended.has(worker.id) || ["blocked", "error"].includes(state) ? "needs-you" : worker.state}`));
    row.append(element("strong", "mono", label), element("span", "muted", worker.stop_requested ? "Stopping" : worker.state));
    if (active) {
      const attach = button(">_", "terminal-trigger", () => onTerminal(worker.id, label));
      attach.setAttribute("aria-label", "Open Worker terminal");
      const stop = button("Stop", "danger-btn", async () => {
        stop.disabled = true;
        if (!await mutate(() => transport.workerStop({ worker: worker.id }))) stop.disabled = false;
      });
      stop.disabled = Boolean(worker.stop_requested);
      row.append(attach, stop);
      if (["blocked", "error"].includes(state)) {
        const banner = element("div", "attention-banner", state === "error" ? "Worker terminal reported an error" : "Worker terminal is blocked");
        banner.append(button("Open terminal", "secondary", () => onTerminal(worker.id, label)));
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
    host.append(row);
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
    if (signature !== previous) {
      previous = signature;
      key = idempotency("worker-spawn");
    }
    submit.disabled = true;
    if (await mutate(() => transport.workerSpawn({ ...args, idempotencyKey: key }))) cancel();
    submit.disabled = false;
  });
  return form;
}

function renderAudit(task, records = [], mutate) {
  const host = section("Task activity");
  for (const record of records) {
    const content = record.content;
    const detail = typeof content === "string" ? content : content?.text || content?.note || content?.type || JSON.stringify(content);
    const row = element("div", "audit-row");
    row.append(element("span", "record-meta", `e${record.seq} · ${record.author || "tearoom"}`),
      element("p", "record-text", detail));
    host.append(row);
  }
  const form = element("form", "worker-form");
  const note = field("textarea", "task_note", "Add a Task note");
  const submit = element("button", "secondary", "Add note");
  note.required = true;
  form.append(note, submit);
  let lastText;
  let key;
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const text = note.value.trim();
    if (!text) return;
    if (text !== lastText) key = idempotency("task-note");
    lastText = text;
    submit.disabled = true;
    if (await mutate(() => transport.taskNote({ task, text, idempotencyKey: key }))) {
      note.value = "";
      lastText = undefined;
    }
    submit.disabled = false;
  });
  host.append(form);
  return host;
}
