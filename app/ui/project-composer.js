// Decoupled Project creation modal: pure Task workspace without Bot rosters.
import { transport } from "./src/ipc/transport.ts";
import { element } from "./ui.js";

export function renderProjectComposer(container, _snapshot, { onCancel, onCreated }) {
  const form = element("form", "modal-form");
  form.id = "project-composer";
  form.append(element("h2", "", "New Project"));

  const title = element("input", "text-input");
  title.name = "title";
  title.required = true;
  title.placeholder = "Project title";
  title.setAttribute("aria-label", "Project title");

  const feedback = element("p", "error");
  feedback.setAttribute("role", "status");
  const submit = element("button", "primary", "Create Project");
  const cancel = element("button", "secondary", "Cancel");
  cancel.type = "button";
  cancel.addEventListener("click", onCancel);
  const actions = element("div", "inline-form");
  actions.append(submit, cancel);

  form.append(title, feedback, actions);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const clean = title.value.trim();
    if (!clean) { feedback.textContent = "Project title is required."; return; }
    submit.disabled = true;
    try {
      const project = await transport.projectCreate({ title: clean });
      await onCreated(project.id);
    } catch (error) {
      feedback.textContent = String(error?.message || error);
    } finally {
      submit.disabled = false;
    }
  });
  container.replaceChildren(form);
  title.focus();
}
