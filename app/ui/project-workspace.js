// Pure Project Task Board: single-row title + Task actions and hairline grouped Tasks.
import { liveDot, liveElapsed, statePill } from "./live-state.js";
import { renderProjectWakes } from "./project-wakes.js";
import { transport } from "./transport.js";
import { copyText, element, formatFullTime, formatRelativeTime, icon, needsYouLabel, taskStatusLabels } from "./ui.js";

const groupShown = new Map();
const groupCollapsed = new Set();
const groupOpen = new Set();
const boardFilters = new Map();
const btn = (text, cls, action) => { const b = element("button", cls, text); b.type = "button"; if (action) b.addEventListener("click", action); return b; };
const needs = (task) => (task.needsYou || []).map((x) => (typeof x === "string" ? x : x.reason)).filter(Boolean);
const status = (task) => task.status || task.progress || "todo";

export function renderProjectWorkspace(project, options) {
  const { bots = [], tasks = project?.tasks || [], activeTaskId = null, onTask, onCreateTask, onRefresh, onDelete, onError, onCopyCli } = options;
  const host = element("div", "f6-canvas project-workspace");
  if (!project?.id) return host;

  const head = element("header", "f6-head");
  head.setAttribute("data-tauri-drag-region", "deep");
  const titleWrap = element("div", "f6-head-left");
  titleWrap.append(headingNode(project, onRefresh, onError));
  if (project.counts?.activeWorkers > 0) {
    titleWrap.append(statePill("working", `${project.counts.activeWorkers} running`, { compact: true }));
  }
  const actions = element("div", "head-actions");
  actions.append(btn("+ New task", "primary", () => onCreateTask?.(project.id)), projectMenu(project, onDelete, onError, onCopyCli));
  head.append(titleWrap, actions);
  host.append(head);
  host.append(board(project, tasks, bots, activeTaskId, onTask, onCreateTask, onCopyCli));
  const wakes = renderProjectWakes(project, { bots, onRefresh, onError });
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

function projectMenu(project, onDelete, onError, onCopyCli) {
  const menu = element("details", "menu");
  const summary = Object.assign(element("summary", "icon-button"), { title: "Project menu" });
  summary.setAttribute("aria-label", "Project menu");
  summary.append(icon("more", 16));
  const panel = element("div", "menu-panel");
  const close = () => { menu.open = false; };
  const item = (label, action, cls = "menu-item") => { const node = btn(label, cls, action); panel.append(node); return node; };
  item("Copy CLI link", async () => {
    close();
    try {
      const recipe = project.joinRecipe || await onCopyCli?.(project.id);
      await copyText(recipe);
    } catch (error) { onError?.(error); }
  });
  item("Delete Project", async () => {
    close();
    if (!window.confirm(`Delete Project “${project.title}” and its Tasks?`)) return;
    try { await transport.projectDelete({ project: project.id, confirm: true }); await onDelete?.(project.id); } catch (error) { onError?.(error); }
  }, "menu-item danger");
  menu.append(summary, panel);
  return menu;
}

function board(project, tasks, bots, activeTaskId, onTask, onCreateTask, onCopyCli) {
  const host = element("section", "task-board");
  const filter = boardFilters.get(project.id) || { query: "", status: "all", tag: "all", needs: false };
  if (tasks.length) host.append(filterBar(project, tasks, filter, { bots, activeTaskId, onTask, onCreateTask, onCopyCli }));
  const visible = tasks.filter((task) => matchesFilter(task, filter));
  const open = (name) => visible.filter((task) => !needs(task).length && status(task) === name);
  const needsRows = visible.filter((t) => needs(t).length);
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
  if (visible.length) {
    const columns = element("div", "task-board-columns");
    columns.append(element("span", null, "Task"), element("span", "task-row-side", "Status"));
    host.append(columns);
  }
  for (const [key, label, rows, defaultOpen] of groups) {
    if (rows.length) host.append(taskGroup(`${project.id}:${key}`, label, rows, bots, activeTaskId, onTask, defaultOpen));
  }
  if (!tasks.length) {
    if (!(project.openWakes || []).length) {
      const empty = element("div", "empty-panel");
      empty.append(element("p", "muted", bots.length
        ? "No tasks yet. Create a Task above or instruct a Bot from the left rail."
        : "No tasks yet. Create a Task above, or add a Bot from the left rail."));
      host.append(empty);
    }
  } else if (!visible.length) {
    const empty = element("div", "empty-panel task-filter-empty");
    empty.append(element("p", "muted", "No Tasks match these filters."));
    empty.append(btn("Clear filters", "secondary", () => {
      boardFilters.delete(project.id);
      host.replaceWith(board(project, tasks, bots, activeTaskId, onTask, onCreateTask, onCopyCli));
    }));
    host.append(empty);
  }
  return host;
}

function matchesFilter(task, filter) {
  const query = filter.query.trim().toLowerCase();
  if (query && ![task.title, task.description, task.statusNote, task.status_note, ...(task.tags || [])]
    .filter(Boolean).some((value) => String(value).toLowerCase().includes(query))) return false;
  if (filter.status !== "all" && status(task) !== filter.status) return false;
  if (filter.tag !== "all" && !(task.tags || []).includes(filter.tag)) return false;
  if (filter.needs && !needs(task).length) return false;
  return true;
}

function filterBar(project, tasks, filter, { bots, activeTaskId, onTask, onCreateTask, onCopyCli }) {
  const bar = element("form", "task-filters");
  bar.setAttribute("aria-label", "Filter Tasks");
  const search = element("input", "text-input");
  search.type = "search";
  search.value = filter.query;
  search.placeholder = "Filter Tasks";
  search.setAttribute("aria-label", "Filter Tasks");
  const statusFilter = element("select", "text-input");
  statusFilter.setAttribute("aria-label", "Status filter");
  statusFilter.append(new Option("All statuses", "all"));
  for (const [value, label] of Object.entries(taskStatusLabels)) {
    if (value !== "reopened") statusFilter.append(new Option(label, value));
  }
  statusFilter.value = filter.status;
  const tagFilter = element("select", "text-input");
  tagFilter.setAttribute("aria-label", "Tag filter");
  tagFilter.append(new Option("All tags", "all"));
  [...new Set(tasks.flatMap((task) => task.tags || []))].sort().forEach((tag) => tagFilter.append(new Option(`#${tag}`, tag)));
  tagFilter.value = filter.tag;
  const needsFilter = element("input", "");
  needsFilter.type = "checkbox";
  needsFilter.checked = filter.needs;
  needsFilter.setAttribute("aria-label", "Needs your attention");
  const needsLabel = element("label", "task-filter-check");
  needsLabel.append(needsFilter, document.createTextNode("Needs your attention"));
  const update = () => {
    const keepSearch = document.activeElement === search;
    const cursor = search.selectionStart;
    const boardHost = bar.closest(".task-board");
    boardFilters.set(project.id, { query: search.value, status: statusFilter.value, tag: tagFilter.value, needs: needsFilter.checked });
    const nextBoard = board(project, tasks, bots, activeTaskId, onTask, onCreateTask, onCopyCli);
    boardHost?.replaceWith(nextBoard);
    const nextSearch = nextBoard.querySelector("input[type='search']");
    if (nextSearch && keepSearch) {
      nextSearch.focus();
      if (cursor != null) nextSearch.setSelectionRange(cursor, cursor);
    }
  };
  bar.addEventListener("submit", (event) => event.preventDefault());
  search.addEventListener("input", update);
  statusFilter.addEventListener("change", update);
  tagFilter.addEventListener("change", update);
  needsFilter.addEventListener("change", update);
  bar.append(search, statusFilter, tagFilter, needsLabel);
  return bar;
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
  if (reasons.length) return liveDot("needs", "Needs attention");
  if (task.workers?.active > 0) return liveDot("working", "Running");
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
    const tone = act?.state === "launching" || act?.state === "pending" ? "waking" : "working";
    const phase = act?.state === "launching" ? "Launching" : act?.state === "pending" ? "Queued" : "Running";
    const who = [act?.agent, task.workers.active > 1 ? `+${task.workers.active - 1}` : ""].filter(Boolean).join(" ");
    const pill = element("span", "task-live-pill");
    pill.append(liveDot(tone), element("span", "", who ? `${phase} · ${who}` : `${task.workers.active} running`));
    const elapsed = liveElapsed(act?.startedMs);
    if (elapsed) pill.append(elapsed);
    return pill;
  }
  const names = (task.assignees || []).slice(0, 2).map((id) => `@${botName(bots, id)}`).join(" ");
  const updated = task.latestActivity?.at || task.updated || task.created;
  const time = element("span", "task-row-time");
  if (names) time.append(document.createTextNode(`${names} · `));
  const relative = element("span", "task-row-relative", formatRelativeTime(updated));
  relative.dataset.relativeTime = updated;
  relative.title = formatFullTime(updated);
  time.append(relative);
  return time;
}

function taskRow(task, bots, activeTaskId, onTask) {
  const row = btn("", "task-row", () => onTask?.(task.id));
  row.dataset.taskId = task.id;
  if (task.id === activeTaskId) row.setAttribute("aria-current", "true");
  const reasons = needs(task);
  if (!reasons.length && task.workers?.active > 0) row.classList.add("is-live");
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
  const side = element("span", "task-row-side");
  if (reasons.length || !(task.workers?.active > 0)) {
    side.append(element("span", "task-row-state", taskStatusLabels[status(task)] || status(task)));
  }
  if (signal.textContent) side.append(signal);
  row.append(side);
  return row;
}
