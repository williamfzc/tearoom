// First-run Bot onboarding and "+ New Bot" creation view, prefilled from available_agents.
import { transport } from "./transport.js";
import { element, formatCommandArgv, parseCommandArgv } from "./ui.js";

export async function renderBotOnboarding(container, { cancelable = false, onCreated, onCancel }) {
  let agents = [];
  try {
    const res = await transport.availableAgents();
    agents = res?.agents || [];
  } catch {
    agents = [];
  }

  const card = element("div", cancelable ? "panel-box" : "gate-card");
  if (cancelable) {
    card.style.margin = "24px auto";
    card.style.width = "min(100%, 620px)";
  }
  const heading = element("h1", cancelable ? "room-title" : "hero-title", cancelable ? "Create a Bot" : "Set up your team of Bots");
  const subtitle = element(
    "p",
    "muted",
    "Bots are long-lived collaborators that share work across Projects and Tasks. Choose a detected Agent preset or customize the launch command.",
  );
  card.append(heading, subtitle);

  const presets = element("div", "preset-grid");
  const nameInput = Object.assign(document.createElement("input"), {
    className: "text-input",
    name: "bot_name",
    autocomplete: "off",
    spellcheck: false,
    placeholder: "e.g. builder",
  });
  const cmdInput = Object.assign(document.createElement("textarea"), {
    className: "text-area mono-input",
    name: "launch_command",
    autocomplete: "off",
    spellcheck: false,
    placeholder: "e.g. pi --model fast",
  });
  const soulInput = Object.assign(document.createElement("textarea"), {
    className: "text-area",
    name: "bot_soul",
    rows: 3,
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

  const form = document.createElement("form");
  form.autocomplete = "off";
  form.append(
    presets,
    field("Display name", nameInput, "Editable anytime without breaking Room history."),
    field("Launch command", cmdInput, "Executed verbatim inside bots/<id>/. Accepts shell flags or a JSON argv array."),
    field("Standing instructions (SOUL.md)", soulInput, "The first paragraph is shown as this Bot's purpose across Rooms."),
    errEl,
  );

  const actions = element("div", "inline-form");
  const submit = element("button", "primary", "Create Bot");
  submit.type = "submit";
  actions.append(submit);
  if (cancelable && onCancel) {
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
    submit.textContent = "Creating…";
    try {
      const command = parseCommandArgv(cmdInput.value);
      const bot = await transport.botCreate({
        name: nameInput.value.trim(),
        command,
        soul: soulInput.value.trim() || null,
      });
      await onCreated?.(bot);
    } catch (err) {
      errEl.textContent = String(err?.message || err);
      errEl.hidden = false;
    } finally {
      submit.disabled = false;
      submit.textContent = "Create Bot";
    }
  });

  card.append(form);
  if (cancelable) {
    const scroll = element("div", "view-scroll");
    scroll.append(card);
    container.replaceChildren(scroll);
  } else {
    container.replaceChildren(card);
  }
  nameInput.focus();
}

function field(title, control, help) {
  const wrap = document.createElement("label");
  wrap.append(element("span", "field-label", title), control);
  if (help) wrap.append(element("p", "helper-text", help));
  return wrap;
}
