// "+ New Bot" creation modal with Agent preset, Model picker, Name, and Role.
import { renderBotForm } from "./bot-form.js";
import { transport } from "./transport.js";
import { element } from "./ui.js";

export async function renderBotOnboarding(container, { onCreated, onCancel }) {
  let agents = [];
  try {
    const res = await transport.agents();
    agents = res?.agents || [];
  } catch {
    agents = [];
  }

  const card = element("div", "panel-box onboarding-card");
  card.append(
    element("h1", "room-title", "Create a Bot"),
    element("p", "muted", "Choose an Agent and model."),
  );

  const { form } = renderBotForm({
    mode: "create",
    agents,
    submitLabel: "Create Bot",
    onCancel,
    onSubmit: async ({ name, command, soul }) => {
      const createdBot = await transport.botCreate({ name, command, soul: soul || null });
      await onCreated?.(createdBot);
    },
  });

  card.append(form);
  const scroll = element("div", "view-scroll");
  scroll.append(card);
  container.replaceChildren(scroll);
}
