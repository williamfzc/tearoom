// Workspace rail: flat Projects list with restrained attention counts and footer Bots entry.
import { element } from "./ui.js";

export function renderRail(data, route, _peekId, options) {
  const { onNavigate } = options;
  const projectsHost = document.getElementById("rail-projects");
  const botsBtn = document.getElementById("rail-bots-btn");
  const activeProject = route?.kind === "project" || route?.kind === "board" ? route.id : null;

  const rows = (data?.projects || []).map((project) => {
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
    }
    item.addEventListener("click", () => onNavigate("project", project.id));
    return item;
  });
  projectsHost.replaceChildren(...(rows.length ? rows : [element("p", "rail-empty", "No projects")]));

  if (botsBtn) {
    if (route?.kind === "bot") botsBtn.setAttribute("aria-current", "page");
    else botsBtn.removeAttribute("aria-current");
    const botAlert = (data?.projects || []).some((project) =>
      (project.needsYou || []).some((entry) => entry?.reason === "attention" || (entry?.bot && entry?.reason !== "ask")));
    botsBtn.replaceChildren(element("span", "", "Bots"));
    if (botAlert) botsBtn.append(element("span", "status-dot needs-you"));
  }
}
