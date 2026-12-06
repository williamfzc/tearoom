// Project Layer-0 canvas: the Bot conversation, its header, and the Task board.
import { renderProjectThread } from "./project-thread.js";
import { copyText, element, initials, needsYouLabel, taskStatusLabels } from "./ui.js";
import { transport } from "./transport.js";

const filters = new Map();
const doneShown = new Map();
const doneOpen = new Set();
const btn = (text, cls, action) => { const b = element("button", cls, text); b.type = "button"; if (action) b.addEventListener("click", action); return b; };
const needs = (task) => (task.needsYou || []).map((x) => (typeof x === "string" ? x : x.reason)).filter(Boolean);
const status = (task) => task.status || task.progress || "todo";
const sessionNames = { working: "Working", idle: "Ready", done: "Ready", blocked: "Needs you", error: "Needs you" };

// Observed session states read as product names; unknown stays "Unknown" and an
// unobserved session is "Not running".
function sessionLabel(session) {
  if (!session?.live) return "Not running";
  const observed = session.status?.state || session.status;
  if (!observed || observed === "unknown") return "Unknown";
  return sessionNames[observed] || observed;
}

function sessionState(session) {
  if (!session?.live) return "off";
  const observed = session.status?.state || session.status;
  if (observed === "working") return "working";
  if (["blocked", "error"].includes(observed)) return "needs";
  return !observed || observed === "unknown" ? "unknown" : "ready";
}

export function renderProjectWorkspace(project, options) {
  const { bots = [], view = "thread", tasks = project?.tasks || [], records = [], onTask, onThread, onCreateTask, onRefresh, onTerminal, onWakeTerminal, onDelete, onError } = options;
  const host = element("div", "f6-canvas project-workspace");
  if (!project?.id) return host;
  const memberIds = project.bots || [];
  const head = element("header", "f6-head");
  const title = element("div", "f6-title");
  const titleRow = element("div", "title-row");
  titleRow.append(element("span", "f6-number", `#${project.number || ""}`), headingNode(project, onRefresh, onError));
  const context = element("div", "project-context");
  if (view === "board") {
    context.append(btn("← Thread", "crumb", onThread));
    context.append(element("span", "muted", "All tasks"));
  } else if (memberIds.length === 1) {
    const member = bots.find((row) => row.id === memberIds[0]) || { name: memberIds[0] };
    context.append(element("span", "chat-tag", "Direct chat"), element("span", "muted", `with @${member.name}`));
  } else {
    context.append(element("span", "muted", `${memberIds.length} Bots · @-address to wake one`));
  }
  title.append(titleRow, context);
  const actions = element("div", "head-actions");
  actions.append(botStack(project, memberIds, bots, onTerminal), projectMenu(project, memberIds, bots, onCreateTask, onRefresh, onTerminal, onDelete, onError));
  head.append(title, actions);
  host.append(head, rosterEditor(project, memberIds, bots, onRefresh, onError));
  host.append(view === "board"
    ? board(project, tasks, onTask, onCreateTask)
    : renderProjectThread(project, records, { bots, onTask, onTerminal, onWakeTerminal, onRefresh, onError }));
  return host;
}

function headingNode(project, onRefresh, onError) {
  const heading = element("h1", "room-title", project.title);
  heading.tabIndex = 0;
  heading.title = "Rename Project";
  heading.addEventListener("click", () => {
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
    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter") save();
      if (e.key === "Escape") { e.stopPropagation(); cancel(); }
    });
    input.addEventListener("blur", save);
    heading.replaceWith(input); input.focus(); input.select();
  });
  return heading;
}

// One Bot reads as a named participant; several Bots stay a compact stack whose
// accessible labels carry each observed state.
function botStack(project, ids, bots, onTerminal) {
  const sessions = new Map((project.botSessions || []).map((row) => [row.bot, row]));
  const named = ids.map((id) => {
    const member = bots.find((row) => row.id === id) || { id, name: id };
    const session = sessions.get(id) || {};
    const label = sessionLabel(session);
    const avatar = btn("", "bot-avatar", () => onTerminal?.(project.id, id, member.name));
    avatar.dataset.botId = id;
    avatar.setAttribute("aria-label", `Open @${member.name} terminal — ${label}`);
    avatar.title = `@${member.name} · ${label}`;
    avatar.append(element("span", "bot-initials", initials(member.name)), element("span", `bot-dot ${sessionState(session)}`), element("span", "bot-tip", `@${member.name} · ${label}`));
    return { avatar, member, label };
  });
  if (named.length === 1) {
    const pill = element("div", "bot-pill");
    pill.append(named[0].avatar, element("span", "bot-name", named[0].member.name));
    if (named[0].label !== "Not running") pill.append(element("span", "bot-state", named[0].label));
    return pill;
  }
  const group = element("div", "bot-stack");
  for (const row of named) group.append(row.avatar);
  return group;
}

function projectMenu(project, ids, bots, onCreateTask, onRefresh, onTerminal, onDelete, onError) {
  const menu = element("details", "menu");
  const summary = element("summary", "icon-button", "⋯");
  summary.setAttribute("aria-label", "Project menu");
  summary.title = "Project menu";
  const panel = element("div", "menu-panel");
  const close = () => { menu.open = false; };
  const item = (label, action, cls = "menu-item") => { const node = btn(label, cls, action); panel.append(node); return node; };
  item("New task", () => { close(); onCreateTask?.(project.id); });
  const only = ids.length === 1 ? bots.find((row) => row.id === ids[0]) : null;
  item("Open Bot terminal", () => { close(); onTerminal?.(project.id, ids[0], only?.name || "Bot"); });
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
  const box = element("div", "roster-editor");
  box.id = "roster-editor";
  box.hidden = true;
  const form = element("form", "worker-form");
  const choices = element("div", "choice-row");
  for (const member of bots) {
    const label = element("label", "choice");
    const input = Object.assign(document.createElement("input"), { type: "checkbox", value: member.id, checked: ids.includes(member.id) });
    label.append(input, document.createTextNode(` @${member.name}`));
    choices.append(label);
  }
  const save = btn("Save membership", "secondary");
  save.type = "submit";
  const cancel = btn("Cancel", "secondary", () => { box.hidden = true; });
  cancel.type = "button";
  form.append(choices, save, cancel);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const chosen = [...choices.querySelectorAll("input:checked")].map((input) => input.value);
    if (!chosen.length) return;
    const addBots = chosen.filter((id) => !ids.includes(id));
    const removeBots = ids.filter((id) => !chosen.includes(id));
    try {
      await transport.projectUpdate({ project: project.id, addBots, removeBots });
      box.hidden = true;
      await onRefresh?.();
    } catch (error) { onError?.(error); }
  });
  box.append(form);
  return box;
}

function board(project, tasks, onTask, onCreateTask) {
  const filter = filters.get(project.id) || { status: "active", query: "" };
  const host = element("section", "task-board");
  const tools = element("div", "board-tools");
  const redraw = (focusSearch) => {
    const replacement = board(project, tasks, onTask, onCreateTask);
    host.replaceWith(replacement);
    if (!focusSearch) return;
    const next = replacement.querySelector("[name=task_query]");
    if (next) { next.focus(); next.setSelectionRange(filter.query.length, filter.query.length); }
  };
  tools.append(btn("+ New task", "primary", () => onCreateTask?.(project.id)));
  for (const [key, label] of [["active", "Active"], ["needs", "Needs you"], ["delivered", "Delivered"], ["all", "All"]]) {
    tools.append(btn(label, filter.status === key ? "active" : "secondary", () => { filter.status = key; filters.set(project.id, filter); redraw(false); }));
  }
  const search = Object.assign(document.createElement("input"), { className: "filter-search", value: filter.query, placeholder: "Filter tasks by title or tag", name: "task_query" });
  search.addEventListener("input", () => { filter.query = search.value; filters.set(project.id, filter); redraw(true); });
  tools.append(search);
  host.append(tools);
  const visible = tasks.filter((task) => {
    const state = status(task);
    const q = filter.query.toLowerCase();
    if (q && !JSON.stringify(task).toLowerCase().includes(q)) return false;
    if (filter.status === "needs") return needs(task).length > 0;
    if (filter.status === "delivered") return ["delivered", "canceled"].includes(state);
    if (filter.status === "active") return !["delivered", "canceled"].includes(state);
    return true;
  });
  const open = (name) => visible.filter((task) => !needs(task).length && status(task) === name);
  const groups = [["needs", "Needs you", visible.filter((task) => needs(task).length)], ["in_progress", taskStatusLabels.in_progress, open("in_progress")], ["waiting", taskStatusLabels.waiting, open("waiting")], ["todo", taskStatusLabels.todo, open("todo")]];
  for (const [, label, rows] of groups) {
    if (!rows.length) continue;
    const section = element("section", "task-group");
    section.append(element("h2", "group-title", `${label} ${rows.length}`));
    for (const task of rows) section.append(taskRow(task, onTask));
    host.append(section);
  }
  for (const name of ["delivered", "canceled"]) {
    const rows = open(name);
    if (rows.length) host.append(settledGroup(`${project.id}:${name}`, taskStatusLabels[name], rows, onTask));
  }
  if (!visible.length) host.append(element("div", "empty-panel", tasks.length ? "No Tasks match this view." : "No Tasks yet. Ask a Bot, or create one here."));
  return host;
}

// Settled (Delivered/Canceled) Tasks each sit in a collapsed-by-default
// disclosure whose summary carries the count; opening reveals five rows and
// "Show N more" the rest. Both choices outlive the poll re-render.
function settledGroup(key, label, rows, onTask) {
  const shown = Math.min(doneShown.get(key) || 5, rows.length);
  const details = element("details", "task-group");
  details.open = doneOpen.has(key);
  details.addEventListener("toggle", () => {
    if (details.open) doneOpen.add(key);
    else doneOpen.delete(key);
  });
  details.append(element("summary", "group-title", `${label} ${rows.length}`));
  for (const task of rows.slice(0, shown)) details.append(taskRow(task, onTask));
  if (rows.length > shown) details.append(btn(`Show ${rows.length - shown} more`, "secondary", () => {
    doneShown.set(key, rows.length);
    details.replaceWith(settledGroup(key, label, rows, onTask));
  }));
  return details;
}

function taskRow(task, onTask) {
  const row = btn("", "task-row", () => onTask?.(task.id));
  row.dataset.taskId = task.id;
  const reasons = needs(task);
  row.append(element("span", `status-dot ${reasons.length ? "needs-you" : status(task).replace("_", "-")}`), element("span", "task-row-title", `#${task.number || ""} ${task.title}`));
  if (reasons.length) row.append(element("span", "needs-you-badge", reasons.map(needsYouLabel).join(" · ")));
  if (task.tags?.length) row.append(element("span", "tag-line", task.tags.map((x) => `#${x}`).join(" ")));
  return row;
}
