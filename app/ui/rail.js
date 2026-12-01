// Navigation rail: global Bots list and Projects (management Rooms + grouped Active/History child tasks).
import { avatarFill, element } from "./ui.js";

export function renderRail(els, snapshot, route, handlers) {
  const bots = snapshot?.bots || [];
  const projects = snapshot?.projects || [];

  els.botsList.replaceChildren(
    ...bots.map((bot) => {
      const btn = element("button", "rail-item");
      btn.type = "button";
      btn.dataset.botId = bot.id;
      if (route?.kind === "bot" && route.id === bot.id) btn.setAttribute("aria-current", "page");

      const avatar = element("span", "avatar");
      avatarFill(avatar, bot.name, true);
      const title = element("span", "rail-item-title", bot.name);
      btn.append(avatar, title);

      if (bot.needsYouCount > 0) {
        btn.append(element("span", "needs-you-badge", `${bot.needsYouCount} Needs you`));
      } else if (bot.activeCount > 0) {
        btn.append(element("span", "rail-meta", `${bot.activeCount} active`));
      }
      btn.addEventListener("click", () => handlers.onOpenBot(bot.id));
      return btn;
    }),
  );

  const projNodes = [];
  for (const proj of projects) {
    const pBtn = element("button", "rail-item");
    pBtn.type = "button";
    pBtn.dataset.roomId = proj.id;
    if (route?.kind === "project" && route.id === proj.id) pBtn.setAttribute("aria-current", "page");
    pBtn.append(element("span", "rail-item-title", proj.title));
    if (proj.counts.needsYou > 0) {
      pBtn.append(element("span", "needs-you-badge", "Needs you"));
    } else if (proj.active.length > 0) {
      pBtn.append(element("span", "rail-meta", String(proj.active.length)));
    }
    pBtn.addEventListener("click", () => handlers.onOpenProject(proj.id));
    projNodes.push(pBtn);

    if (proj.active.length) {
      projNodes.push(element("div", "rail-subhead", "Active"));
      for (const task of proj.active) projNodes.push(taskRow(task, route, handlers));
    }
    if (proj.history.length) {
      projNodes.push(element("div", "rail-subhead", "History"));
      for (const task of proj.history) projNodes.push(taskRow(task, route, handlers));
    }
  }
  els.projectsList.replaceChildren(...projNodes);
}

function taskRow(task, route, handlers) {
  const btn = element("button", "rail-item rail-task");
  btn.type = "button";
  btn.dataset.roomId = task.id;
  if (route?.kind === "room" && route.id === task.id) btn.setAttribute("aria-current", "page");
  btn.append(element("span", "rail-item-title", task.title));
  if (task.needsYou) {
    btn.append(element("span", "needs-you-badge", "Needs you"));
  } else if (task.progress === "waiting") {
    btn.append(element("span", "rail-meta", "Waiting"));
  }
  btn.addEventListener("click", () => handlers.onOpenRoom(task.id));
  return btn;
}
