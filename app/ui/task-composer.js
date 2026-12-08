// Task creation modal with optional Project selection, criteria, and Bot assignees.
import { transport } from "./src/ipc/transport.ts";
import { element } from "./ui.js";

/**
 * @param {HTMLElement} container
 * @param {import("./src/ipc/types").ProjectSummary[]} projects
 * @param {{
 *   bots?: import("./src/ipc/types").BotSummary[],
 *   projectId?: string,
 *   onCancel: () => void,
 *   onCreated: (projectId: string, task: Pick<import("./src/ipc/types").TaskSummary, "id">) => Promise<void>,
 * }} options
 */
export function renderTaskComposer(container, projects, { bots = [], projectId, onCancel, onCreated }) {
  const form = element("form", "modal-form");
  form.id = "task-composer";
  form.append(element("h2", "", "New Task"));

  const project = element("select", "text-input");
  project.name = "project";
  project.setAttribute("aria-label", "Project");
  for (const row of projects) project.append(new Option(row.title, row.id));
  if (projectId) project.value = projectId;

  const title = element("input", "text-input");
  title.name = "title";
  title.required = true;
  title.placeholder = "Task title";
  title.setAttribute("aria-label", "Task title");

  const description = element("textarea", "text-area");
  description.name = "description";
  description.placeholder = "Completion criteria (optional)";
  description.setAttribute("aria-label", "Completion criteria");

  form.append(project, title, description);
  if (bots.length) {
    const strip = element("fieldset", "member-strip");
    strip.append(element("legend", "field-label", "Assignees (optional)"));
    for (const bot of bots) {
      const box = Object.assign(document.createElement("input"), { type: "checkbox", name: "assign", value: bot.id });
      const label = element("label", "member-pill");
      label.append(box, document.createTextNode(`@${bot.name}`));
      strip.append(label);
    }
    form.append(strip);
  }

  const feedback = element("p", "error");
  feedback.setAttribute("role", "status");
  const actions = element("div", "inline-form");
  const create = element("button", "primary", "Create Task");
  const handoff = element("button", "secondary", "Create and hand off");
  handoff.hidden = !bots.length;
  handoff.disabled = true;
  form.addEventListener("change", () => {
    handoff.disabled = form.querySelectorAll('input[name="assign"]:checked').length !== 1;
  });
  const cancel = element("button", "secondary", "Cancel");
  cancel.type = "button";
  cancel.addEventListener("click", onCancel);
  actions.append(create, handoff, cancel);
  form.append(feedback, actions);

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const handingOff = event.submitter === handoff;
    create.disabled = true;
    handoff.disabled = true;
    const owner = project.value;
    const assignBots = [...new FormData(form).getAll("assign")];
    try {
      const created = await transport.taskCreate({
        project: owner,
        title: title.value.trim(),
        description: description.value.trim(),
        assignBots: assignBots.length ? assignBots : undefined,
        handoff: handingOff || undefined,
      });
      await onCreated(owner, created);
    } catch (error) {
      feedback.textContent = String(error?.message || error);
    } finally {
      create.disabled = false;
      handoff.disabled = form.querySelectorAll('input[name="assign"]:checked').length !== 1;
    }
  });
  container.replaceChildren(form);
  title.focus();
}
