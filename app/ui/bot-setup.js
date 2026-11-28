// Desktop Role management: purpose, standing instructions, and execution defaults.

import { element } from "./ui.js";

export function initRoleSetup(transport, state, { changed }) {
  if (!transport.capabilities.create) return null;

  const get = (id) => document.getElementById(id);
  const dialog = get("bot-setup");
  const form = get("bot-setup-form");
  const controls = get("bot-setup-controls");
  const list = get("bot-setup-list");
  const empty = get("bot-setup-empty");
  const count = get("bot-setup-count");
  const createTrigger = get("role-create");
  const projectRow = get("bot-setup-project");
  const setup = get("bot-setup-new");
  const note = get("bot-setup-note");
  const error = get("bot-setup-error");
  const field = (name) => form.elements.namedItem(name);
  const location = field("workspace");
  const summary = setup.querySelector("summary");
  const runtimeRow = field("agent").closest("label");
  const submitBtn = field("addRole");
  // The select options come from the open-time snapshot; the saved Role list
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
    summary.textContent = "Role authoring";
    field("roleName").value = "";
    field("roleName").readOnly = false;
    field("model").value = "";
    field("model").placeholder = "Runtime default";
    field("description").value = "";
    field("instructions").value = "";
    if (runtimeRow) runtimeRow.hidden = false;
    submitBtn.textContent = "Save role";
  }

  function startEdit(role) {
    editingRole = role.name;
    feedback(error);
    feedback(note);
    summary.textContent = `Edit ${role.name}`;
    field("roleName").value = role.name;
    field("roleName").readOnly = true;
    field("model").value = role.model || "";
    field("model").placeholder = `${runtimeName(role.agentType) || "Runtime"} default${role.detectedModel ? ` (${role.detectedModel})` : ""}`;
    field("description").value = role.description || "";
    field("instructions").value = role.instructions || "";
    if (runtimeRow) runtimeRow.hidden = true;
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
      const { name, agentType, description, model, detectedModel, home } = role;
      const row = element("article", "chat-role-option role-card");
      const top = element("div", "role-card-top");
      const avatar = element("span", "role-card-avatar", name.slice(0, 2).toUpperCase());
      avatar.setAttribute("aria-hidden", "true");
      const label = element("span", "chat-role-label");
      label.append(element("strong", "role-card-name", name));
      label.append(element("small", "chat-role-purpose", description || "Purpose not set"));
      top.append(avatar, label);
      const actions = element("div", "role-card-actions");
      const edit = element("button", "chat-setup-secondary role-edit-btn", "Edit");
      edit.type = "button";
      edit.setAttribute("aria-label", `Edit ${name}`);
      edit.addEventListener("click", () => startEdit(role));
      actions.append(edit);
      top.append(actions);
      row.append(top);
      const execution = [];
      if (agentType) execution.push(`Runtime: ${runtimeName(agentType)}`);
      const modelLabel = model || detectedModel;
      if (modelLabel) execution.push(`Model: ${modelLabel}`);
      if (execution.length) label.append(element("small", "chat-role-execution", execution.join(" · ")));
      if (home) label.append(element("small", "chat-role-home", `Home: ${home}`));
      return row;
    });
    list.replaceChildren(...rows);
    list.hidden = !project || !roles.length;
    empty.hidden = !project || Boolean(roles.length);
    count.textContent = project ? `${roles.length} ${roles.length === 1 ? "role" : "roles"}` : "";
    setup.hidden = !project;
    setup.open = Boolean(project) && (!roles.length || Boolean(editingRole));
  }

  function runtimeName(id) {
    return { claude: "Claude Code", codex: "Codex", pi: "Pi" }[id] || id;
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
    (workspace() ? (setup.open ? field("roleName") : createTrigger) : field("folder"))?.focus();
    dialog.scrollTop = 0;
    loadAgents();
  }

  function beginCreate() {
    if (!workspace()) {
      field("folder").focus();
      return;
    }
    setCreateMode();
    setup.hidden = false;
    setup.open = true;
    feedback(error);
    feedback(note);
    field("roleName").focus();
  }

  async function saveRole() {
    if (controls.disabled) return;
    const project = workspace();
    if (editingRole) {
      const result = await run(() => transport.updateProjectRole({
        root: project.root,
        name: editingRole,
        description: field("description").value.trim(),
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
      feedback(error, "Enter a role name and choose a runtime.");
      return;
    }
    // The model rides along only when set; the CLI keeps its own default otherwise.
    const request = {
      root: project.root,
      name,
      agent,
      description: field("description").value.trim(),
      instructions: field("instructions").value.trim(),
    };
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
  createTrigger.addEventListener("click", beginCreate);
  field("folder").addEventListener("click", async () => {
    const picked = await run(() => transport.pickWorkspace(true));
    if (!picked?.root || picked.root === location.value) return;
    if (!workspaces.some(({ root }) => root === picked.root)) workspaces.push(picked);
    renderWorkspaces(picked.root);
    if (setup.open) field("roleName").focus();
  });
  submitBtn.addEventListener("click", saveRole);
  field("done").addEventListener("click", () => dialog.close());
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (setup.open && !controls.disabled) await saveRole();
  });
  dialog.addEventListener("cancel", (event) => {
    if (controls.disabled) event.preventDefault();
  });

  const trigger = get("rail-bots");
  trigger.hidden = false;
  trigger.addEventListener("click", () => open());
}
