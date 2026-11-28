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
  // The select options come from the open-time snapshot; the saved Bot list
  // always reads the live store, so concurrent refreshes cannot go stale.
  let workspaces = [];

  const workspace = () => state.workspaces.find(({ root }) => root === location.value);

  function feedback(node, message = "") {
    node.textContent = message;
    node.hidden = !message;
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
    const rows = roles.map(({ name, agentType, description, model }) => {
      const row = element("div", "chat-role-option");
      const label = element("span", "chat-role-label", name);
      if (agentType) label.append(" ", element("small", "chat-role-agent", agentType));
      if (model) label.append(" ", element("small", "chat-role-model", model));
      if (description && description !== name) label.append(element("small", "chat-role-description", description));
      row.append(label);
      return row;
    });
    list.replaceChildren(...rows);
    list.hidden = !roles.length;
    setup.hidden = !project;
    setup.open = Boolean(project) && !roles.length;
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
      select.replaceChildren(...agents.map(({ id, name }) => new Option(name, id)));
      if (!agents.length) select.add(new Option("No supported tools found", ""));
    } catch (failure) {
      if (dialog.open) feedback(error, String(failure));
    }
  }

  function open(preferred) {
    workspaces = [...state.workspaces];
    form.reset();
    feedback(error);
    feedback(note);
    renderWorkspaces(preferred ?? state.taskWorkspace?.root ?? state.selected?.root);
    if (!dialog.open) dialog.showModal();
    (workspace() ? (setup.open ? field("roleName") : setup.querySelector("summary")) : field("folder"))?.focus();
    loadAgents();
  }

  async function saveBot() {
    if (controls.disabled) return;
    const project = workspace();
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
    renderList();
    field("roleName").value = "";
    field("model").value = "";
    field("instructions").value = "";
    feedback(note, result.warning || `${result.role.name} saved.`);
    setup.querySelector("summary").focus();
    changed();
  }

  location.addEventListener("change", () => {
    feedback(error);
    feedback(note);
    renderList();
  });
  field("folder").addEventListener("click", async () => {
    const picked = await run(() => transport.pickWorkspace(true));
    if (!picked?.root || picked.root === location.value) return;
    if (!workspaces.some(({ root }) => root === picked.root)) workspaces.push(picked);
    renderWorkspaces(picked.root);
    if (setup.open) field("roleName").focus();
  });
  field("addRole").addEventListener("click", saveBot);
  field("done").addEventListener("click", () => dialog.close());
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (setup.open && !controls.disabled) await saveBot();
  });
  dialog.addEventListener("cancel", (event) => {
    if (controls.disabled) event.preventDefault();
  });

  // The rail entry. Desktop only: the phone has no Bot setup, even if its
  // service later grows task creation.
  for (const id of ["bots", "gate-bots"]) {
    get(id).hidden = transport.kind !== "desktop";
    get(id).addEventListener("click", () => open());
  }

  return {
    open,
    // The participant editor refreshes its options when this dialog closes.
    onClosed(callback) {
      dialog.addEventListener("close", () => callback());
    },
  };
}
