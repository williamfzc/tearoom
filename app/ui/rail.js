// Workspace navigation for Projects, Bots, and Settings.
import { summarizeBot } from "./bot-form.js";
import { botLiveState, liveDot } from "./live-state.js";
import { element, icon, needsYouLabel } from "./ui.js";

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
        liveDot("needs"),
        element("span", "rail-count-warn", String(project.counts.needsYou)),
      );
      item.setAttribute("aria-label", `${project.title}, ${project.counts.needsYou} need your attention`);
    } else if (project.counts?.activeWorkers > 0) {
      const n = project.counts.activeWorkers;
      item.append(liveDot("working"), element("span", "rail-count-live", String(n)));
      item.setAttribute("aria-label", `${project.title}, ${n} worker${n > 1 ? "s" : ""} running`);
    } else if (openCount(project) > 0) {
      item.append(element("span", "rail-count-muted", String(openCount(project))));
      item.setAttribute("aria-label", `${project.title}, ${openCount(project)} open tasks`);
    }
    item.addEventListener("click", () => onNavigate("project", project.id));
    return item;
  });
  projectsHost.replaceChildren(...projectRows);

  if (botsHost) {
    const botRows = (data?.bots || []).map((bot) => {
      const item = element("button", "rail-item rail-bot-item");
      item.type = "button";
      item.dataset.botId = bot.id;
      if (bot.id === activeBot) item.setAttribute("aria-current", "page");
      const meta = element("span", "rail-bot-meta");
      const live = botLiveState(bot);
      item.title = `${summarizeBot(bot, agents)} · ${live.label}`;
      meta.append(element("span", "rail-bot-name", bot.name));
      if (bot.openAskCount > 0) {
        meta.append(element("span", "rail-bot-ask", `${needsYouLabel("ask")} (${bot.openAskCount})`));
      } else if (live.live) {
        const text = live.detail ? `${live.label} · ${live.detail}` : live.label;
        meta.append(element("span", `rail-bot-status is-${live.tone}`, text));
      }
      item.append(liveDot(live.tone, live.label), meta);
      item.addEventListener("click", () => onNavigate("bot", bot.id));
      return item;
    });
    botsHost.replaceChildren(...botRows);
  }
}
