// Desktop Role management: the library, the authoring view, and the
// execution details a Role runs with.

import { element } from "./ui.js";

export function initRoleSetup(transport, state, { changed }) {
  if (!transport.capabilities.create) return null;

  const get = (id) => document.getElementById(id);
  const dialog = get("bot-setup");
  const form = get("bot-setup-form");
  const controls = get("bot-setup-controls");
  const list = get("bot-setup-list");
  const empty = get("bot-setup-empty");
  const title = get("bot-setup-title");
  const sub = get("bot-setup-sub");
  const createTrigger = get("role-create");
  const projectRow = get("bot-setup-project");
  const editor = get("bot-setup-editor");
  const detail = get("role-editor-detail");
  const runtimeField = get("role-runtime-field");
  const runtimeStatic = get("role-runtime-static");
  const note = get("bot-setup-note");
  const error = get("bot-setup-error");
  const field = (name) => form.elements.namedItem(name);
  const location = field("workspace");
  const doneBtn = form.elements.done;
  const cancelBtn = form.elements.cancelRole;
  const submitBtn = form.elements.addRole;
  // The select options come from the open-time snapshot; the saved Role list
  // always reads the live store, so concurrent refreshes cannot go stale.
  let candidates = [];
  let editingRole = null;
  let view = "library";

  const workspace = () =>
    state.workspaces.find(({ root }) => root === location.value) ??
    candidates.find(({ root }) => root === location.value);

  function feedback(node, message = "") {
    node.textContent = message;
    node.hidden = !message;
  }

  // Views: the library, creating a Role, and editing one — the dialog title
  // and footer name which one is showing so the list never hides the form.
  function setView(next) {
    view = next;
    const authoring = view !== "library";
    projectRow.hidden = authoring;
    list.hidden = authoring;
    empty.hidden = authoring || Boolean((workspace()?.roleOptions ?? []).length);
    editor.hidden = !authoring;
    createTrigger.hidden = authoring;
    doneBtn.hidden = authoring;
    cancelBtn.hidden = !authoring;
    submitBtn.hidden = !authoring;
    if (view === "library") {
      editingRole = null;
      renderList();
      feedback(error);
      feedback(note);
      (workspace() ? createTrigger : field("folder")).focus();
    } else if (view === "create") {
      setCreateMode();
    }
    renderHead();
    dialog.scrollTop = 0;
  }

  function renderHead() {
    const project = workspace();
    title.textContent = view === "edit" ? `Edit @${editingRole}`
      : view === "create" ? "New role"
      : project?.name ? `Roles for ${project.name}` : "Roles";
    sub.textContent = view === "library" ? "Roles you can assign across tasks." : "";
    sub.hidden = view !== "library";
  }

  function setCreateMode() {
    editingRole = null;
    field("roleName").value = "";
    field("roleName").readOnly = false;
    field("model").value = "";
    field("model").placeholder = "Runtime default";
    field("description").value = "";
    field("instructions").value = "";
    runtimeField.hidden = false;
    runtimeStatic.hidden = true;
    detail.hidden = true;
    submitBtn.textContent = "Create role";
    feedback(error);
    feedback(note);
    field("roleName").focus();
  }

  function startEdit(role) {
    editingRole = role.name;
    feedback(error);
    feedback(note);
    field("roleName").value = role.name;
    field("roleName").readOnly = true;
    field("model").value = role.model || "";
    field("model").placeholder = "Runtime default";
    field("description").value = role.description || "";
    field("instructions").value = role.instructions || "";
    runtimeField.hidden = true;
    runtimeStatic.hidden = false;
    runtimeStatic.textContent = "";
    runtimeStatic.append("Runs with ", element("strong", "", runtimeName(role.agentType)));
    detail.hidden = true;
    const detected = role.detectedModel ? `Detected default: ${role.detectedModel}. ` : "";
    if (detected || role.home) {
      detail.textContent = `${detected}${role.home ? `Role home: ${role.home}` : ""}`.trim();
      detail.hidden = false;
    }
    submitBtn.textContent = "Save changes";
    setView("edit");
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
      const row = element("div", "role-row");
      const label = element("span", "role-row-name", role.name);
      row.append(label);
      if (role.description && role.description !== role.name) {
        row.append(element("span", "role-row-purpose", role.description));
      }
      const edit = element("button", "chat-setup-secondary role-edit-btn", "Edit");
      edit.type = "button";
      edit.setAttribute("aria-label", `Edit ${role.name}`);
      edit.addEventListener("click", () => startEdit(role));
      row.append(edit);
      return row;
    });
    list.replaceChildren(...rows);
    list.hidden = view !== "library" || !roles.length;
    empty.hidden = view !== "library" || Boolean(roles.length);
  }

  function runtimeName(id) {
    return { agy: "Antigravity CLI", claude: "Claude Code", codex: "Codex", pi: "Pi" }[id] || id;
  }

  function renderWorkspaces(preferred) {
    const registered = state.workspaces;
    const known = [...registered, ...candidates.filter(
      (candidate) => !registered.some(({ root }) => root === candidate.root),
    )];
    location.replaceChildren(new Option("Select a project", ""),
      ...known.map(({ root, name }) => new Option(name || root, root)));
    location.value = preferred || state.taskWorkspace?.root || registered[0]?.root || "";
    projectRow.hidden = view !== "library" || (workspace()?.root === state.taskWorkspace?.root && known.length === 1);
    renderHead();
    renderList();
  }

  async function loadAgents() {
    const select = field("agent");
    select.replaceChildren(new Option("Looking for tools…", ""));
    try {
      const agents = await transport.availableAgents();
      if (!dialog.open) return;
      select.replaceChildren(...agents.map(({ id, name, detectedModel, configured }) => new Option(
        `${name}${detectedModel ? ` (${detectedModel})` : ""}${configured === false ? " — installed, setup may be required" : ""}`,
        id,
      )));
      if (!select.value && agents[0]) select.value = agents[0].id;
      if (!agents.length) select.add(new Option("No supported tools found", ""));
    } catch (failure) {
      if (dialog.open) feedback(error, String(failure));
    }
  }

  function open(preferred) {
    candidates = [];
    form.reset();
    feedback(error);
    feedback(note);
    renderWorkspaces(preferred ?? state.taskWorkspace?.root ?? state.selected?.root);
    setView("library");
    if (!dialog.open) dialog.showModal();
    dialog.scrollTop = 0;
    loadAgents();
  }

  function beginCreate() {
    if (!workspace()) {
      field("folder").focus();
      return;
    }
    setView("create");
  }

  async function saveRole() {
    if (controls.disabled) return;
    const project = workspace();
    const purpose = field("description").value.trim();
    if (editingRole) {
      const result = await run(() => transport.updateProjectRole({
        root: project.root,
        name: editingRole,
        description: purpose,
        instructions: field("instructions").value.trim(),
        model: field("model").value.trim(),
      }));
      if (!result) return;
      project.roleOptions = result.roleOptions;
      setView("library");
      const parts = [`${result.role.name} updated.`, result.notice, result.warning].filter(Boolean);
      feedback(note, parts.join(" "));
      changed();
      return;
    }
    const name = field("roleName").value.trim();
    const agent = field("agent").value;
    if (!project || !name) {
      feedback(error, "Enter a role name.");
      return;
    }
    if (!agent) {
      feedback(error, "Choose a runtime.");
      return;
    }
    if (purpose.length > 120) {
      feedback(error, "Purpose needs to be 120 characters or fewer to fit assignment menus.");
      return;
    }
    // The model rides along only when set; the CLI keeps its own default otherwise.
    const request = {
      root: project.root,
      name,
      agent,
      description: purpose,
      instructions: field("instructions").value.trim(),
    };
    const model = field("model").value.trim();
    if (model) request.model = model;
    const result = await run(() => transport.saveProjectRole(request));
    if (!result) return;
    project.roleOptions = result.roleOptions;
    if (result.name) project.name = result.name;
    setView("library");
    const parts = [`${result.role.name} saved.`, result.warning].filter(Boolean);
    feedback(note, parts.join(" "));
    changed();
  }

  location.addEventListener("change", () => {
    editingRole = null;
    feedback(error);
    feedback(note);
    renderHead();
    renderList();
  });
  createTrigger.addEventListener("click", beginCreate);
  cancelBtn.addEventListener("click", () => setView("library"));
  field("folder").addEventListener("click", async () => {
    const picked = await run(() => transport.pickWorkspace(true));
    if (!picked?.root || picked.root === location.value) return;
    if (!candidates.some(({ root }) => root === picked.root)) candidates.push(picked);
    renderWorkspaces(picked.root);
  });
  submitBtn.addEventListener("click", saveRole);
  doneBtn.addEventListener("click", () => dialog.close());
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (view !== "library" && !controls.disabled) await saveRole();
  });
  dialog.addEventListener("cancel", (event) => {
    if (controls.disabled) event.preventDefault();
  });

  const trigger = get("rail-bots");
  trigger.hidden = false;
  trigger.addEventListener("click", () => open());
}
