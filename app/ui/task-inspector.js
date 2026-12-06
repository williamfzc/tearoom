// Focused Task Side Peek: Status + Source chat link, conditional Outcome, and Workers list.
import { renderPreviewTrigger } from "./media-preview.js";
import { idempotency, transport } from "./transport.js";
import { agentDisplayName, element, icon, needsYouLabel, renderRichText, taskStatusLabels } from "./ui.js";
import { renderWorkersPanel } from "./task-workers.js";

const editOpen = new Set();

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

function findSourceRecord(taskNumber, projectRecords = []) {
  const re = new RegExp(`(?:^|[\\s([{"'，。；：、])#${taskNumber}\\b`);
  return projectRecords.find((rec) => {
    const text = typeof rec.content === "string" ? rec.content : rec.content?.text;
    return text && re.test(text);
  }) || null;
}

export function renderTaskInspector(task, options) {
  const { records = [], workers = [], project = null, projectRecords = [], onClose, onJumpToChat, onTerminal, onDelete, onRefresh, onError } = options;
  const host = element("div", "peek-panel");
  if (!task?.id) return host;
  const mutate = async (operation) => {
    onError?.(null);
    try { await operation(); await onRefresh(); return true; }
    catch (error) { onError?.(error); return false; }
  };

  const scroll = element("div", "peek-scroll");
  const bar = element("header", "peek-bar");
  const left = element("div", "peek-bar-left");
  left.append(element("span", "f6-number", `#${task.number || ""}`));

  const right = element("div", "head-actions");
  right.append(taskMenu(task, mutate, onDelete, onError));
  const close = button("×", "icon-button", onClose);
  close.setAttribute("aria-label", "Close Task");
  right.append(close);
  bar.append(left, right);
  scroll.append(bar);

  const hero = element("div", "peek-hero");
  hero.append(element("h1", "peek-title", task.title));
  if (task.description) {
    const desc = element("div", "task-description");
    renderRichText(desc, task.description);
    hero.append(desc);
  }
  if (editOpen.has(task.id)) hero.append(editForm(task, mutate));
  scroll.append(hero);

  renderNeedsStrip(scroll, task, onTerminal);
  scroll.append(metadataRows(task, project, projectRecords, mutate, onJumpToChat));
  const outcome = renderOutcome(task, workers, records);
  if (outcome) scroll.append(outcome);
  scroll.append(renderWorkersPanel(task, workers, onTerminal, mutate));

  host.append(scroll);
  return host;
}

function metadataRows(task, project, projectRecords, mutate, onJumpToChat) {
  const list = element("div", "prop-list");
  const statusRow = element("div", "prop-row");
  statusRow.append(element("span", "prop-label", "Status"), statusControl(task, mutate));
  list.append(statusRow);

  if (project) {
    const source = findSourceRecord(task.number, projectRecords);
    const chatBtn = button("", "prop-row prop-link", () => onJumpToChat?.(project.id, source?.seq));
    chatBtn.dataset.jumpChat = project.id;
    const val = element("span", "prop-value");
    val.append(element("span", "", "Main chat"), icon("chevron", 13));
    chatBtn.append(element("span", "prop-label", "Source"), val);
    list.append(chatBtn);
  }
  return list;
}

function statusControl(task, mutate) {
  const status = field("select", "status", "Status");
  status.className = "status-select";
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
  return status;
}

function renderNeedsStrip(host, task, onTerminal) {
  const seen = new Set();
  const entries = [];
  for (const item of task.needsYou || []) {
    const reason = typeof item === "string" ? item : item?.reason;
    const worker = typeof item === "object" ? item?.worker : null;
    const state = typeof item === "object" ? item?.state : null;
    if (!reason) continue;
    const label = reason === "attention" && worker
      ? `${needsYouLabel("attention")} · ${worker}${state ? ` (${state})` : ""}`
      : reason === "blocked" && worker ? `${needsYouLabel("blocked")} · ${worker}` : needsYouLabel(reason);
    if (seen.has(label)) continue;
    seen.add(label);
    entries.push({ label, reason, worker });
  }
  if (!entries.length) return;
  const strip = element("div", "needs-strip");
  const info = element("div", "needs-strip-info");
  info.append(icon("alert", 15), element("span", "needs-strip-text", entries.map((e) => e.label).join(" · ")));
  strip.append(info);
  const blocked = entries.find((entry) => entry.reason === "blocked" && entry.worker);
  if (blocked) strip.append(button("Open terminal", "secondary", () => onTerminal(blocked.worker, blocked.worker)));
  host.append(strip);
}

function renderOutcome(task, workers, records) {
  const statusNote = task.statusNote || task.status_note;
  const recordsBySeq = new Map((records || []).map((rec) => [rec.seq, rec]));
  const latestWithReport = [...(workers || [])].reverse().find((w) => {
    const seq = w.result_seq ?? w.resultSeq;
    return seq != null && recordsBySeq.has(seq);
  });
  let reportText = "";
  if (latestWithReport) {
    const rec = recordsBySeq.get(latestWithReport.result_seq ?? latestWithReport.resultSeq);
    reportText = typeof rec.content === "string" ? rec.content : (rec.content?.text || rec.content?.note || "");
  }
  const files = task.files || [];
  if (!statusNote && !reportText && !files.length) return null;

  const box = element("section", "outcome-section");
  box.append(element("h2", "section-title", "Outcome"));
  if (statusNote) box.append(element("p", "task-status-note", statusNote));
  if (reportText) {
    const report = element("div", "outcome-report");
    const agent = agentDisplayName(latestWithReport.command);
    if (agent) report.append(element("div", "outcome-meta", `${agent} · ${latestWithReport.state}`));
    const body = element("div", "outcome-body");
    renderRichText(body, reportText);
    report.append(body);
    box.append(report);
  }
  for (const file of files) box.append(renderPreviewTrigger(task.id, file));
  return box;
}

function taskMenu(task, mutate, onDelete, onError) {
  const menu = element("details", "menu");
  const summary = element("summary", "icon-button");
  summary.setAttribute("aria-label", "Task menu");
  summary.title = "Task menu";
  summary.append(icon("more", 16));
  const panel = element("div", "menu-panel");
  const close = () => { menu.open = false; };
  const item = (label, action, cls = "menu-item") => { const node = button(label, cls, action); panel.append(node); return node; };
  item("Edit", () => {
    close();
    if (editOpen.has(task.id)) editOpen.delete(task.id);
    else editOpen.add(task.id);
    const hero = menu.closest(".peek-panel")?.querySelector(".peek-hero");
    const existing = hero?.querySelector(".task-edit-form");
    if (existing) existing.remove();
    else hero?.append(editForm(task, mutate));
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
  const description = field("textarea", "description", "Task description", task.description || "");
  const actions = element("div", "inline-form");
  const save = element("button", "primary", "Save");
  const cancel = button("Cancel", "secondary", () => { editOpen.delete(task.id); form.remove(); });
  actions.append(save, cancel);
  form.append(title, description, actions);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    save.disabled = true;
    if (await mutate(() => transport.taskUpdate({
      task: task.id, title: title.value.trim(), description: description.value,
    }))) { editOpen.delete(task.id); form.remove(); }
    save.disabled = false;
  });
  queueMicrotask(() => title.focus());
  return form;
}
