// Workspace rail: live Needs-you triage, calm Projects list, search-revealed Tasks, and Bots.
import { element, icon, initials, needsYouLabel } from "./ui.js";

const statusRank = { in_progress: 0, waiting: 1, todo: 2, delivered: 3, canceled: 4 };
const reasonOf = (x) => (typeof x === "string" ? x : x?.reason);

function projectOfTask(data, taskId) {
  return (data?.projects || []).find((project) => (project.tasks || []).some((task) => task.id === taskId));
}

function collectNeeds(data, onNavigate, onOpenTask) {
  const items = [];
  for (const project of data?.projects || []) {
    const seen = new Set();
    for (const item of project.needsYou || []) {
      const reason = reasonOf(item);
      if (reason !== "ask" && !item?.bot) continue;
      const key = `${project.id}:${reason}:${item?.bot || ""}`;
      if (seen.has(key)) continue;
      seen.add(key);
      items.push({ title: `#${project.number} ${project.title}`, reason, act: () => onNavigate("project", project.id), kind: "project", id: project.id });
    }
    for (const task of project.tasks || []) {
      const reasons = (task.needsYou || []).map(reasonOf).filter((r) => r && r !== "ask");
      if (!reasons.length) continue;
      items.push({ title: `#${task.number} ${task.title}`, reason: reasons[0], act: () => onOpenTask(task.id), kind: "task", id: task.id });
    }
  }
  return items;
}

export function renderRail(data, route, peekId, options) {
  const { query = "", onNavigate, onOpenTask } = options;
  const projectsHost = document.getElementById("rail-projects");
  const botsHost = document.getElementById("rail-bots");
  const needsGroup = document.getElementById("rail-needs-group");
  const needsHost = document.getElementById("rail-needs");
  const needsCount = document.getElementById("rail-needs-count");
  const needle = query.toLowerCase().trim().replace(/^#/, "");
  const match = (...values) => !needle || values.some((value) => String(value ?? "").toLowerCase().includes(needle));
  const activeProject = route?.kind === "project" || route?.kind === "board" ? route.id : projectOfTask(data, peekId || route?.id)?.id;

  const needsItems = collectNeeds(data, onNavigate, onOpenTask);
  if (needsGroup && needsHost && needsCount) {
    needsGroup.hidden = !needsItems.length || Boolean(needle);
    needsCount.textContent = String(needsItems.length);
    needsHost.replaceChildren(...needsItems.map((entry) => {
      const btn = element("button", "rail-item rail-need-item");
      btn.type = "button";
      btn.dataset[`need${entry.kind === "task" ? "Task" : "Project"}`] = entry.id;
      btn.append(element("span", "status-dot needs-you"), element("span", "rail-item-title", entry.title), element("span", "rail-need-reason", needsYouLabel(entry.reason)));
      btn.addEventListener("click", entry.act);
      return btn;
    }));
  }

  const rows = [];
  for (const project of data?.projects || []) {
    const tasks = project.tasks || [];
    const matching = needle
      ? tasks.filter((t) => match(t.title, t.number, ...(t.tags || []))).sort((a, b) => {
        const rankDiff = (statusRank[a.status] ?? 9) - (statusRank[b.status] ?? 9);
        return rankDiff !== 0 ? rankDiff : (b.number || 0) - (a.number || 0);
      })
      : [];
    if (!match(project.title, project.number) && !matching.length) continue;
    rows.push(projectRow(project, {
      matching, active: project.id === activeProject, peekId, onNavigate, onOpenTask,
    }));
  }
  projectsHost.replaceChildren(...rows);

  const botNeeds = new Set((data?.projects || []).flatMap((p) => (p.needsYou || []).map((x) => x?.bot).filter(Boolean)));
  botsHost.replaceChildren(...(data?.bots || []).filter((item) => match(item.name, item.id)).map((item) => {
    const row = element("button", "rail-item rail-bot");
    row.type = "button";
    row.dataset.botId = item.id;
    if (item.activeCount) row.title = `${item.activeCount} active`;
    if (route?.kind === "bot" && route.id === item.id) row.setAttribute("aria-current", "page");
    row.append(element("span", "rail-avatar", initials(item.name)), element("span", "rail-item-title", item.name));
    if (botNeeds.has(item.id)) row.append(element("span", "status-dot needs-you"));
    row.addEventListener("click", () => onNavigate("bot", item.id));
    return row;
  }));
}

function projectRow(project, { matching, active, peekId, onNavigate, onOpenTask }) {
  const group = element("div", "rail-project-group");
  const item = element("button", "rail-item rail-project-item");
  item.type = "button";
  item.dataset.projectId = project.id;
  if (active) item.setAttribute("aria-current", "page");
  item.append(icon("folder", 15), element("span", "rail-item-title", `#${project.number} ${project.title}`));
  if (project.counts?.needsYou) item.append(element("span", "rail-count-warn", String(project.counts.needsYou)));
  item.addEventListener("click", () => onNavigate("project", project.id));
  group.append(item);
  if (!matching.length) return group;

  const list = element("div", "rail-tasks");
  for (const task of matching.slice(0, 6)) {
    const taskRow = element("button", "rail-task");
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
