// "+ New Bot" creation modal, prefilled from locally detected Agents.
import { transport } from "./transport.js";
import { element, formatCommandArgv, parseCommandArgv } from "./ui.js";

export async function renderBotOnboarding(container, { onCreated, onCancel }) {
  let agents = [];
  try {
    const res = await transport.agents();
    agents = res?.agents || [];
  } catch {
    agents = [];
  }

  const card = element("div", "panel-box onboarding-card");
  card.append(element("h1", "room-title", "Create a Bot"), element("p", "muted", "Pick the Agent this Bot runs."));

  const presets = element("div", "preset-grid");
  const selection = element("p", "onboarding-selection");
  const nameInput = Object.assign(document.createElement("input"), {
    className: "text-input", name: "bot_name", required: true,
    autocomplete: "off", spellcheck: false, placeholder: "e.g. builder",
  });
  const cmdInput = Object.assign(document.createElement("textarea"), {
    className: "text-area mono-input", name: "launch_command", required: true,
    autocomplete: "off", spellcheck: false, placeholder: "e.g. pi --model fast",
  });
  const soulInput = Object.assign(document.createElement("textarea"), {
    className: "text-area", name: "bot_soul", rows: 3,
    placeholder: "Describe this Bot's role and standing rules (SOUL.md)…",
  });
  const errEl = element("p", "error");
  errEl.setAttribute("role", "alert");
  errEl.hidden = true;

  let selectedId = null;
  const selectAgent = (agent) => {
    selectedId = agent.id;
    nameInput.value = agent.id;
    cmdInput.value = formatCommandArgv(agent.command || [agent.id]);
    soulInput.value = `# ${agent.id}\n\nGeneral-purpose collaborator powered by ${agent.name}.`;
    selection.textContent = `${agent.name} · ${formatCommandArgv(agent.command || [agent.id])}`;
    for (const btn of presets.children) {
      btn.setAttribute("aria-pressed", String(btn.dataset.agentId === selectedId));
    }
  };

  for (const agent of agents) {
    const btn = element("button", "preset-card");
    btn.type = "button";
    btn.dataset.agentId = agent.id;
    const meta = element("span", "preset-card-meta");
    const dot = element("span", agent.installed ? "status-dot delivered" : "status-dot");
    const label = agent.installed
      ? (agent.detectedModel ? `Ready · ${agent.detectedModel}` : "Installed")
      : "Not found";
    meta.append(dot, document.createTextNode(label));
    btn.append(element("span", "preset-card-title", agent.name), meta);
    btn.addEventListener("click", () => selectAgent(agent));
    presets.append(btn);
  }
  const preferred = agents.find((a) => a.installed && a.configured) || agents.find((a) => a.installed) || agents[0];
  if (preferred) selectAgent(preferred);

  const advanced = element("details", "onboarding-advanced");
  advanced.open = !agents.some((a) => a.installed);
  advanced.append(element("summary", "", "Advanced"));
  advanced.append(field("Display name", nameInput), field("Launch command", cmdInput), field("Standing instructions (SOUL.md)", soulInput));

  const form = document.createElement("form");
  form.autocomplete = "off";
  form.append(presets, selection, advanced, errEl);
  const actions = element("div", "inline-form onboarding-actions");
  const submit = element("button", "primary", "Create Bot");
  submit.type = "submit";
  actions.append(submit);
  if (onCancel) {
    const cancel = element("button", "secondary", "Cancel");
    cancel.type = "button";
    cancel.addEventListener("click", onCancel);
    actions.append(cancel);
  }
  form.append(actions);

  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    errEl.hidden = true;
    submit.disabled = true;
    const label = submit.textContent;
    submit.textContent = "Creating…";
    try {
      const command = parseCommandArgv(cmdInput.value);
      const createdBot = await transport.botCreate({
        name: nameInput.value.trim() || selectedId,
        command,
        soul: soulInput.value.trim() || null,
      });
      await onCreated?.(createdBot);
    } catch (err) {
      errEl.textContent = String(err?.message || err);
      errEl.hidden = false;
    } finally {
      submit.disabled = false;
      submit.textContent = label;
    }
  });

  card.append(form);
  const scroll = element("div", "view-scroll");
  scroll.append(card);
  container.replaceChildren(scroll);
  if (advanced.open) nameInput.focus();
}

function field(title, control) {
  const wrap = document.createElement("label");
  wrap.append(element("span", "field-label", title), control);
  return wrap;
}
