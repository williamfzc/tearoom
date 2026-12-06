// Workspace rail: Projects expand into their Tasks, and Bots stay one quiet group.
import { element } from "./ui.js";

// Expansion outlives a poll re-render; the active Project always shows its Tasks.
const expanded = new Set();

export function initials(name) {
  return String(name || "?").trim().split(/\s+/).map((part) => part[0]).join("").slice(0, 2).toUpperCase();
}

function projectOfTask(data, taskId) {
  return (data?.projects || []).find((project) => (project.tasks || []).some((task) => task.id === taskId));
}

export function renderRail(data, route, peekId, options) {
  const { query = "", onNavigate, onOpenTask, onOpenBoard } = options;
  const projectsHost = document.getElementById("rail-projects");
  const botsHost = document.getElementById("rail-bots");
  const needle = query.toLowerCase().trim().replace(/^#/, "");
  const match = (...values) => !needle || values.some((value) => String(value ?? "").toLowerCase().includes(needle));
  const activeProject = route?.kind === "project" || route?.kind === "board" ? route.id : projectOfTask(data, peekId)?.id;

  const rows = [];
  for (const project of data?.projects || []) {
    const tasks = project.tasks || [];
    const matching = tasks.filter((task) => match(task.title, task.number, ...(task.tags || [])));
    if (!match(project.title, project.number) && !matching.length) continue;
    const open = expanded.has(project.id) || Boolean(needle) || project.id === activeProject;
    rows.push(projectRow(project, {
      open, matching, active: project.id === activeProject, peekId,
      onToggle: (next) => { if (next) expanded.add(project.id); else expanded.delete(project.id); options.rerender(); },
      rerender: options.rerender,
      onNavigate, onOpenTask, onOpenBoard,
    }));
  }
  projectsHost.replaceChildren(...rows);
  botsHost.replaceChildren(...(data?.bots || []).filter((item) => match(item.name, item.id)).map((item) => {
    const row = element("button", "rail-item rail-bot", "");
    row.type = "button";
    row.dataset.botId = item.id;
    if (route?.kind === "bot" && route.id === item.id) row.setAttribute("aria-current", "page");
    row.append(element("span", "rail-avatar", initials(item.name)), element("span", "rail-item-title", item.name));
    if (item.activeCount) row.append(element("span", "rail-meta", String(item.activeCount)));
    row.addEventListener("click", () => onNavigate("bot", item.id));
    return row;
  }));
}

function projectRow(project, options) {
  const { open, matching, active, peekId, onToggle, onNavigate, onOpenTask, onOpenBoard } = options;
  const group = element("div", "rail-project-group");
  const row = element("div", "rail-project");
  const toggle = element("button", "rail-twisty", open ? "⌄" : "›");
  toggle.type = "button";
  toggle.setAttribute("aria-expanded", String(open));
  toggle.setAttribute("aria-label", `Tasks of #${project.number} ${project.title}`);
  toggle.addEventListener("click", () => onToggle(!open));
  const item = element("button", "rail-item rail-project-item", "");
  item.type = "button";
  item.dataset.projectId = project.id;
  if (active) item.setAttribute("aria-current", "page");
  item.append(element("span", "rail-item-title", `#${project.number} ${project.title}`));
  if (project.counts?.needsYou) item.append(element("span", "rail-count-warn", String(project.counts.needsYou)));
  item.addEventListener("click", () => onNavigate("project", project.id));
  row.append(toggle, item);
  group.append(row);

  if (!open) return group;
  const list = element("div", "rail-tasks");
  const all = element("button", "rail-task rail-task-all", "");
  all.type = "button";
  all.dataset.projectBoard = project.id;
  all.append(element("span", "rail-task-title", `All tasks${matching.length ? ` (${matching.length})` : ""}`));
  all.addEventListener("click", () => onOpenBoard(project.id));
  list.append(all);
  for (const task of matching.slice(0, 6)) {
    const taskRow = element("button", "rail-task", "");
    taskRow.type = "button";
    taskRow.dataset.taskId = task.id;
    if (task.id === peekId) taskRow.setAttribute("aria-current", "page");
    const reasons = task.needsYou || [];
    taskRow.append(element("span", `status-dot ${reasons.length ? "needs-you" : String(task.status || "todo").replace("_", "-")}`));
    taskRow.append(element("span", "rail-task-title", `#${task.number} ${task.title}`));
    taskRow.addEventListener("click", () => onOpenTask(task.id));
    list.append(taskRow);
  }
  group.append(list);
  return group;
}
