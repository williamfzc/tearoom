// Task Side Peek and full-screen canvas: prev/next stepping, Status + Chat back-link card,
// Outcome hero, Workers | Activity tabs, and docked bottom note composer.
import { renderPreviewTrigger } from "./media-preview.js";
import { idempotency, transport } from "./transport.js";
import { agentDisplayName, copyText, element, icon, needsYouLabel, renderRichText, taskStatusLabels } from "./ui.js";
import { renderWorkersPanel } from "./task-workers.js";
import { renderActivityPanel, renderNoteComposer } from "./task-activity.js";

const editOpen = new Set();
const activeTab = new Map();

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
  const { peek, records = [], workers = [], project = null, projectRecords = [], siblingTasks = [], onExpand, onClose, onNavigateTask, onJumpToChat, onProject, onTerminal, onDelete, onRefresh, onError } = options;
  const host = element("div", peek ? "peek-panel" : "f6-canvas task-full");
  if (!task?.id) return host;
  const projectId = task.project_id || task.projectId;
  const mutate = async (operation) => {
    onError?.(null);
    try { await operation(); await onRefresh(); return true; }
    catch (error) { onError?.(error); return false; }
  };

  const scroll = element("div", "peek-scroll");
  const bar = element("header", "peek-bar");
  const left = element("div", "peek-bar-left");
  if (!peek && projectId) left.append(button("← Tasks", "crumb", () => onProject(projectId)));
  left.append(element("span", "f6-number", `#${task.number || ""}`));

  const idx = siblingTasks.findIndex((t) => t.id === task.id);
  if (idx >= 0 && siblingTasks.length > 1 && onNavigateTask) {
    const nav = element("div", "peek-nav");
    const prev = button("‹", "icon-button", () => onNavigateTask(siblingTasks[idx - 1].id));
    prev.disabled = idx === 0;
    prev.setAttribute("aria-label", "Previous task");
    const next = button("›", "icon-button", () => onNavigateTask(siblingTasks[idx + 1].id));
    next.disabled = idx === siblingTasks.length - 1;
    next.setAttribute("aria-label", "Next task");
    nav.append(prev, element("span", "peek-pos", `${idx + 1} of ${siblingTasks.length}`), next);
    left.append(nav);
  }

  const right = element("div", "head-actions");
  if (peek) {
    const expand = button("⤢", "icon-button", () => onExpand(task.id));
    expand.setAttribute("aria-label", "Expand Task");
    right.append(expand);
  }
  right.append(taskMenu(task, mutate, onDelete, onError));
  if (peek) {
    const close = button("×", "icon-button", onClose);
    close.setAttribute("aria-label", "Close Task");
    right.append(close);
  }
  bar.append(left, right);
  scroll.append(bar);

  // Hero: Title & Description (+ on-demand Edit form)
  const hero = element("div", "peek-hero");
  hero.append(element("h1", "peek-title", task.title));
  if (task.description) {
    const desc = element("div", "task-description");
    renderRichText(desc, task.description);
    hero.append(desc);
  }
  if (task.tags?.length) hero.append(element("div", "tag-line", task.tags.map((tag) => `#${tag}`).join(" ")));
  if (editOpen.has(task.id)) hero.append(editForm(task, mutate));
  scroll.append(hero);

  // Live Needs-you action strip (only when blocked/attention/ask)
  renderNeedsStrip(scroll, task, onTerminal);

  // 2-Row Property Card: Status + Chat source back-link
  scroll.append(propertyCard(task, project, projectRecords, mutate, onJumpToChat));

  // Focal Outcome Card: status_note + latest Worker report + Deliverables
  scroll.append(renderOutcome(task, workers, records));

  // Bottom 2-tab switch: Workers | Activity
  const currentTab = activeTab.get(task.id) || "workers";
  const tabs = element("div", "peek-tabs");
  tabs.setAttribute("role", "tablist");
  tabs.setAttribute("aria-label", "Task detail sections");
  const tabBody = element("div", "peek-tab-body");
  const drawTab = (name) => {
    activeTab.set(task.id, name);
    for (const btn of tabs.children) btn.setAttribute("aria-selected", String(btn.dataset.tab === name));
    tabBody.replaceChildren(name === "activity"
      ? renderActivityPanel(task, records)
      : renderWorkersPanel(task, workers, onTerminal, mutate, onError));
  };
  for (const [name, label, count] of [["workers", "Workers", workers.length], ["activity", "Activity", records.length]]) {
    const tab = button("", "peek-tab", () => drawTab(name));
    tab.dataset.tab = name;
    tab.setAttribute("role", "tab");
    tab.setAttribute("aria-selected", String(currentTab === name));
    tab.append(document.createTextNode(label));
    if (count > 0) tab.append(element("span", "view-tab-count", String(count)));
    tabs.append(tab);
  }
  scroll.append(tabs, tabBody);
  drawTab(currentTab);

  const dock = element("div", "peek-dock");
  dock.append(renderNoteComposer(task, mutate));
  host.append(scroll, dock);
  return host;
}

function propertyCard(task, project, projectRecords, mutate, onJumpToChat) {
  const card = element("div", "prop-card");
  const statusRow = element("div", "prop-row");
  statusRow.append(element("span", "prop-label", "Status"), statusControl(task, mutate));
  card.append(statusRow);

  if (project) {
    const source = findSourceRecord(task.number, projectRecords);
    const chatBtn = button("", "prop-row prop-link", () => onJumpToChat?.(project.id, source?.seq));
    chatBtn.dataset.jumpChat = project.id;
    const val = element("span", "prop-value");
    val.append(element("span", "", source ? `Main chat · e${source.seq}` : `Main chat`), icon("chevron", 13));
    chatBtn.append(element("span", "prop-label", "Chat"), val);
    card.append(chatBtn);
  }
  return card;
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
  const box = element("section", "outcome-section");
  box.append(element("h2", "section-title", "Outcome"));
  const statusNote = task.statusNote || task.status_note;
  if (statusNote) box.append(element("p", "task-status-note", statusNote));
  const recordsBySeq = new Map((records || []).map((rec) => [rec.seq, rec]));
  const latestWithReport = [...(workers || [])].reverse().find((w) => {
    const seq = w.result_seq ?? w.resultSeq;
    return seq != null && recordsBySeq.has(seq);
  });
  if (latestWithReport) {
    const rec = recordsBySeq.get(latestWithReport.result_seq ?? latestWithReport.resultSeq);
    const text = typeof rec.content === "string" ? rec.content : (rec.content?.text || rec.content?.note || "");
    if (text) {
      const card = element("div", "outcome-report");
      const agent = agentDisplayName(latestWithReport.command);
      const meta = element("div", "outcome-meta");
      meta.append(element("span", "worker-agent", agent || latestWithReport.id), element("span", "muted", `${latestWithReport.id} · ${latestWithReport.state}`));
      const body = element("div", "outcome-body");
      renderRichText(body, text);
      card.append(meta, body);
      box.append(card);
    }
  }
  const files = task.files || [];
  for (const file of files) box.append(renderPreviewTrigger(task.id, file));
  if (!statusNote && !latestWithReport && !files.length) box.append(element("p", "muted outcome-empty", "No outcome yet."));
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
  item("Edit details", () => {
    close();
    if (editOpen.has(task.id)) editOpen.delete(task.id);
    else editOpen.add(task.id);
    const hero = menu.closest(".peek-panel, .task-full")?.querySelector(".peek-hero");
    const existing = hero?.querySelector(".task-edit-form");
    if (existing) existing.remove();
    else hero?.append(editForm(task, mutate));
  });
  item("Open Task files", () => { close(); transport.taskFilesOpen({ task: task.id }).catch(onError); });
  if (task.joinRecipe) item("Copy CLI link", () => { close(); copyText(task.joinRecipe).catch(onError); });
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
  const tags = field("input", "tags", "Tags, separated by commas", (task.tags || []).join(", "));
  const actions = element("div", "inline-form");
  const save = element("button", "primary", "Save");
  const cancel = button("Cancel", "secondary", () => { editOpen.delete(task.id); form.remove(); });
  actions.append(save, cancel);
  form.append(title, description, tags, actions);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const existing = task.tags || [];
    const current = [...new Set(tags.value.split(",").map((tag) => tag.trim().replace(/^#/, "")).filter(Boolean))];
    save.disabled = true;
    if (await mutate(() => transport.taskUpdate({
      task: task.id, title: title.value.trim(), description: description.value,
      addTags: current.filter((tag) => !existing.includes(tag)),
      removeTags: existing.filter((tag) => !current.includes(tag)),
    }))) { editOpen.delete(task.id); form.remove(); }
    save.disabled = false;
  });
  queueMicrotask(() => title.focus());
  return form;
}
