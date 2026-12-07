// Pure Project Task Board: single-row title + Task actions and hairline grouped Tasks.
import { renderProjectWakes } from "./project-wakes.js";
import { transport } from "./transport.js";
import { element, formatDuration, formatRelativeTime, icon, needsYouLabel, taskStatusLabels } from "./ui.js";

const groupShown = new Map();
const groupCollapsed = new Set();
const groupOpen = new Set();
const btn = (text, cls, action) => { const b = element("button", cls, text); b.type = "button"; if (action) b.addEventListener("click", action); return b; };
const needs = (task) => (task.needsYou || []).map((x) => (typeof x === "string" ? x : x.reason)).filter(Boolean);
const status = (task) => task.status || task.progress || "todo";

export function renderProjectWorkspace(project, options) {
  const { bots = [], tasks = project?.tasks || [], activeTaskId = null, onTask, onCreateTask, onRefresh, onDelete, onError } = options;
  const host = element("div", "f6-canvas project-workspace");
  if (!project?.id) return host;

  const head = element("header", "f6-head");
  head.setAttribute("data-tauri-drag-region", "deep");
  const titleWrap = element("div", "f6-head-left");
  titleWrap.append(headingNode(project, onRefresh, onError));
  const actions = element("div", "head-actions");
  actions.append(btn("+ New task", "secondary", () => onCreateTask?.(project.id)), projectMenu(project, onDelete, onError));
  head.append(titleWrap, actions);
  host.append(head);
  host.append(board(project, tasks, bots, activeTaskId, onTask, onCreateTask));
  const wakes = renderProjectWakes(project, { onRefresh, onError });
  if (wakes) host.append(wakes);
  return host;
}

function headingNode(project, onRefresh, onError) {
  const heading = element("h1", "room-title editable-title", project.title);
  heading.tabIndex = 0;
  heading.title = "Click to rename Project";
  const edit = () => {
    const input = Object.assign(document.createElement("input"), { className: "title-edit-input", value: project.title });
    let done = false;
    const cancel = () => { done = true; input.replaceWith(heading); };
    const save = async () => {
      if (done) return;
      done = true;
      const next = input.value.trim();
      try {
        if (next && next !== project.title) await transport.projectUpdate({ project: project.id, title: next });
        input.replaceWith(heading);
        await onRefresh?.();
      } catch (error) { onError?.(error); input.replaceWith(heading); }
    };
    input.addEventListener("keydown", (e) => { if (e.key === "Enter") save(); if (e.key === "Escape") { e.stopPropagation(); cancel(); } });
    input.addEventListener("blur", save);
    heading.replaceWith(input); input.focus(); input.select();
  };
  heading.addEventListener("click", edit);
  heading.addEventListener("keydown", (e) => { if (e.key === "Enter") edit(); });
  return heading;
}

function projectMenu(project, onDelete, onError) {
  const menu = element("details", "menu");
  const summary = Object.assign(element("summary", "icon-button"), { title: "Project menu" });
  summary.setAttribute("aria-label", "Project menu");
  summary.append(icon("more", 16));
  const panel = element("div", "menu-panel");
  const close = () => { menu.open = false; };
  const item = (label, action, cls = "menu-item") => { const node = btn(label, cls, action); panel.append(node); return node; };
  item("Delete Project", async () => {
    close();
    if (!window.confirm(`Delete Project “${project.title}” and its Tasks?`)) return;
    try { await transport.projectDelete({ project: project.id, confirm: true }); await onDelete?.(project.id); } catch (error) { onError?.(error); }
  }, "menu-item danger");
  menu.append(summary, panel);
  return menu;
}

function board(project, tasks, bots, activeTaskId, onTask, onCreateTask) {
  const host = element("section", "task-board");
  const open = (name) => tasks.filter((task) => !needs(task).length && status(task) === name);
  const needsRows = tasks.filter((t) => needs(t).length);
  const inProgressRows = open("in_progress");
  const waitingRows = open("waiting");
  const todoRows = open("todo");
  const doneRows = open("delivered");
  const canceledRows = open("canceled");
  const hasOpenTasks = Boolean(needsRows.length || inProgressRows.length || waitingRows.length || todoRows.length);

  const groups = [
    ["needs", "Needs you", needsRows, true],
    ["in_progress", taskStatusLabels.in_progress, inProgressRows, true],
    ["waiting", taskStatusLabels.waiting, waitingRows, true],
    ["todo", taskStatusLabels.todo, todoRows, true],
    ["delivered", "Done", doneRows, !hasOpenTasks],
    ["canceled", taskStatusLabels.canceled, canceledRows, false],
  ];
  for (const [key, label, rows, defaultOpen] of groups) {
    if (rows.length) host.append(taskGroup(`${project.id}:${key}`, label, rows, bots, activeTaskId, onTask, defaultOpen));
  }
  if (!tasks.length) {
    const empty = element("div", "empty-panel");
    empty.append(element("p", "muted", "No tasks yet. Create a task or instruct a Bot from the left rail."));
    empty.append(btn("+ New task", "primary", () => onCreateTask?.(project.id)));
    host.append(empty);
  }
  return host;
}

function taskGroup(key, label, rows, bots, activeTaskId, onTask, defaultOpen) {
  const shown = Math.min(groupShown.get(key) || 8, rows.length);
  const details = element("details", "task-group");
  details.open = defaultOpen ? !groupCollapsed.has(key) : groupOpen.has(key);
  details.addEventListener("toggle", () => {
    if (defaultOpen) { if (details.open) groupCollapsed.delete(key); else groupCollapsed.add(key); }
    else { if (details.open) groupOpen.add(key); else groupOpen.delete(key); }
  });
  details.append(element("summary", "group-title", `${label} ${rows.length}`));
  const body = element("div", "task-group-body");
  for (const task of rows.slice(0, shown)) body.append(taskRow(task, bots, activeTaskId, onTask));
  if (rows.length > shown) {
    body.append(btn(`Show ${rows.length - shown} more`, "group-more", () => {
      groupShown.set(key, rows.length);
      details.replaceWith(taskGroup(key, label, rows, bots, activeTaskId, onTask, defaultOpen));
    }));
  }
  details.append(body);
  return details;
}

function taskGlyph(task, reasons) {
  if (reasons.length) return element("span", "status-dot needs-you");
  const s = status(task);
  const map = { in_progress: "progress", waiting: "waiting", delivered: "done" };
  if (map[s]) {
    const wrap = element("span", `task-row-glyph ${s.replace("_", "-")}`);
    wrap.append(icon(map[s], 14));
    return wrap;
  }
  return element("span", `status-dot ${s.replace("_", "-")}`);
}

function botName(bots, id) {
  return bots.find((b) => b.id === id)?.name || id;
}

function rowSignal(task, bots, reasons) {
  const asks = task.openAsks || [];
  if (asks.length) {
    const author = asks[0].author && asks[0].author !== "owner" ? ` · @${botName(bots, asks[0].author)}` : "";
    return element("span", "needs-you-badge", `Decision${author}`);
  }
  if (reasons.length) {
    return element("span", "needs-you-badge", reasons.map(needsYouLabel).join(" · "));
  }
  if (task.workers?.active > 0) {
    const act = task.latestActivity?.kind === "worker_active" ? task.latestActivity : null;
    const dur = act?.startedMs ? formatDuration(act.startedMs) : "";
    const label = act?.agent
      ? [act.agent, task.workers.active > 1 ? `+${task.workers.active - 1}` : "", dur].filter(Boolean).join(" · ")
      : `${task.workers.active} running`;
    return element("span", "task-row-signal", label);
  }
  const names = (task.assignees || []).slice(0, 2).map((id) => `@${botName(bots, id)}`).join(" ");
  const time = formatRelativeTime(task.updated || task.created);
  return element("span", "task-row-time", [names, time].filter(Boolean).join(" · "));
}

function taskRow(task, bots, activeTaskId, onTask) {
  const row = btn("", "task-row", () => onTask?.(task.id));
  row.dataset.taskId = task.id;
  if (task.id === activeTaskId) row.setAttribute("aria-current", "true");
  const reasons = needs(task);
  const main = element("span", "task-row-main");
  const titleLine = element("span", "task-row-line");
  titleLine.append(element("span", "task-row-num", `#${task.number || ""}`), element("span", "task-row-title", task.title));
  main.append(titleLine);
  const act = task.latestActivity;
  const summary = (act?.kind === "worker_active" && act.text)
    || (act?.kind !== "worker_active" && act?.kind !== "task_created" && act?.text)
    || task.statusNote
    || task.status_note
    || String(task.description || "").split("\n")[0];
  if (summary) main.append(element("span", "task-row-note", summary));
  row.append(taskGlyph(task, reasons), main);
  const signal = rowSignal(task, bots, reasons);
  if (signal.textContent) row.append(signal);
  return row;
}
