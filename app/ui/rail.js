// Navigation rail: global search, Bots (with expandable active tasks), and Projects (Needs you first + collapsible History).
import { avatarFill, element, needsYouLabel, needsYouReasons, NEEDS_YOU_SHORT, stageDotClass } from "./ui.js";

const openHistoryProjects = new Set();
const expandedBots = new Set();

function matchesQuery(q, fields) {
  if (!q) return true;
  return fields.join(" ").toLowerCase().includes(q);
}

function rankTask(a, b) {
  const rank = (t) => (needsYouReasons(t).length ? 0 : t.progress === "in_progress" ? 1 : t.progress === "waiting" ? 2 : 3);
  return rank(a) - rank(b);
}

export function renderRail(els, snapshot, route, handlers, searchQuery = "") {
  const q = String(searchQuery || "").trim().toLowerCase();
  const bots = snapshot?.bots || [];
  const projects = snapshot?.projects || [];

  const botNodes = [];
  for (const bot of bots) {
    const activeTasks = (bot.tasks || [])
      .filter((t) => t.progress !== "delivered" && t.progress !== "canceled")
      .sort(rankTask);
    const botMatch = matchesQuery(q, [bot.name, bot.cliBadge, bot.purpose]);
    const matchingActive = activeTasks.filter((t) => matchesQuery(q, [`#${t.number}`, t.title, ...(t.tags || []), bot.name]));
    if (q && !botMatch && !matchingActive.length) continue;

    const rowWrap = element("div", "rail-bot-wrap");
    const btn = element("button", "rail-item");
    btn.type = "button";
    btn.dataset.botId = bot.id;
    if (route?.kind === "bot" && route.id === bot.id) btn.setAttribute("aria-current", "page");

    const avatar = element("span", "avatar");
    avatarFill(avatar, bot.name, true);
    const title = element("span", "rail-item-title", bot.name);
    btn.append(avatar, title);

    if (bot.needsYouCount > 0) {
      const c = element("span", "rail-count-warn", String(bot.needsYouCount));
      c.title = `${bot.needsYouCount} Needs you`;
      btn.append(c);
    } else if (bot.activeCount > 0) {
      const c = element("span", "rail-count-active", String(bot.activeCount));
      c.title = `${bot.activeCount} active`;
      btn.append(c);
    }
    btn.addEventListener("click", () => handlers.onOpenBot(bot.id));
    btn.addEventListener("dblclick", () => handlers.onOpenBot(bot.id, { pin: true }));

    if (activeTasks.length > 0) {
      const open = Boolean(q && matchingActive.length) || expandedBots.has(bot.id);
      const toggle = element("button", "rail-bot-toggle", open ? "▾" : "▸");
      toggle.type = "button";
      toggle.title = open ? "Collapse active tasks" : "Show active tasks";
      toggle.setAttribute("aria-expanded", String(open));
      toggle.addEventListener("click", (e) => {
        e.stopPropagation();
        if (expandedBots.has(bot.id)) expandedBots.delete(bot.id);
        else expandedBots.add(bot.id);
        renderRail(els, snapshot, route, handlers, searchQuery);
      });
      rowWrap.append(btn, toggle);
      botNodes.push(rowWrap);
      if (open) {
        const sub = element("div", "rail-bot-tasks");
        for (const t of (q ? matchingActive : activeTasks).slice(0, 8)) {
          sub.append(taskRow(t, route, handlers));
        }
        botNodes.push(sub);
      }
    } else {
      botNodes.push(btn);
    }
  }
  els.botsList.replaceChildren(...botNodes);

  const projNodes = [];
  for (const proj of projects) {
    const projMatch = matchesQuery(q, [`#${proj.number}`, proj.title, ...(proj.tags || [])]);
    const active = [...proj.active]
      .sort(rankTask)
      .filter((t) => projMatch || matchesQuery(q, [`#${t.number}`, t.title, ...(t.tags || []), t.waitingOn || ""]));
    const history = proj.history
      .filter((t) => projMatch || matchesQuery(q, [`#${t.number}`, t.title, ...(t.tags || [])]));
    if (q && !projMatch && !active.length && !history.length) continue;

    const pBtn = element("button", "rail-item");
    pBtn.type = "button";
    pBtn.dataset.roomId = proj.id;
    if (route?.kind === "project" && route.id === proj.id) pBtn.setAttribute("aria-current", "page");
    pBtn.append(element("span", "rail-item-title", proj.title));
    if (proj.counts.needsYou > 0) {
      const c = element("span", "rail-count-warn", String(proj.counts.needsYou));
      c.title = `${proj.counts.needsYou} Needs you`;
      pBtn.append(c);
    } else if (needsYouReasons(proj).length) {
      pBtn.append(element("span", "status-dot needs-you"));
    } else if (proj.active.length > 0) {
      pBtn.append(element("span", "rail-meta", String(proj.active.length)));
    }
    pBtn.addEventListener("click", () => handlers.onOpenProject(proj.id));
    pBtn.addEventListener("dblclick", () => handlers.onOpenProject(proj.id, { pin: true }));
    projNodes.push(pBtn);

    for (const task of active) projNodes.push(taskRow(task, route, handlers));

    if (history.length) {
      const details = element("details", "rail-history");
      const hasCurrentHistory = route?.kind === "room" && history.some((t) => t.id === route.id);
      details.open = Boolean(q) || openHistoryProjects.has(proj.id) || hasCurrentHistory;
      details.append(element("summary", "", `History (${history.length})`));
      for (const task of history) details.append(taskRow(task, route, handlers));
      details.addEventListener("toggle", () => {
        if (details.open) openHistoryProjects.add(proj.id);
        else openHistoryProjects.delete(proj.id);
      });
      projNodes.push(details);
    }
  }
  els.projectsList.replaceChildren(...projNodes);
}

function taskRow(task, route, handlers) {
  const btn = element("button", "rail-item rail-task");
  btn.type = "button";
  btn.dataset.roomId = task.id;
  if (route?.kind === "room" && route.id === task.id) btn.setAttribute("aria-current", "page");
  const titleWrap = element("span", "rail-item-title");
  if (task.number) titleWrap.append(element("span", "rail-num", `#${task.number} `));
  titleWrap.append(document.createTextNode(task.title));
  btn.append(
    element("span", stageDotClass(task.progress, task.needsYou)),
    titleWrap,
  );
  const reasons = needsYouReasons(task);
  if (reasons.length) {
    btn.append(element("span", "needs-you-badge", needsYouLabel(reasons, NEEDS_YOU_SHORT)));
  } else if (task.progress === "waiting") {
    btn.append(element("span", "rail-meta", "Waiting"));
  } else if (task.progress === "canceled") {
    btn.append(element("span", "rail-meta", "Canceled"));
  }
  btn.addEventListener("click", () => handlers.onOpenRoom(task.id));
  btn.addEventListener("dblclick", () => handlers.onOpenRoom(task.id, { pin: true }));
  return btn;
}
