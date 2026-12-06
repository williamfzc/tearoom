// Empty workspace entry and first Bot creation modal.
import { renderBotForm } from "./bot-form.js";
import { transport } from "./transport.js";
import { element } from "./ui.js";

export function renderEmptyHome(openCreate) {
  const page = element("section", "f6-canvas home-empty");
  const btn = (label, cls, kind) => Object.assign(element("button", cls, label), { type: "button", onclick: () => openCreate(kind) });
  const actions = element("div", "inline-form");
  actions.append(btn("New Project", "primary", "project"), btn("New Bot", "secondary", "bot"));
  page.append(
    element("h1", "room-title", "Tearoom"),
    element("p", "muted", "Create a Project for Tasks or a Bot to start directing work."),
    actions,
  );
  return page;
}

export async function renderBotOnboarding(container, { onCreated, onCancel }) {
  const card = element("div", "panel-box onboarding-card");
  const loading = element("p", "muted", "Finding local Agents…");
  loading.setAttribute("role", "status");
  card.append(element("h1", "room-title", "Create a Bot"), loading);
  const scroll = element("div", "view-scroll");
  scroll.append(card);
  container.replaceChildren(scroll);

  let agents = [];
  try {
    const res = await transport.agents();
    agents = res?.agents || [];
  } catch {
    agents = [];
  }
  if (!card.isConnected) return;

  const { form, focusTarget } = renderBotForm({
    mode: "create",
    agents,
    submitLabel: "Create Bot",
    onCancel,
    onSubmit: async ({ name, command, soul }) => {
      const createdBot = await transport.botCreate({ name, command, soul: soul || null });
      await onCreated?.(createdBot);
    },
  });

  loading.replaceWith(form);
  focusTarget.focus();
}
