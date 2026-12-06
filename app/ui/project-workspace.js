// Project Layer-0 canvas: Tasks | Chat switcher, Project header, and card-grouped Task overview.
import { renderProjectThread } from "./project-thread.js";
import { copyText, element, formatRelativeTime, icon, initials, needsYouLabel, taskStatusLabels } from "./ui.js";
import { transport } from "./transport.js";

const filters = new Map();
const groupShown = new Map();
const groupCollapsed = new Set();
const groupOpen = new Set();
const btn = (text, cls, action) => { const b = element("button", cls, text); b.type = "button"; if (action) b.addEventListener("click", action); return b; };
const needs = (task) => (task.needsYou || []).map((x) => (typeof x === "string" ? x : x.reason)).filter(Boolean);
const status = (task) => task.status || task.progress || "todo";
const sessionNames = { working: "Working", idle: "Ready", done: "Ready", blocked: "Needs you", error: "Needs you" };

export function setBoardFilter(projectId, nextStatus) {
  const prev = filters.get(projectId) || { status: "all", query: "" };
  filters.set(projectId, { ...prev, status: nextStatus });
}

function sessionLabel(session) {
  if (!session?.live) return "Not running";
  const observed = session.status?.state || session.status;
  return !observed || observed === "unknown" ? "Unknown" : (sessionNames[observed] || observed);
}
function sessionState(session) {
  if (!session?.live) return "off";
  const observed = session.status?.state || session.status;
  if (observed === "working") return "working";
  if (["blocked", "error"].includes(observed)) return "needs";
  return !observed || observed === "unknown" ? "unknown" : "ready";
}

export function renderProjectWorkspace(project, options) {
  const { bots = [], view = "thread", tasks = project?.tasks || [], records = [], activeTaskId = null, onTask, onThread, onOpenBoard, onCreateTask, onRefresh, onTerminal, onWakeTerminal, onDelete, onError } = options;
  const host = element("div", `f6-canvas project-workspace${view === "thread" ? " is-thread" : ""}`);
  if (!project?.id) return host;
  const memberIds = project.bots || [];
  const head = element("header", "f6-head");
  const title = element("div", "f6-title");
  const titleRow = element("div", "title-row");
  titleRow.append(element("span", "f6-number", `#${project.number || ""}`), headingNode(project, onRefresh, onError));

  const context = element("div", "project-context");
  context.append(viewSwitch(project.id, view, tasks, onThread, onOpenBoard));
  if (memberIds.length === 1) {
    const member = bots.find((row) => row.id === memberIds[0]) || { name: memberIds[0] };
    context.append(element("span", "muted", `Direct chat with @${member.name}`));
  } else {
    context.append(element("span", "muted", `${memberIds.length} Bots · @-address to wake one`));
  }
  title.append(titleRow, context);

  const actions = element("div", "head-actions");
  actions.append(botStack(project, memberIds, bots, onTerminal), projectMenu(project, memberIds, bots, onCreateTask, onTerminal, onDelete, onError));
  head.append(title, actions);
  host.append(head, rosterEditor(project, memberIds, bots, onRefresh, onError));
  host.append(view === "board"
    ? board(project, tasks, activeTaskId, onTask, onCreateTask)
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
  const hasNeeds = tasks.some((t) => needs(t).some((r) => r !== "ask"));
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

function botStack(project, ids, bots, onTerminal) {
  const sessions = new Map((project.botSessions || []).map((row) => [row.bot, row]));
  const named = ids.map((id) => {
    const member = bots.find((row) => row.id === id) || { id, name: id };
    const session = sessions.get(id) || {};
    const label = sessionLabel(session);
    const avatar = btn("", "bot-avatar", () => onTerminal?.(project.id, id, member.name));
    avatar.dataset.botId = id;
    avatar.setAttribute("aria-label", `Open @${member.name} terminal — ${label}`);
    avatar.title = `@${member.name} · ${label} (open terminal)`;
    avatar.append(element("span", "bot-initials", initials(member.name)), element("span", `bot-dot ${sessionState(session)}`), element("span", "bot-tip", `@${member.name} · ${label}`));
    return { avatar, member, label };
  });
  if (named.length === 1) {
    const pill = element("div", "bot-pill");
    pill.append(named[0].avatar, element("span", "bot-name", named[0].member.name), element("span", "bot-state", named[0].label));
    return pill;
  }
  const group = element("div", "bot-stack");
  for (const row of named) { row.avatar.classList.add("bot-chip"); row.avatar.append(element("span", "bot-chip-name", row.member.name)); group.append(row.avatar); }
  return group;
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
  item("Copy CLI link", () => { close(); copyText(project.joinRecipe || `tearoom project show --project ${project.id}`).catch(onError); });
  item("Open Project files", () => { close(); transport.projectFilesOpen({ project: project.id }); });
  item("Manage Bots", () => { close(); const editor = document.getElementById("roster-editor"); if (editor) editor.hidden = false; });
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

function matchesSearch(task, rawQuery) {
  const q = rawQuery.trim().toLowerCase();
  if (!q) return true;
  const tagNeedle = q.startsWith("#") ? q.slice(1) : q;
  const fields = [task.title, task.description, task.statusNote || task.status_note, `#${task.number}`, String(task.number)];
  return fields.some((v) => String(v || "").toLowerCase().includes(q))
    || (task.tags || []).some((tag) => tag.toLowerCase().includes(tagNeedle));
}

function board(project, tasks, activeTaskId, onTask, onCreateTask) {
  const filter = filters.get(project.id) || { status: "all", query: "" };
  const host = element("section", "task-board");
  const tools = element("div", "board-tools");
  const redraw = (focusSearch) => {
    const replacement = board(project, tasks, activeTaskId, onTask, onCreateTask);
    host.replaceWith(replacement);
    if (!focusSearch) return;
    const next = replacement.querySelector("[name=task_query]");
    if (next) { next.focus(); next.setSelectionRange(filter.query.length, filter.query.length); }
  };
  for (const [key, label] of [["all", "All"], ["active", "Active"], ["needs", "Needs you"], ["delivered", "Delivered"]]) {
    tools.append(btn(label, filter.status === key ? "active" : "secondary", () => { filter.status = key; filters.set(project.id, filter); redraw(false); }));
  }
  const search = Object.assign(document.createElement("input"), { className: "filter-search", value: filter.query, placeholder: "Filter by title, note, or #tag", name: "task_query" });
  search.addEventListener("input", () => { filter.query = search.value; filters.set(project.id, filter); redraw(true); });
  tools.append(search, btn("+ New task", "primary", () => onCreateTask?.(project.id)));
  host.append(tools);
  const visible = tasks.filter((task) => {
    const state = status(task);
    if (!matchesSearch(task, filter.query)) return false;
    if (filter.status === "needs") return needs(task).length > 0;
    if (filter.status === "delivered") return ["delivered", "canceled"].includes(state);
    if (filter.status === "active") return !["delivered", "canceled"].includes(state);
    return true;
  });
  const open = (name) => visible.filter((task) => !needs(task).length && status(task) === name);
  const groups = [
    ["needs", "Needs you", visible.filter((t) => needs(t).length), true],
    ["in_progress", taskStatusLabels.in_progress, open("in_progress"), true],
    ["waiting", taskStatusLabels.waiting, open("waiting"), true],
    ["todo", taskStatusLabels.todo, open("todo"), true],
    ["delivered", taskStatusLabels.delivered, open("delivered"), true],
    ["canceled", taskStatusLabels.canceled, open("canceled"), false],
  ];
  for (const [key, label, rows, defaultOpen] of groups) {
    if (rows.length) host.append(taskGroupCard(`${project.id}:${key}`, label, rows, activeTaskId, onTask, defaultOpen));
  }
  if (!visible.length) host.append(element("div", "empty-panel", tasks.length ? "No Tasks match this view." : "No Tasks yet. Ask a Bot in Chat, or create one here."));
  return host;
}

function taskGroupCard(key, label, rows, activeTaskId, onTask, defaultOpen) {
  const shown = Math.min(groupShown.get(key) || 5, rows.length);
  const details = element("details", "task-group task-group-card");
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
      details.replaceWith(taskGroupCard(key, label, rows, activeTaskId, onTask, defaultOpen));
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
  main.append(element("span", "task-row-title", task.title));
  const note = task.statusNote || task.status_note;
  if (note) main.append(element("span", "task-row-note", note));
  row.append(taskGlyph(task, reasons), element("span", "task-row-num", `#${task.number || ""}`), main);
  const meta = element("span", "task-row-meta");
  if (task.workers?.active > 0) meta.append(element("span", "task-row-workers", `${task.workers.active} running`));
  if (reasons.length) meta.append(element("span", "needs-you-badge", reasons.map(needsYouLabel).join(" · ")));
  if (task.tags?.length) meta.append(element("span", "tag-line", task.tags.map((x) => `#${x}`).join(" ")));
  const rel = formatRelativeTime(task.updated || task.created);
  if (rel) meta.append(element("span", "task-row-time", rel));
  if (meta.childElementCount) row.append(meta);
  return row;
}
