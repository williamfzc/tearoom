// Bot management: the reusable helpers a project keeps, listed and created in
// one dialog. The rail opens it on its own; room-create.js opens it above the
// participant editor and refreshes its options when it closes.

import { element } from "./ui.js";

export function initBotSetup(transport, state, { changed }) {
  if (!transport.capabilities.create) return null;

  const get = (id) => document.getElementById(id);
  const dialog = get("bot-setup");
  const form = get("bot-setup-form");
  const controls = get("bot-setup-controls");
  const list = get("bot-setup-list");
  const projectRow = get("bot-setup-project");
  const setup = get("bot-setup-new");
  const note = get("bot-setup-note");
  const error = get("bot-setup-error");
  const field = (name) => form.elements.namedItem(name);
  const location = field("workspace");
  const summary = setup.querySelector("summary");
  const toolRow = field("agent").closest("label");
  const submitBtn = field("addRole");
  // The select options come from the open-time snapshot; the saved Bot list
  // always reads the live store, so concurrent refreshes cannot go stale.
  let workspaces = [];
  let editingRole = null;

  const workspace = () => state.workspaces.find(({ root }) => root === location.value);

  function feedback(node, message = "") {
    node.textContent = message;
    node.hidden = !message;
  }

  function setCreateMode() {
    editingRole = null;
    summary.textContent = "New Bot";
    field("roleName").value = "";
    field("roleName").readOnly = false;
    field("model").value = "";
    field("model").placeholder = "Agent default";
    field("instructions").value = "";
    if (toolRow) toolRow.hidden = false;
    submitBtn.textContent = "Save Bot";
  }

  function startEdit(role) {
    editingRole = role.name;
    feedback(error);
    feedback(note);
    summary.textContent = `Edit ${role.name}`;
    field("roleName").value = role.name;
    field("roleName").readOnly = true;
    field("model").value = role.model || "";
    field("model").placeholder = role.detectedModel ? `Agent default (${role.detectedModel})` : "Agent default";
    field("instructions").value = role.instructions || "";
    if (toolRow) toolRow.hidden = true;
    submitBtn.textContent = "Save changes";
    setup.hidden = false;
    setup.open = true;
    field("instructions").focus();
  }

  async function run(action) {
    if (controls.disabled) return;
    controls.disabled = true;
    feedback(error);
    feedback(note);
    try {
      return await action();
    } catch (failure) {
      feedback(error, String(failure));
    } finally {
      controls.disabled = false;
    }
  }

  function renderList() {
    const project = workspace();
    const roles = project?.roleOptions ?? [];
    const rows = roles.map((role) => {
      const { name, agentType, description, model, detectedModel, configured } = role;
      const row = element("div", "chat-role-option");
      const label = element("span", "chat-role-label", name);
      if (agentType) label.append(" ", element("small", "chat-role-agent", agentType));
      if (configured !== undefined) {
        label.append(" ", element("small", configured ? "bot-ready-tag" : "bot-ready-tag unconfigured", configured ? "Ready" : "Not configured"));
      }
      const modelLabel = model || (detectedModel ? `Default: ${detectedModel}` : "");
      if (modelLabel) label.append(" ", element("small", "chat-role-model", modelLabel));
      if (description && description !== name) label.append(element("small", "chat-role-description", description));
      const edit = element("button", "chat-setup-secondary bot-edit-btn", "Edit");
      edit.type = "button";
      edit.setAttribute("aria-label", `Edit ${name}`);
      edit.addEventListener("click", () => startEdit(role));
      row.append(label, edit);
      return row;
    });
    list.replaceChildren(...rows);
    list.hidden = !roles.length;
    setup.hidden = !project;
    setup.open = Boolean(project) && (!roles.length || Boolean(editingRole));
  }

  function renderWorkspaces(preferred) {
    location.replaceChildren(new Option("Select a project", ""),
      ...workspaces.map(({ root, name }) => new Option(name || root, root)));
    location.value = preferred || workspaces[0]?.root || "";
    projectRow.hidden = workspace()?.root === state.taskWorkspace?.root && workspaces.length === 1;
    renderList();
  }

  async function loadAgents() {
    const select = field("agent");
    select.replaceChildren(new Option("Looking for tools…", ""));
    try {
      const agents = await transport.availableAgents();
      if (!dialog.open) return;
      select.replaceChildren(...agents.map(({ id, name, detectedModel }) => new Option(
        detectedModel ? `${name} (${detectedModel})` : name, id,
      )));
      if (!agents.length) select.add(new Option("No supported tools found", ""));
    } catch (failure) {
      if (dialog.open) feedback(error, String(failure));
    }
  }

  function open(preferred) {
    workspaces = [...state.workspaces];
    form.reset();
    setCreateMode();
    feedback(error);
    feedback(note);
    renderWorkspaces(preferred ?? state.taskWorkspace?.root ?? state.selected?.root);
    if (!dialog.open) dialog.showModal();
    (workspace() ? (setup.open ? field("roleName") : summary) : field("folder"))?.focus();
    loadAgents();
  }

  async function saveBot() {
    if (controls.disabled) return;
    const project = workspace();
    if (editingRole) {
      const result = await run(() => transport.updateProjectRole({
        root: project.root,
        name: editingRole,
        instructions: field("instructions").value.trim(),
        model: field("model").value.trim(),
      }));
      if (!result) return;
      project.roleOptions = result.roleOptions;
      setCreateMode();
      renderList();
      feedback(note, result.warning || `${result.role.name} updated.`);
      changed();
      return;
    }
    const name = field("roleName").value.trim();
    const agent = field("agent").value;
    if (!project || !name || !agent) {
      feedback(error, "Enter a name and choose a tool for this Bot.");
      return;
    }
    // The model rides along only when set; the CLI keeps its own default otherwise.
    const request = { root: project.root, name, agent, instructions: field("instructions").value.trim() };
    const model = field("model").value.trim();
    if (model) request.model = model;
    const result = await run(() => transport.saveProjectRole(request));
    if (!result) return;
    project.roleOptions = result.roleOptions;
    if (result.name) project.name = result.name;
    setCreateMode();
    renderList();
    feedback(note, result.warning || `${result.role.name} saved.`);
    summary.focus();
    changed();
  }

  location.addEventListener("change", () => {
    setCreateMode();
    feedback(error);
    feedback(note);
    renderList();
  });
  summary.addEventListener("click", () => {
    if (editingRole) {
      setCreateMode();
      renderList();
    }
  });
  field("folder").addEventListener("click", async () => {
    const picked = await run(() => transport.pickWorkspace(true));
    if (!picked?.root || picked.root === location.value) return;
    if (!workspaces.some(({ root }) => root === picked.root)) workspaces.push(picked);
    renderWorkspaces(picked.root);
    if (setup.open) field("roleName").focus();
  });
  submitBtn.addEventListener("click", saveBot);
  field("done").addEventListener("click", () => dialog.close());
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (setup.open && !controls.disabled) await saveBot();
  });
  dialog.addEventListener("cancel", (event) => {
    if (controls.disabled) event.preventDefault();
  });

  // Rail footer and gate entry. Desktop only: the phone has no Bot setup.
  for (const id of ["rail-bots", "gate-bots"]) {
    const button = get(id);
    if (!button) continue;
    button.hidden = transport.kind !== "desktop";
    button.addEventListener("click", () => open());
  }

  return {
    open,
    // The participant editor refreshes its options when this dialog closes.
    onClosed(callback) {
      dialog.addEventListener("close", () => callback());
    },
  };
}
