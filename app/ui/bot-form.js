// Shared Agent, Model, Name, Role, and Advanced Command form for creating and editing Bots.
import { element, formatCommandArgv, parseCommandArgv } from "./ui.js";

function binBase(command) {
  const argv = Array.isArray(command) ? command : typeof command === "string" ? command.trim().split(/\s+/) : [];
  const raw = String(argv[0] || "").split(/[\\/]/).pop().replace(/\.exe$/i, "").toLowerCase();
  return raw === "pi-real" ? "pi" : raw;
}

export function stripModelFlag(argv = []) {
  const out = [];
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--model" || arg === "-m") { i += 1; continue; }
    if (arg.startsWith("--model=")) continue;
    out.push(arg);
  }
  return out;
}

export function parseBotCommand(command, agents = []) {
  let argv = [];
  try { argv = Array.isArray(command) ? command : parseCommandArgv(command); } catch { argv = []; }
  const base = binBase(argv);
  const agent = agents.find((a) => a.id === base);
  let model = "";
  for (let i = 1; i < argv.length; i += 1) {
    if ((argv[i] === "--model" || argv[i] === "-m") && argv[i + 1]) { model = argv[i + 1]; break; }
    if (argv[i].startsWith("--model=")) { model = argv[i].slice("--model=".length); break; }
  }
  return { agentId: agent ? agent.id : null, model, argv };
}

export function buildBotCommand(agent, model, fallbackArgv = []) {
  const base = agent?.baseCommand?.length
    ? [...agent.baseCommand]
    : stripModelFlag(agent?.command?.length ? agent.command : fallbackArgv);
  const trimmed = String(model || "").trim();
  if (trimmed) base.push("--model", trimmed);
  return base;
}

export function summarizeBot(bot, agents = []) {
  const parsed = parseBotCommand(bot?.command, agents);
  const agent = agents.find((a) => a.id === parsed.agentId);
  const agentName = agent?.name || binBase(parsed.argv) || "custom";
  return parsed.model ? `${agentName} · ${parsed.model}` : agentName;
}

function field(title, control) {
  const wrap = document.createElement("label");
  wrap.className = "bot-field";
  wrap.append(element("span", "field-label", title), control);
  return wrap;
}

export function renderBotForm({
  mode = "create", bot = null, agents = [], initialSoul = "",
  submitLabel = "Save", onCancel, onSubmit, extraActions = [],
}) {
  const parsed = mode === "edit" && bot ? parseBotCommand(bot.command, agents) : null;
  const preferred = mode === "create"
    ? (agents.find((a) => a.installed && a.configured) || agents.find((a) => a.installed) || agents[0])
    : agents.find((a) => a.id === parsed?.agentId);

  let selectedId = preferred?.id || null;
  let nameTouched = mode === "edit";
  let soulTouched = mode === "edit";
  let cmdCustom = mode === "edit" && !selectedId;

  const form = document.createElement("form");
  form.className = "bot-editor-form";
  form.autocomplete = "off";

  const presets = element("div", "preset-grid");
  const nameInput = Object.assign(document.createElement("input"), {
    className: "text-input", name: "bot_name", required: true,
    autocomplete: "off", spellcheck: false, placeholder: "e.g. builder",
    value: mode === "edit" ? (bot?.name || "") : (preferred?.id || ""),
  });
  const modelSelect = Object.assign(document.createElement("select"), {
    className: "text-input", name: "bot_model",
  });
  modelSelect.setAttribute("aria-label", "Model");
  const customModelInput = Object.assign(document.createElement("input"), {
    className: "text-input", name: "bot_custom_model", hidden: true,
    autocomplete: "off", spellcheck: false, placeholder: "Enter model ID (e.g. gpt-6.2-sol)",
  });
  customModelInput.setAttribute("aria-label", "Custom model");

  const soulInput = Object.assign(document.createElement("textarea"), {
    className: "text-area", name: "bot_soul", rows: 3,
    placeholder: "Role and standing instructions (optional)…",
    value: mode === "edit" ? initialSoul : (preferred ? `# ${preferred.id}\n\nGeneral-purpose collaborator powered by ${preferred.name}.` : ""),
  });
  const cmdInput = Object.assign(document.createElement("textarea"), {
    className: "text-area mono-input", name: "launch_command", required: true, rows: 2,
    autocomplete: "off", spellcheck: false, placeholder: "e.g. pi --model fast",
    value: mode === "edit"
      ? formatCommandArgv(bot?.command || [])
      : formatCommandArgv(buildBotCommand(preferred, preferred?.detectedModel || preferred?.models?.[0] || "")),
  });

  const currentAgent = () => agents.find((a) => a.id === selectedId) || null;
  const activeModelValue = () => (modelSelect.value === "__custom__" ? customModelInput.value.trim() : modelSelect.value);

  const syncCommandFromFields = () => {
    const agent = currentAgent();
    const fallback = parsed?.argv || (selectedId ? [selectedId] : []);
    const nextArgv = buildBotCommand(agent, activeModelValue(), fallback);
    if (nextArgv.length) cmdInput.value = formatCommandArgv(nextArgv);
    cmdCustom = false;
  };

  const populateModels = (agent, chosenModel) => {
    const list = [...(agent?.models || [])];
    if (agent?.detectedModel && !list.includes(agent.detectedModel)) list.unshift(agent.detectedModel);
    modelSelect.replaceChildren();
    for (const model of list) {
      const label = model === agent?.detectedModel ? `${model} (default)` : model;
      modelSelect.append(new Option(label, model));
    }
    modelSelect.append(new Option("Agent default", ""));
    modelSelect.append(new Option("Custom model…", "__custom__"));

    if (chosenModel && list.includes(chosenModel)) {
      modelSelect.value = chosenModel;
      customModelInput.hidden = true;
      customModelInput.value = "";
    } else if (chosenModel) {
      modelSelect.value = "__custom__";
      customModelInput.hidden = false;
      customModelInput.value = chosenModel;
    } else {
      modelSelect.value = list[0] || "";
      customModelInput.hidden = true;
      customModelInput.value = "";
    }
  };

  const selectAgent = (agent, keepCustomModel = null) => {
    selectedId = agent.id;
    for (const btn of presets.children) {
      btn.setAttribute("aria-pressed", String(btn.dataset.agentId === selectedId));
    }
    if (mode === "create" && (!nameTouched || !nameInput.value.trim())) nameInput.value = agent.id;
    if (mode === "create" && !soulTouched) {
      soulInput.value = `# ${agent.id}\n\nGeneral-purpose collaborator powered by ${agent.name}.`;
    }
    const initialModel = keepCustomModel !== null ? keepCustomModel : (agent.detectedModel || agent.models?.[0] || "");
    populateModels(agent, initialModel);
    if (keepCustomModel === null) syncCommandFromFields();
  };

  for (const agent of agents) {
    const btn = element("button", "preset-card");
    btn.type = "button";
    btn.dataset.agentId = agent.id;
    btn.setAttribute("aria-pressed", String(agent.id === selectedId));
    const meta = element("span", "preset-card-meta");
    meta.append(
      element("span", agent.installed ? "status-dot delivered" : "status-dot"),
      document.createTextNode(agent.installed ? "Installed" : "Not found"),
    );
    btn.append(element("span", "preset-card-title", agent.name), meta);
    btn.addEventListener("click", () => selectAgent(agent, null));
    presets.append(btn);
  }

  if (preferred) {
    populateModels(preferred, mode === "edit" ? (parsed?.model || "") : (preferred.detectedModel || preferred.models?.[0] || ""));
  } else {
    populateModels(null, parsed?.model || "");
  }

  nameInput.addEventListener("input", () => { nameTouched = true; });
  soulInput.addEventListener("input", () => { soulTouched = true; });
  modelSelect.addEventListener("change", () => {
    const custom = modelSelect.value === "__custom__";
    customModelInput.hidden = !custom;
    if (custom) customModelInput.focus();
    else syncCommandFromFields();
  });
  customModelInput.addEventListener("input", syncCommandFromFields);
  cmdInput.addEventListener("input", () => { cmdCustom = true; });

  const fieldsRow = element("div", "bot-fields-grid");
  const modelWrap = element("div", "model-wrap");
  modelWrap.append(modelSelect, customModelInput);
  fieldsRow.append(field("Display name", nameInput), field("Model", modelWrap));

  const advanced = element("details", "onboarding-advanced");
  advanced.open = cmdCustom || (mode === "create" && !agents.some((a) => a.installed));
  advanced.append(element("summary", "", "Advanced"), field("Launch command", cmdInput));

  const errEl = element("p", "error");
  errEl.setAttribute("role", "alert");
  errEl.hidden = true;

  const submit = element("button", "primary", submitLabel);
  submit.type = "submit";
  const actions = element("div", "inline-form onboarding-actions");
  actions.append(submit, ...extraActions);
  if (onCancel) {
    const cancel = element("button", "secondary", "Cancel");
    cancel.type = "button";
    cancel.addEventListener("click", onCancel);
    actions.append(cancel);
  }

  if (agents.length) form.append(presets);
  form.append(fieldsRow, field("Role & instructions", soulInput), advanced, errEl, actions);

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    errEl.hidden = true;
    submit.disabled = true;
    const prevLabel = submit.textContent;
    submit.textContent = mode === "create" ? "Creating…" : "Saving…";
    try {
      const command = parseCommandArgv(cmdInput.value);
      const result = await onSubmit({
        name: nameInput.value.trim() || selectedId,
        command,
        soul: soulInput.value.trim(),
      });
      if (typeof result === "string" && result) {
        errEl.className = "muted";
        errEl.textContent = result;
        errEl.hidden = false;
      }
    } catch (error) {
      errEl.className = "error";
      errEl.textContent = String(error?.message || error);
      errEl.hidden = false;
    } finally {
      submit.disabled = false;
      submit.textContent = prevLabel;
    }
  });

  return { form, focusTarget: advanced.open ? nameInput : modelSelect };
}
