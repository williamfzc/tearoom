// Workspace navigation for Projects, Bots, and Settings.
import { summarizeBot } from "./bot-form.js";
import { botStatusDot, element, icon, needsYouLabel } from "./ui.js";

function openCount(project) {
  const c = project?.counts || {};
  return (c.todo || 0) + (c.inProgress || 0) + (c.waiting || 0);
}

export function renderRail(data, route, _peekId, options) {
  const { onNavigate, agents = [] } = options;
  const projectsHost = document.getElementById("rail-projects");
  const botsHost = document.getElementById("rail-bots");
  const settings = document.getElementById("workspace-settings-button");
  if (!settings.firstElementChild) settings.prepend(icon("settings", 15));
  if (route?.kind === "settings") settings.setAttribute("aria-current", "page");
  else settings.removeAttribute("aria-current");
  const activeProject = route?.kind === "project" ? route.id : null;
  const activeBot = route?.kind === "bot" ? route.id : null;

  const projectRows = (data?.projects || []).map((project) => {
    const item = element("button", "rail-item rail-project-item");
    item.type = "button";
    item.dataset.projectId = project.id;
    if (project.id === activeProject) item.setAttribute("aria-current", "page");
    item.append(element("span", "rail-item-title", project.title));
    if (project.counts?.needsYou > 0) {
      item.append(
        element("span", "status-dot needs-you"),
        element("span", "rail-count-warn", String(project.counts.needsYou)),
      );
    } else if (openCount(project) > 0) {
      item.append(element("span", "rail-count-muted", String(openCount(project))));
    }
    item.addEventListener("click", () => onNavigate("project", project.id));
    return item;
  });
  projectsHost.replaceChildren(
    ...(projectRows.length ? projectRows : [element("p", "rail-empty", "No projects")]),
  );

  if (botsHost) {
    const botRows = (data?.bots || []).map((bot) => {
      const item = element("button", "rail-item rail-bot-item");
      item.type = "button";
      item.dataset.botId = bot.id;
      if (bot.id === activeBot) item.setAttribute("aria-current", "page");
      const meta = element("span", "rail-bot-meta");
      meta.append(
        element("span", "rail-bot-name", bot.name),
        element("span", "rail-bot-model", summarizeBot(bot, agents)),
      );
      if (bot.openAskCount > 0) {
        meta.append(element("span", "rail-bot-ask", `${needsYouLabel("ask")} (${bot.openAskCount})`));
      }
      item.append(botStatusDot(bot), meta);
      item.addEventListener("click", () => onNavigate("bot", bot.id));
      return item;
    });
    botsHost.replaceChildren(
      ...(botRows.length ? botRows : [element("p", "rail-empty", "No bots yet")]),
    );
  }
}
