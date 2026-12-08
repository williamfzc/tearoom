// Workspace-wide appearance, Worker access policy, and Store location.
import { appearancePreference, setAppearance } from "./appearance.js";
import { element } from "./ui.js";
import { transport } from "./transport.js";
import { runtimeRecoverySection } from "./runtime-recovery.js";

const DEFAULT_POLICY = {
  defaultAgent: "pi",
  allowCustomCommand: false,
  agents: { pi: { allowed: true, model: null } },
};

function workerPolicySection(initialAgents, policy, onSave) {
  const section = element("section", "settings-worker-policy");
  const heading = element("h2", "settings-section-title", "Workers / Agents");
  const description = element(
    "p",
    "helper-text",
    "Runtimes Bots and Wakes may use. Interactive Bot choices are unaffected; an empty model keeps the Agent default.",
  );
  const draft = structuredClone(policy || DEFAULT_POLICY);
  draft.agents ||= {};
  let catalog = [...(initialAgents || [])];
  let scanning = false;
  const checked = new Set();

  const rowsHost = element("div", "settings-worker-rows");
  const picker = element("details", "menu worker-add");
  const addSummary = element("summary", "", "+ Add Agent");
  addSummary.setAttribute("aria-label", "Add Agents allowed for Workers");
  const addPanel = element("div", "menu-panel worker-add-panel");
  picker.append(addSummary, addPanel);

  const agentById = (id) => catalog.find((agent) => agent.id === id);
  const detected = () => catalog.filter((agent) =>
    agent.kind !== "template" && (agent.installed || agent.configured));
  const allowedIds = () => Object.entries(draft.agents)
    .filter(([, rule]) => rule?.allowed)
    .map(([id]) => id);

  function renderRows() {
    rowsHost.replaceChildren();
    const ids = allowedIds();
    if (!ids.length) {
      rowsHost.append(element("p", "helper-text settings-worker-empty", "No Agents are allowed for Workers."));
      return;
    }
    ids.forEach((id, index) => {
      const agent = agentById(id);
      const rule = draft.agents[id];
      const row = element("div", "settings-row settings-worker-row");
      row.dataset.agentId = id;
      const identity = element("span", "settings-worker-identity");
      identity.append(
        element("span", "settings-label", agent?.name || id),
        element("code", "settings-worker-id", id),
      );
      const controls = element("span", "settings-worker-controls");
      const model = Object.assign(document.createElement("input"), {
        type: "text", value: rule.model || "", placeholder: "Default model",
      });
      model.setAttribute("list", `worker-models-${index}`);
      model.name = `worker_model_${id}`;
      model.className = "text-input mono";
      model.setAttribute("aria-label", `Worker model for ${agent?.name || id}`);
      const choices = document.createElement("datalist");
      choices.id = `worker-models-${index}`;
      for (const value of agent?.models || []) choices.append(new Option(value, value));
      const remove = element("button", "secondary worker-remove", "Remove");
      remove.type = "button";
      remove.setAttribute("aria-label", `Remove ${agent?.name || id} from Worker Agents`);
      remove.addEventListener("click", () => {
        rule.allowed = false;
        renderRows();
        renderPicker();
      });
      controls.append(model, choices, remove);
      row.append(identity, controls);
      rowsHost.append(row);
    });
  }

  function renderPicker() {
    addPanel.replaceChildren();
    const status = element("p", "helper-text worker-scan-status", scanning ? "Scanning local Agents…" : "Select detected Agents to allow for Workers.");
    status.setAttribute("role", "status");
    addPanel.append(status);
    const candidates = detected().filter((agent) => !draft.agents[agent.id]?.allowed);
    for (const agent of candidates) {
      const label = element("label", "worker-agent-option");
      const checkbox = Object.assign(document.createElement("input"), {
        type: "checkbox", checked: checked.has(agent.id),
      });
      checkbox.name = `worker_add_${agent.id}`;
      checkbox.addEventListener("change", () => {
        if (checkbox.checked) checked.add(agent.id);
        else checked.delete(agent.id);
        addSelected.disabled = !checked.size;
      });
      label.append(checkbox, element("span", "", agent.name || agent.id));
      addPanel.append(label);
    }
    if (!scanning && !candidates.length) {
      addPanel.append(element("p", "helper-text", "Every detected Agent is already allowed."));
    }
    const addSelected = element("button", "primary worker-add-selected", "Add selected");
    addSelected.type = "button";
    addSelected.disabled = !checked.size;
    addSelected.addEventListener("click", () => {
      for (const id of checked) draft.agents[id] = { allowed: true, model: null };
      checked.clear();
      picker.open = false;
      renderRows();
      renderPicker();
    });
    addPanel.append(addSelected);
  }

  async function scan() {
    scanning = true;
    renderPicker();
    try {
      const result = await transport.agents();
      catalog = result?.agents || catalog;
    } catch {
      // Keep the discovery already supplied by the app shell.
    } finally {
      scanning = false;
      if (section.isConnected) renderPicker();
    }
  }

  const toolbar = element("div", "settings-worker-toolbar");
  toolbar.append(element("span", "helper-text", "Allowed Agents"), picker);
  const custom = Object.assign(document.createElement("input"), {
    type: "checkbox", checked: Boolean(draft.allowCustomCommand),
  });
  custom.name = "worker_allow_custom_command";
  const customLabel = element("label", "settings-custom-command");
  customLabel.append(custom, document.createTextNode("Allow arbitrary custom Worker commands (unsafe; wrappers can bypass Agent rules)"));

  const feedback = element("p", "helper-text settings-feedback");
  feedback.setAttribute("role", "status");
  const save = element("button", "primary", "Save Worker access");
  save.type = "button";
  save.addEventListener("click", async () => {
    save.disabled = true;
    feedback.textContent = "";
    try {
      for (const row of rowsHost.querySelectorAll(".settings-worker-row")) {
        const id = row.dataset.agentId;
        const model = row.querySelector("input[name^='worker_model_']").value.trim();
        draft.agents[id] = { allowed: true, model: model || null };
      }
      draft.allowCustomCommand = custom.checked;
      const result = await (onSave || ((policy) => transport.workerPolicyUpdate({ policy })))(draft);
      if (result?.policy) Object.assign(draft, result.policy);
      feedback.textContent = "Worker access saved.";
      renderRows();
      renderPicker();
    } catch (error) {
      feedback.textContent = String(error?.message || error);
    } finally {
      save.disabled = false;
    }
  });

  section.append(heading, description, toolbar, rowsHost, customLabel, save, feedback);
  renderRows();
  renderPicker();
  void scan();
  return section;
}

export function renderWorkspaceSettings(path, { agents = [], policy = DEFAULT_POLICY, onSave, onRecovered } = {}) {
  const page = element("section", "f6-canvas workspace-settings");
  const header = element("header", "f6-head");
  const heading = element("h1", "room-title", "Settings");
  heading.tabIndex = -1;
  header.append(heading);
  page.append(header);

  const appearance = element("label", "settings-row");
  const theme = Object.assign(element("select", "text-input"), { name: "appearance" });
  theme.append(new Option("System", "system"), new Option("Light", "light"), new Option("Dark", "dark"));
  theme.value = appearancePreference();
  const feedback = element("p", "helper-text settings-feedback");
  feedback.setAttribute("role", "status");
  theme.addEventListener("change", () => {
    feedback.textContent = setAppearance(theme.value) ? "" : "Appearance changed for this session.";
  });
  appearance.append(element("span", "settings-label", "Appearance"), theme);
  page.append(appearance, feedback);
  page.append(runtimeRecoverySection({ onRecovered }));
  page.append(workerPolicySection(agents, policy, onSave));

  const workspace = element("div", "settings-row settings-workspace");
  const location = Object.assign(document.createElement("input"), {
    className: "text-input mono", id: "workspace-path", name: "workspace_path", type: "text", value: path, readOnly: true,
  });
  const label = Object.assign(element("label", "settings-label", "Workspace location"), { htmlFor: location.id });
  const copy = Object.assign(element("button", "secondary", "Copy path"), { type: "button" });
  const copyFeedback = element("p", "helper-text settings-feedback");
  copyFeedback.setAttribute("role", "status");
  copy.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(location.value);
      copyFeedback.textContent = "Path copied.";
    } catch {
      location.focus();
      location.select();
      copyFeedback.textContent = "Path selected. Copy it with your keyboard.";
    }
  });
  const controls = element("div", "settings-path");
  controls.append(location, copy);
  workspace.append(label, controls, copyFeedback);
  page.append(workspace);
  return page;
}
