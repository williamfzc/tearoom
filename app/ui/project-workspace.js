// Project canvas: single-row header with Tasks | Chat switcher, hairline Task groups, and Thread delegation.
import { renderProjectThread } from "./project-thread.js";
import { element, formatRelativeTime, icon, needsYouLabel, taskStatusLabels } from "./ui.js";
import { transport } from "./transport.js";

const groupShown = new Map();
const groupCollapsed = new Set();
const groupOpen = new Set();
const btn = (text, cls, action) => { const b = element("button", cls, text); b.type = "button"; if (action) b.addEventListener("click", action); return b; };
const needs = (task) => (task.needsYou || []).map((x) => (typeof x === "string" ? x : x.reason)).filter(Boolean);
const status = (task) => task.status || task.progress || "todo";
const sessionNames = { working: "Working", idle: "Ready", done: "Ready", blocked: "Needs you", error: "Needs you" };

function sessionState(session) {
  if (!session?.live) return "off";
  const observed = session.status?.state || session.status;
  if (observed === "working") return "working";
  if (["blocked", "error"].includes(observed)) return "needs";
  return !observed || observed === "unknown" ? "unknown" : "ready";
}

function sessionLabel(session) {
  if (!session?.live) return "Not running";
  const observed = session.status?.state || session.status;
  return !observed || observed === "unknown" ? "Unknown" : (sessionNames[observed] || observed);
}

export function renderProjectWorkspace(project, options) {
  const { bots = [], view = "thread", tasks = project?.tasks || [], records = [], activeTaskId = null, onTask, onThread, onOpenBoard, onCreateTask, onRefresh, onTerminal, onWakeTerminal, onDelete, onError } = options;
  const host = element("div", `f6-canvas project-workspace${view === "thread" ? " is-thread" : ""}`);
  if (!project?.id) return host;
  const memberIds = project.bots || [];

  const head = element("header", "f6-head");
  const titleWrap = element("div", "f6-head-left");
  titleWrap.append(headingNode(project, onRefresh, onError));

  const switchBar = viewSwitch(project.id, view, tasks, onThread, onOpenBoard);
  const actions = element("div", "head-actions");
  actions.append(botTriggers(project, memberIds, bots, onTerminal), projectMenu(project, memberIds, bots, onCreateTask, onTerminal, onDelete, onError));
  head.append(titleWrap, switchBar, actions);
  host.append(head);

  if (bots.length > 1) host.append(rosterEditor(project, memberIds, bots, onRefresh, onError));
  host.append(view === "board"
    ? board(project, tasks, activeTaskId, onTask, onThread)
    : renderProjectThread(project, records, { bots, tasks, onTask, onTerminal, onWakeTerminal, onRefresh, onError }));
  return host;
}

function viewSwitch(projectId, view, tasks, onThread, onOpenBoard) {
  const bar = element("div", "view-switch");
  bar.setAttribute("role", "tablist");
  bar.setAttribute("aria-label", "Project view");

  const taskTab = btn("", "view-tab", () => onOpenBoard?.(projectId));
  taskTab.dataset.view = "board";
  taskTab.setAttribute("role", "tab");
  taskTab.setAttribute("aria-selected", String(view === "board"));
  const activeCount = tasks.filter((t) => !["delivered", "canceled"].includes(status(t))).length;
  const hasNeeds = tasks.some((t) => needs(t).length > 0);
  if (hasNeeds) taskTab.append(element("span", "status-dot needs-you"));
  taskTab.append(document.createTextNode("Tasks"));
  const count = activeCount || tasks.length;
  if (count > 0) taskTab.append(element("span", "view-tab-count", String(count)));

  const chatTab = btn("Chat", "view-tab", () => onThread?.());
  chatTab.dataset.view = "thread";
  chatTab.setAttribute("role", "tab");
  chatTab.setAttribute("aria-selected", String(view === "thread"));

  bar.append(taskTab, chatTab);
  return bar;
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

function botTriggers(project, ids, bots, onTerminal) {
  const sessions = new Map((project.botSessions || []).map((row) => [row.bot, row]));
  const wrap = element("div", "bot-stack");
  for (const id of ids) {
    const member = bots.find((row) => row.id === id) || { id, name: id };
    const session = sessions.get(id) || {};
    const label = sessionLabel(session);
    const trigger = btn("", "bot-trigger", () => onTerminal?.(project.id, id, member.name));
    trigger.dataset.botId = id;
    trigger.setAttribute("aria-label", `Open @${member.name} terminal — ${label}`);
    trigger.title = `${member.name} · ${label}`;
    trigger.append(element("span", `bot-dot ${sessionState(session)}`), element("span", "bot-trigger-name", member.name));
    wrap.append(trigger);
  }
  return wrap;
}

function projectMenu(project, ids, bots, onCreateTask, onTerminal, onDelete, onError) {
  const menu = element("details", "menu");
  const summary = Object.assign(element("summary", "icon-button"), { title: "Project menu" });
  summary.setAttribute("aria-label", "Project menu");
  summary.append(icon("more", 16));
  const panel = element("div", "menu-panel");
  const close = () => { menu.open = false; };
  const item = (label, action, cls = "menu-item") => { const node = btn(label, cls, action); panel.append(node); return node; };
  item("New task", () => { close(); onCreateTask?.(project.id); });
  if (ids.length <= 1) {
    const only = bots.find((row) => row.id === ids[0]);
    item("Open Bot terminal", () => { close(); onTerminal?.(project.id, ids[0], only?.name || "Bot"); });
  } else {
    for (const id of ids) {
      const member = bots.find((row) => row.id === id) || { id, name: id };
      item(`Open @${member.name} terminal`, () => { close(); onTerminal?.(project.id, id, member.name); });
    }
  }
  if (bots.length > 1) {
    item("Manage Bots", () => { close(); const editor = document.getElementById("roster-editor"); if (editor) editor.hidden = false; });
  }
  item("Delete Project", async () => {
    close();
    if (!window.confirm(`Delete Project “${project.title}” and its Tasks?`)) return;
    try { await transport.projectDelete({ project: project.id, confirm: true }); await onDelete?.(project.id); } catch (error) { onError?.(error); }
  }, "menu-item danger");
  menu.append(summary, panel);
  return menu;
}

function rosterEditor(project, ids, bots, onRefresh, onError) {
  const box = Object.assign(element("div", "roster-editor"), { id: "roster-editor", hidden: true });
  const form = element("form", "worker-form");
  const choices = element("div", "choice-row");
  for (const member of bots) {
    const label = element("label", "choice");
    label.append(Object.assign(document.createElement("input"), { type: "checkbox", value: member.id, checked: ids.includes(member.id) }), document.createTextNode(` @${member.name}`));
    choices.append(label);
  }
  const save = Object.assign(btn("Save membership", "secondary"), { type: "submit" });
  form.append(choices, save, btn("Cancel", "secondary", () => { box.hidden = true; }));
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const chosen = [...choices.querySelectorAll("input:checked")].map((input) => input.value);
    if (!chosen.length) return;
    try {
      await transport.projectUpdate({ project: project.id, addBots: chosen.filter((id) => !ids.includes(id)), removeBots: ids.filter((id) => !chosen.includes(id)) });
      box.hidden = true;
      await onRefresh?.();
    } catch (error) { onError?.(error); }
  });
  box.append(form);
  return box;
}

function board(project, tasks, activeTaskId, onTask, onThread) {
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
    if (rows.length) host.append(taskGroup(`${project.id}:${key}`, label, rows, activeTaskId, onTask, defaultOpen));
  }
  if (!tasks.length) {
    const empty = element("div", "empty-panel");
    empty.append(element("p", "muted", "No tasks yet. Tell your Bot what to do in Chat."));
    empty.append(btn("Open Chat", "secondary", () => onThread?.()));
    host.append(empty);
  }
  return host;
}

function taskGroup(key, label, rows, activeTaskId, onTask, defaultOpen) {
  const shown = Math.min(groupShown.get(key) || 5, rows.length);
  const details = element("details", "task-group");
  details.open = defaultOpen ? !groupCollapsed.has(key) : groupOpen.has(key);
  details.addEventListener("toggle", () => {
    if (defaultOpen) { if (details.open) groupCollapsed.delete(key); else groupCollapsed.add(key); }
    else { if (details.open) groupOpen.add(key); else groupOpen.delete(key); }
  });
  details.append(element("summary", "group-title", `${label} ${rows.length}`));
  const body = element("div", "task-group-body");
  for (const task of rows.slice(0, shown)) body.append(taskRow(task, activeTaskId, onTask));
  if (rows.length > shown) {
    body.append(btn(`Show ${rows.length - shown} more`, "group-more", () => {
      groupShown.set(key, rows.length);
      details.replaceWith(taskGroup(key, label, rows, activeTaskId, onTask, defaultOpen));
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

function taskRow(task, activeTaskId, onTask) {
  const row = btn("", "task-row", () => onTask?.(task.id));
  row.dataset.taskId = task.id;
  if (task.id === activeTaskId) row.setAttribute("aria-current", "true");
  const reasons = needs(task);
  const main = element("span", "task-row-main");
  const titleLine = element("span", "task-row-line");
  titleLine.append(element("span", "task-row-num", `#${task.number || ""}`), element("span", "task-row-title", task.title));
  main.append(titleLine);
  const note = task.statusNote || task.status_note;
  if (note) main.append(element("span", "task-row-note", note));
  row.append(taskGlyph(task, reasons), main);

  const signal = reasons.length
    ? element("span", "needs-you-badge", reasons.map(needsYouLabel).join(" · "))
    : task.workers?.active > 0
      ? element("span", "task-row-signal", `${task.workers.active} running`)
      : element("span", "task-row-time", formatRelativeTime(task.updated || task.created));
  if (signal.textContent) row.append(signal);
  return row;
}
