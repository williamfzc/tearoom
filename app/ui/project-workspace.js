// Project Layer-0 canvas: header, Bot roster, Thread/Tasks tabs, and task board.
import { renderProjectThread } from "./project-thread.js";
import { copyText, element, needsYouLabel, taskStatusLabels } from "./ui.js";
import { transport } from "./transport.js";

const pillNames = { working: "Working", idle: "Ready", done: "Ready", blocked: "Needs you", error: "Needs you" };
const filters = new Map();
const doneShown = new Map();
const doneOpen = new Set();
const btn = (text, cls, action) => { const b = element("button", cls, text); b.type = "button"; if (action) b.addEventListener("click", action); return b; };
const needs = (task) => (task.needsYou || []).map((x) => typeof x === "string" ? x : x.reason).filter(Boolean);
const status = (task) => task.status || task.progress || "todo";
// Observed Bot session states read as the contract's pill names; an unknown
// observation stays "Unknown" and a session without a live panel is "Not running".
const sessionLabel = (session) => {
  if (!session?.live) return "Not running";
  const observed = session.status?.state || session.status;
  if (!observed || observed === "unknown") return "Unknown";
  return pillNames[observed] || observed;
};

export function renderProjectWorkspace(project, options) {
  const { bots = [], tab = "tasks", tasks = project?.tasks || [], records = [], onTab, onTask, onCreateTask, onRefresh, onTerminal, onWakeTerminal, onDelete, onError } = options;
  const host = element("div", "f6-canvas project-workspace");
  if (!project?.id) return host;
  const memberIds = project.bots || [];
  const title = element("div", "f6-title");
  title.append(element("span", "f6-number", `#${project.number || ""}`));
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
  title.append(heading);
  const head = element("header", "f6-head"); head.append(title);
  head.append(btn("Copy CLI link", "secondary", () => copyText(project.joinRecipe || `tearoom project show --project ${project.id}`).catch((error) => onError?.(error))));
  head.append(btn("Open Project files", "secondary", () => transport.projectFilesOpen({ project: project.id })));
  head.append(btn("Delete", "danger-btn", async () => { if (!window.confirm(`Delete Project “${project.title}” and its Tasks?`)) return; try { await transport.projectDelete({ project: project.id, confirm: true }); await onDelete?.(project.id); } catch (error) { onError?.(error); } }));
  host.append(head, roster(project, memberIds, bots, onTerminal, onRefresh, onError));
  const tabs = element("nav", "f6-tabs");
  tabs.append(btn("Thread", tab === "thread" ? "active" : "secondary", () => onTab?.("thread")), btn("Tasks", tab === "tasks" ? "active" : "secondary", () => onTab?.("tasks")));
  host.append(tabs, tab === "thread"
    ? renderProjectThread(project, records, { bots, onTerminal, onWakeTerminal, onRefresh, onError })
    : board(project, tasks, onTask, onCreateTask));
  return host;
}

function roster(project, ids, bots, onTerminal, onRefresh, onError) {
  const section = element("section", "member-strip");
  const sessions = new Map((project.botSessions || []).map((row) => [row.bot, row]));
  for (const id of ids) {
    const b = bots.find((row) => row.id === id) || { id, name: id }; const session = sessions.get(id) || {};
    const pill = btn(`@${b.name}`, "member-pill", () => onTerminal?.(project.id, id, b.name)); pill.append(element("span", "terminal-trigger", ">_"), element("span", "member-state", sessionLabel(session))); section.append(pill);
  }
  const manage = element("details", "roster-manager"); manage.append(element("summary", "", "Manage Bots"));
  const form = element("form", "worker-form"); const choices = document.createElement("div");
  for (const b of bots) { const label = element("label", "choice"); const input = Object.assign(document.createElement("input"), { type: "checkbox", value: b.id, checked: ids.includes(b.id) }); label.append(input, document.createTextNode(` @${b.name}`)); choices.append(label); }
  const save = btn("Save membership", "secondary"); save.type = "submit"; form.append(choices, save); form.addEventListener("submit", async (e) => { e.preventDefault(); const chosen = [...choices.querySelectorAll("input:checked")].map((x) => x.value); const addBots = chosen.filter((id) => !ids.includes(id)); const removeBots = ids.filter((id) => !chosen.includes(id)); if (!chosen.length) return; try { await transport.projectUpdate({ project: project.id, addBots, removeBots }); await onRefresh?.(); } catch (error) { onError?.(error); } });
  manage.append(form); section.append(manage); return section;
}

function board(project, tasks, onTask, onCreateTask) {
  const filter = filters.get(project.id) || { status: "active", query: "" }; const host = element("section", "task-board"); const tools = element("div", "board-tools"); tools.append(btn("+ New task", "primary", () => onCreateTask?.(project.id)));
  const redraw = () => { const replacement = board(project, tasks, onTask, onCreateTask); host.replaceWith(replacement); const next = replacement.querySelector("[name=task_query]"); if (next) { next.focus(); next.setSelectionRange(filter.query.length, filter.query.length); } };
  for (const [key, label] of [["active", "Active"], ["needs", "Needs you"], ["delivered", "Delivered"], ["all", "All"]]) tools.append(btn(label, filter.status === key ? "active" : "secondary", () => { filter.status = key; filters.set(project.id, filter); redraw(); }));
  const search = Object.assign(document.createElement("input"), { className: "filter-search", value: filter.query, placeholder: "Filter tasks by title or tag", name: "task_query" }); search.addEventListener("input", () => { filter.query = search.value; filters.set(project.id, filter); redraw(); }); tools.append(search); host.append(tools);
  const visible = tasks.filter((t) => { const s = status(t); const q = filter.query.toLowerCase(); if (q && !JSON.stringify(t).toLowerCase().includes(q)) return false; if (filter.status === "needs") return needs(t).length > 0; if (filter.status === "delivered") return ["delivered", "canceled"].includes(s); if (filter.status === "active") return !["delivered", "canceled"].includes(s); return true; });
  const open = (name) => visible.filter((t) => !needs(t).length && status(t) === name);
  const groups = [["needs", "Needs you", visible.filter((t) => needs(t).length)], ["in_progress", taskStatusLabels.in_progress, open("in_progress")], ["waiting", taskStatusLabels.waiting, open("waiting")], ["todo", taskStatusLabels.todo, open("todo")]];
  for (const [key, label, rows] of groups) { if (!rows.length) continue; const sec = element("section", "task-group"); sec.append(element("h2", "group-title", `${label} ${rows.length}`)); for (const task of rows) sec.append(taskRow(task, onTask)); host.append(sec); }
  for (const name of ["delivered", "canceled"]) {
    const label = taskStatusLabels[name];
    const rows = open(name);
    if (rows.length) host.append(settledGroup(`${project.id}:${name}`, label, rows, onTask));
  }
  if (!visible.length) host.append(element("div", "empty-panel", tasks.length ? "No Tasks match this view." : "No Tasks yet. Create the first one from this Project.")); return host;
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

function taskRow(task, onTask) { const row = btn("", "task-row", () => onTask?.(task.id)); row.dataset.taskId = task.id; const reasons = needs(task); row.append(element("span", `status-dot ${reasons.length ? "needs-you" : status(task).replace("_", "-")}`), element("span", "task-row-title", `#${task.number || ""} ${task.title}`)); if (reasons.length) row.append(element("span", "needs-you-badge", reasons.map(needsYouLabel).join(" · "))); if (task.tags?.length) row.append(element("span", "tag-line", task.tags.map((x) => `#${x}`).join(" "))); return row; }
