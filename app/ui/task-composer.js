// Quiet Task creation inside a Project.
import { transport } from "./transport.js";
import { element } from "./ui.js";

export function renderTaskComposer(container, projects, { projectId, onCancel, onCreated }) {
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
  description.placeholder = "Description (optional)";
  description.setAttribute("aria-label", "Description");
  const feedback = element("p", "error");
  feedback.setAttribute("role", "status");
  const actions = element("div", "inline-form");
  const create = element("button", "primary", "Create Task");
  const cancel = element("button", "secondary", "Cancel");
  cancel.type = "button";
  cancel.addEventListener("click", onCancel);
  actions.append(create, cancel);
  form.append(project, title, description, feedback, actions);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    create.disabled = true;
    const owner = project.value;
    try {
      const created = await transport.taskCreate({ project: owner, title: title.value.trim(), description: description.value.trim() });
      await onCreated(owner, created);
    } catch (error) {
      feedback.textContent = String(error?.message || error);
    } finally {
      create.disabled = false;
    }
  });
  container.replaceChildren(form);
  title.focus();
}
