// First-run Bot onboarding and "+ Bot" creation view, prefilled from available_agents.
import { transport } from "./transport.js";
import { element } from "./ui.js";

export async function renderBotOnboarding(container, { cancelable = false, onCreated, onCancel }) {
  let agents = [];
  try {
    const res = await transport.availableAgents();
    agents = res?.agents || [];
  } catch {
    agents = [];
  }

  const card = element("div", "gate-card");
  card.append(
    element("h1", "", cancelable ? "Create a Bot" : "Set up your team of Bots"),
    element("p", "muted", "Choose an Agent preset or edit the full command argv verbatim. Nothing is saved until you confirm."),
  );

  const presets = element("div", "preset-row");
  const nameInput = Object.assign(document.createElement("input"), { className: "text-input", placeholder: "e.g. Builder" });
  const cmdInput = Object.assign(document.createElement("textarea"), { className: "text-area", placeholder: "One argument per line or JSON array, e.g. pi" });
  const soulInput = Object.assign(document.createElement("textarea"), { className: "text-area", placeholder: "Standing instructions (SOUL.md)" });
  const errEl = element("p", "error");
  errEl.hidden = true;

  let selectedId = null;
  const selectAgent = (agent) => {
    selectedId = agent.id;
    nameInput.value = agent.id;
    cmdInput.value = JSON.stringify(agent.command || [agent.id]);
    soulInput.value = `# ${agent.id}\n\nGeneral-purpose collaborator powered by ${agent.name}.`;
    for (const btn of presets.children) {
      btn.setAttribute("aria-pressed", String(btn.dataset.agentId === selectedId));
    }
  };

  for (const agent of agents) {
    const chip = element("button", "preset-chip", `${agent.name}${agent.installed ? "" : " (not found)"}`);
    chip.type = "button";
    chip.dataset.agentId = agent.id;
    chip.addEventListener("click", () => selectAgent(agent));
    presets.append(chip);
  }
  const preferred = agents.find((a) => a.installed && a.configured) || agents.find((a) => a.installed) || agents[0];
  if (preferred) selectAgent(preferred);

  const form = document.createElement("form");
  form.append(
    presets,
    label("Display name", nameInput),
    label("Launch command argv (JSON array or whitespace-separated)", cmdInput),
    label("SOUL.md standing instructions", soulInput),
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
    }
  });

  card.append(form);
  container.replaceChildren(card);
}

export function parseCommandArgv(raw) {
  const trimmed = String(raw || "").trim();
  if (!trimmed) throw new Error("Command cannot be empty");
  if (trimmed.startsWith("[")) {
    const parsed = JSON.parse(trimmed);
    if (!Array.isArray(parsed) || !parsed.length || parsed.some((x) => typeof x !== "string" || !x)) {
      throw new Error("Command JSON must be a non-empty array of strings");
    }
    return parsed;
  }
  return trimmed.split(/\s+/).filter(Boolean);
}

function label(text, control) {
  const wrap = document.createElement("label");
  wrap.append(element("span", "field-label", text), control);
  return wrap;
}
