// Project creation with an explicit member roster.
import { transport } from "./transport.js";
import { element } from "./ui.js";

export function renderProjectComposer(container, snapshot, { onCancel, onCreated, onNeedBot }) {
  const form = element("form", "modal-form");
  form.id = "project-composer";
  form.append(element("h2", "", "New Project"));

  if (!snapshot?.bots?.length) {
    form.append(element("p", "muted", "Create a Bot first to start a Project."));
    const createBot = element("button", "primary", "New Bot");
    createBot.type = "button";
    createBot.addEventListener("click", () => onNeedBot?.());
    const cancel = element("button", "secondary", "Cancel");
    cancel.type = "button";
    cancel.addEventListener("click", onCancel);
    const actions = element("div", "inline-form");
    actions.append(createBot, cancel);
    form.append(actions);
    container.replaceChildren(form);
    createBot.focus();
    return;
  }

  const title = element("input", "text-input");
  title.name = "title";
  title.required = true;
  title.placeholder = "Project title";
  title.setAttribute("aria-label", "Project title");
  const members = element("fieldset", "member-strip");
  members.append(element("legend", "field-label", "Member Bots"));
  for (const [index, bot] of snapshot.bots.entries()) {
    const box = element("input");
    box.type = "checkbox";
    box.name = "bot";
    box.value = bot.id;
    box.checked = index === 0;
    const label = element("label", "member-pill");
    label.append(box, document.createTextNode(`@${bot.name}`));
    members.append(label);
  }
  const feedback = element("p", "error");
  feedback.setAttribute("role", "status");
  const submit = element("button", "primary", "Create Project");
  const cancel = element("button", "secondary", "Cancel");
  cancel.type = "button";
  cancel.addEventListener("click", onCancel);
  const actions = element("div", "inline-form");
  actions.append(submit, cancel);
  form.append(title, members, feedback, actions);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const bots = new FormData(form).getAll("bot");
    if (!bots.length) { feedback.textContent = "Choose at least one Bot."; return; }
    submit.disabled = true;
    try {
      const project = await transport.projectCreate({ title: title.value.trim(), bots });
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
