// Focused Task Side Peek: Criteria, single-row Status/Assignees/Workers strip, Decisions, Timeline, and Comment bar.
import { ACTIVE_WORKER_STATES, liveDot } from "./live-state.js";
import { renderPreviewTrigger, fileName } from "./media-preview.js";
import { renderTaskComposerBar, renderTaskDecisions, renderTaskTimeline } from "./task-timeline.js";
import { renderWorkersPanel } from "./task-workers.js";
import { idempotency, transport } from "./transport.js";
import { copyText, element, icon, needsYouLabel, renderRichText, taskStatusLabels } from "./ui.js";

const editOpen = new Set();
const workersOpen = new Set();

const button = (text, className, action) => {
  const node = element("button", className, text);
  node.type = "button";
  if (action) node.addEventListener("click", action);
  return node;
};

function field(tag, name, label, value = "") {
  const node = Object.assign(document.createElement(tag), { name, placeholder: label, value });
  node.setAttribute("aria-label", label);
  return node;
}

export function renderTaskInspector(task, options) {
  const { projectTitle, bots = [], records = [], workers = [], onClose, onTerminal, onDelete, onRefresh, onError, onCopyCli } = options;
  const host = element("div", "peek-panel");
  if (!task?.id) return host;

  const mutate = async (operation) => {
    onError?.(null);
    try { await operation(); await onRefresh(); return true; } catch (error) { onError?.(error); return false; }
  };

  const scroll = element("div", "peek-scroll");
  const bar = element("header", "peek-bar");
  bar.setAttribute("data-tauri-drag-region", "deep");
  const left = element("div", "peek-bar-left");
  if (projectTitle) left.append(element("span", "peek-project", projectTitle));
  left.append(element("span", "f6-number", `#${task.number || ""}`));

  const right = element("div", "head-actions");
  right.append(taskMenu(task, mutate, onDelete, onError, onCopyCli));
  const close = button("×", "icon-button", onClose);
  close.setAttribute("aria-label", "Close Task");
  right.append(close);
  bar.append(left, right);
  scroll.append(bar);

  const hero = element("div", "peek-hero");
  const title = element("h1", "peek-title", task.title);
  title.id = "peek-title";
  hero.append(title);
  if (task.statusNote) {
    hero.append(element("p", "task-status-note", `${taskStatusLabels[task.status] || task.status}: ${task.statusNote}`));
  }
  if (editOpen.has(task.id)) hero.append(editForm(task, mutate));
  if (task.description) {
    const criteria = element("section", "criteria-box");
    criteria.append(element("span", "section-title", "Completion criteria"));
    const body = element("div", "task-description");
    renderRichText(body, task.description);
    criteria.append(body);
    hero.append(criteria);
  }
  scroll.append(hero);

  scroll.append(metaStrip(task, bots, workers, onTerminal, mutate));
  renderWorkerAttentionStrip(scroll, task, onTerminal);

  const decisions = renderTaskDecisions(task, bots, mutate);
  if (decisions) scroll.append(decisions);

  if (workersOpen.has(task.id)) {
    const box = element("div", "workers-drawer");
    box.append(renderWorkersPanel(task, workers, onTerminal, mutate));
    scroll.append(box);
  }

  if (task.files?.length) {
    const filesSec = element("section", "files-section");
    const filesHead = element("div", "section-heading");
    const openFiles = button("Open folder", "secondary", () => transport.taskFilesOpen({ task: task.id }).catch(onError));
    openFiles.title = "Open the Task files folder";
    filesHead.append(element("h2", "section-title", `Files ${task.files.length}`), openFiles);
    filesSec.append(filesHead);
    for (const file of task.files) if (fileName(file)) filesSec.append(renderPreviewTrigger(task.id, file));
    scroll.append(filesSec);
  }

  scroll.append(renderTaskTimeline(task, records, workers, bots, onTerminal, mutate));
  host.append(scroll, renderTaskComposerBar(task, bots, mutate));
  return host;
}

function metaStrip(task, bots, workers, _onTerminal, mutate) {
  const strip = element("div", "task-meta-strip");
  strip.append(statusControl(task, mutate));

  const assignees = element("div", "assignee-strip");
  assignees.append(element("span", "meta-label", "Assigned"));
  const botMap = new Map(bots.map((b) => [b.id, b]));
  for (const id of task.assignees || []) {
    const name = botMap.get(id)?.name || id;
    const pill = element("span", "assignee-pill");
    pill.append(element("span", "", `@${name}`));
    const remove = button("×", "assignee-remove", () => mutate(() =>
      transport.taskUpdate({ task: task.id, unassignBots: [id] })));
    remove.setAttribute("aria-label", `Unassign @${name}`);
    pill.append(remove);
    assignees.append(pill);
  }

  const available = bots.filter((b) => !(task.assignees || []).includes(b.id));
  if (available.length) {
    const picker = element("details", "assignee-picker");
    const add = element("summary", "assignee-add", "+ Assign");
    add.title = "Assign Bot";
    add.setAttribute("aria-label", "Assign Bot");
    const menu = element("div", "menu-panel assignee-menu");
    for (const bot of available) {
      menu.append(button(`@${bot.name}`, "menu-item", () => {
        picker.open = false;
        mutate(() => transport.taskUpdate({ task: task.id, assignBots: [bot.id] }));
      }));
    }
    picker.append(add, menu);
    assignees.append(picker);
  } else if (!(task.assignees || []).length) {
    assignees.append(element("span", "muted", "Unassigned"));
  }

  const activeWorkers = workers.filter((w) => ACTIVE_WORKER_STATES.has(w.state)).length;
  const workersBtn = button("", `workers-toggle-pill${activeWorkers ? " is-active" : ""}`, () => {
    if (workersOpen.has(task.id)) workersOpen.delete(task.id);
    else workersOpen.add(task.id);
    const panel = workersBtn.closest(".peek-panel");
    const drawer = panel?.querySelector(".workers-drawer");
    if (drawer) drawer.remove();
    else {
      const box = element("div", "workers-drawer");
      box.append(renderWorkersPanel(task, workers, _onTerminal, mutate));
      strip.after(box);
    }
    workersBtn.setAttribute("aria-expanded", String(workersOpen.has(task.id)));
  });
  if (activeWorkers) workersBtn.append(liveDot("working"), document.createTextNode(`${activeWorkers} running · Workers ${workers.length}`));
  else workersBtn.textContent = `Workers ${workers.length}`;
  workersBtn.setAttribute("aria-expanded", String(workersOpen.has(task.id)));

  strip.append(assignees, workersBtn);
  return strip;
}

function statusControl(task, mutate) {
  const status = field("select", "status", "Status");
  status.className = "status-select";
  for (const [value, label] of Object.entries(taskStatusLabels)) {
    if (value === "reopened" && !["delivered", "canceled"].includes(task.status)) continue;
    status.append(new Option(label, value));
  }
  status.value = task.status;
  let retry;
  const saveStatus = async (set, text) => {
    if (retry?.set !== set || retry.text !== text) retry = { set, text, key: idempotency("task-status") };
    status.disabled = true;
    const saved = await mutate(() => transport.taskStatus({ task: task.id, set, text, idempotencyKey: retry.key }));
    if (saved) retry = null;
    status.disabled = false;
    return saved;
  };
  status.addEventListener("change", async () => {
    const set = status.value;
    status.parentElement.querySelector(".task-status-form")?.remove();
    if (["waiting", "delivered", "canceled", "reopened"].includes(set) ||
        (set === "in_progress" && ["delivered", "canceled"].includes(task.status))) {
      status.value = task.status;
      const form = statusReasonForm(set, task.waiting_wake_seq, saveStatus, () => status.focus());
      status.parentElement.append(form);
      form.elements.status_reason.focus();
    } else if (!await saveStatus(set, "")) status.value = task.status;
  });
  return status;
}

function statusReasonForm(set, waitingWakeSeq, saveStatus, restoreFocus) {
  const [label, reasonLabel] = {
    waiting: ["Mark as waiting", "Why is this Task waiting?"],
    delivered: ["Mark delivered", "What was delivered?"],
    canceled: ["Cancel Task", "Why cancel this Task?"],
    reopened: ["Reopen Task", "Why reopen this Task?"],
    in_progress: ["Reopen Task", "Why reopen this Task?"],
  }[set] || ["Save status", "Reason for changing status"];
  const form = element("form", "task-status-form");
  const reason = field("input", "status_reason", reasonLabel);
  reason.className = "text-input";
  reason.required = true;
  const submit = element("button", "primary", label);
  submit.disabled = true;
  reason.addEventListener("input", () => { submit.disabled = !reason.value.trim(); });
  const cancel = button(set === "canceled" ? "Keep status" : "Cancel", "secondary", () => { form.remove(); restoreFocus(); });
  const actions = element("div", "inline-form");
  actions.append(submit, cancel);
  if (["delivered", "canceled"].includes(set)) {
    const wakeNote = waitingWakeSeq != null ? ` Linked Wake e${waitingWakeSeq} will also be canceled.` : " Any linked waiting Wake is also canceled.";
    const impact = element("p", "muted", `Closing this Task stops any active Workers.${wakeNote}`);
    impact.id = "task-status-impact";
    reason.setAttribute("aria-describedby", impact.id);
    form.append(impact);
  }
  form.append(element("p", "task-status-prompt", reasonLabel), reason, actions);
  form.addEventListener("keydown", (event) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    if (!cancel.disabled) { form.remove(); restoreFocus(); }
  });
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const text = reason.value.trim();
    if (!text || submit.disabled) return;
    submit.disabled = true;
    reason.readOnly = true;
    cancel.disabled = true;
    reason.focus({ preventScroll: true });
    if (await saveStatus(set, text)) form.remove();
    else reason.readOnly = cancel.disabled = submit.disabled = false;
  });
  return form;
}

function renderWorkerAttentionStrip(host, task, onTerminal) {
  const entries = (task.needsYou || []).filter((item) => item?.reason && item.reason !== "ask");
  if (!entries.length) return;
  const labels = [...new Set(entries.map((item) => (
    item.reason === "blocked" ? "Blocked terminal — needs input" : `${needsYouLabel(item.reason)}${item.state ? ` (${item.state})` : ""}`
  )))];
  const strip = element("div", "needs-strip");
  const text = element("span", "needs-strip-text", labels.join(" · "));
  text.title = entries.map((item) => [needsYouLabel(item.reason), item.worker, item.state].filter(Boolean).join(" · ")).join(" | ");
  const info = element("div", "needs-strip-info");
  info.append(icon("alert", 15), text);
  strip.append(info);
  const blocked = entries.find((entry) => entry.reason === "blocked" && entry.worker);
  if (blocked) strip.append(button("Open terminal", "secondary", () => onTerminal(blocked.worker, blocked.worker)));
  host.append(strip);
}

function taskMenu(task, mutate, onDelete, onError, onCopyCli) {
  const menu = element("details", "menu");
  const summary = element("summary", "icon-button");
  summary.setAttribute("aria-label", "Task menu");
  summary.title = "Task menu";
  summary.append(icon("more", 16));
  const panel = element("div", "menu-panel");
  const close = () => { menu.open = false; };
  const item = (label, action, cls = "menu-item") => { const node = button(label, cls, action); panel.append(node); return node; };
  item("Copy CLI link", () => {
    close();
    Promise.resolve(onCopyCli ? onCopyCli(task) : copyText(task.joinRecipe)).catch(onError);
  });
  item("Edit title & criteria", () => {
    close();
    if (editOpen.has(task.id)) editOpen.delete(task.id);
    else editOpen.add(task.id);
    const hero = menu.closest(".peek-panel")?.querySelector(".peek-hero");
    const existing = hero?.querySelector(".task-edit-form");
    if (existing) existing.remove(); else hero?.append(editForm(task, mutate));
  });
  item("Delete Task", async () => {
    close();
    if (!window.confirm(`Delete Task #${task.number} “${task.title}”?`)) return;
    try { await transport.taskDelete({ task: task.id, confirm: true }); await onDelete?.(task.id); } catch (error) { onError?.(error); }
  }, "menu-item danger");
  menu.append(summary, panel);
  return menu;
}

function editForm(task, mutate) {
  const form = element("form", "worker-form task-edit-form");
  const title = field("input", "title", "Task title", task.title);
  title.required = true;
  const description = field("textarea", "description", "Completion criteria", task.description || "");
  const save = element("button", "primary", "Save");
  const actions = element("div", "inline-form");
  actions.append(save, button("Cancel", "secondary", () => { editOpen.delete(task.id); form.remove(); }));
  form.append(title, description, actions);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    save.disabled = true;
    if (await mutate(() => transport.taskUpdate({ task: task.id, title: title.value.trim(), description: description.value }))) {
      editOpen.delete(task.id); form.remove();
    }
    save.disabled = false;
  });
  queueMicrotask(() => title.focus());
  return form;
}
