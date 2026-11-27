// Desktop Bot setup and chat membership share a project picker. Creating a
// chat opens an empty Room; the regular composer owns every message.

import { element } from "./ui.js";

export function initRoomCreate(transport, state, { room, created, changed }) {
  if (!transport.capabilities.create) return;

  const get = (id) => document.getElementById(id);
  const dialog = get("room-create");
  const form = get("room-create-form");
  const controls = get("room-create-controls");
  const options = get("chat-role-options");
  const hint = get("chat-role-hint");
  const error = get("room-create-error");
  const note = get("room-create-note");
  const setup = get("chat-role-setup");
  const field = (name) => form.elements.namedItem(name);
  const location = field("workspace");
  const coordinator = field("coordinator");
  const submit = field("create");
  const cancel = field("cancel");
  let workspaces = [];
  let editing = null;
  let managing = false;
  let selected = new Set();

  const workspace = () => workspaces.find(({ root }) => root === location.value);

  function feedback(node, message = "") {
    node.textContent = message;
    node.hidden = !message;
  }

  function updateChoices() {
    const roles = [...selected];
    const previous = coordinator.value;
    coordinator.replaceChildren(new Option("None", ""), ...roles.map((role) => new Option(role, role)));
    coordinator.value = roles.includes(previous) ? previous : "";
    submit.disabled = !roles.length;
    hint.textContent = !workspace() ? "Choose a project folder."
      : options.hidden ? "No Bots in this project yet."
        : managing || editing ? ""
          : roles.length > 1 ? `${roles[0]} replies by default. Use @ to ask another Bot.`
            : "Choose who to chat with.";
    hint.hidden = !hint.textContent;
  }

  function renderProject() {
    const project = workspace();
    const roles = project?.roleOptions ?? [];
    selected = new Set(editing?.room.roles ?? []);
    const rows = roles.map(({ name, description }) => {
      const row = element(managing ? "div" : "label", "chat-role-option");
      if (!managing) {
        const checkbox = document.createElement("input");
        checkbox.type = "checkbox";
        checkbox.value = name;
        checkbox.checked = selected.has(name);
        row.append(checkbox);
      }
      const label = element("span", "chat-role-label", name);
      if (description && description !== name) label.append(element("small", "chat-role-description", description));
      row.append(label);
      return row;
    });
    options.replaceChildren(...rows);
    options.hidden = !roles.length;
    field("bots").hidden = managing || editing || roles.length > 0;
    setup.hidden = !managing || !project;
    setup.open = !roles.length;
    updateChoices();
    coordinator.value = editing?.room.coordinator || "";
  }

  function renderWorkspaces(preferred) {
    location.replaceChildren(new Option("Select a project", ""),
      ...workspaces.map(({ root, name }) => new Option(name || root, root)));
    location.value = preferred || workspaces[0]?.root || "";
    get("chat-project").hidden = Boolean(editing) || (!managing && workspaces.length < 2);
    field("folder").hidden = !managing;
    renderProject();
  }

  async function loadAgents() {
    const select = field("agent");
    select.replaceChildren(new Option("Looking for tools…", ""));
    try {
      const agents = await transport.availableAgents();
      if (!dialog.open || !managing) return;
      select.replaceChildren(...agents.map(({ id, name }) => new Option(name, id)));
      if (!agents.length) select.add(new Option("No supported tools found", ""));
    } catch (failure) {
      if (dialog.open && managing) feedback(error, String(failure));
    }
  }

  function showMode(editor, bots, preferred) {
    editing = editor;
    managing = bots;
    form.reset();
    feedback(error);
    feedback(note);
    get("chat-coordinator").hidden = !editing;
    get("room-create-title").textContent = managing ? "Bots" : editing ? "Participants" : "New chat";
    submit.hidden = managing;
    submit.textContent = editing ? "Save participants" : "Start chat";
    cancel.textContent = managing ? "Done" : "Cancel";
    renderWorkspaces(preferred);
    if (!dialog.open) dialog.showModal();
    const initial = managing
      ? workspace() ? setup.open ? field("roleName") : setup.querySelector("summary") : field("folder")
      : options.querySelector("input") ?? field("bots");
    initial.focus();
    if (managing) loadAgents();
  }

  function open(editor = null, bots = false) {
    workspaces = [...state.workspaces];
    const preferred = editor?.root ?? state.selected?.root;
    showMode(editor, bots, preferred);
  }

  for (const id of ["new-chat", "gate-new-chat"]) {
    get(id).hidden = false;
    get(id).addEventListener("click", () => open());
  }
  for (const id of ["bots", "gate-bots"]) {
    get(id).hidden = false;
    get(id).addEventListener("click", () => open(null, true));
  }
  const people = get("room-people");
  people.hidden = false;
  people.addEventListener("click", () => {
    const current = room();
    if (state.selected && current) open({ root: state.selected.root, room: current });
  });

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

  location.addEventListener("change", () => {
    feedback(error);
    feedback(note);
    renderProject();
  });
  options.addEventListener("change", ({ target }) => {
    if (target.checked) selected.add(target.value);
    else selected.delete(target.value);
    updateChoices();
  });
  cancel.addEventListener("click", () => dialog.close());
  dialog.addEventListener("cancel", (event) => {
    if (controls.disabled) event.preventDefault();
  });
  field("bots").addEventListener("click", () => showMode(null, true, location.value));

  field("folder").addEventListener("click", async () => {
    const picked = await run(() => transport.pickWorkspace(true));
    if (!picked?.root || picked.root === location.value) return;
    if (!workspaces.some(({ root }) => root === picked.root)) workspaces.push(picked);
    renderWorkspaces(picked.root);
    if (setup.open) field("roleName").focus();
  });

  async function saveBot() {
    if (controls.disabled) return;
    const project = workspace();
    const name = field("roleName").value.trim();
    const agent = field("agent").value;
    if (!project || !name || !agent) {
      feedback(error, "Enter a name and choose a tool for this Bot.");
      return;
    }
    const result = await run(() => transport.saveProjectRole({
      root: project.root, name, agent, instructions: field("instructions").value.trim(),
    }));
    if (!result) return;
    project.roleOptions = result.roleOptions;
    if (result.name) project.name = result.name;
    const known = state.workspaces.find(({ root }) => root === project.root);
    if (known) known.roleOptions = project.roleOptions;
    else state.workspaces.push(project);
    renderProject();
    field("roleName").value = "";
    field("instructions").value = "";
    feedback(note, result.warning || `${result.role.name} saved.`);
    setup.querySelector("summary").focus();
    changed();
  }
  field("addRole").addEventListener("click", saveBot);

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (managing) {
      if (setup.open && !controls.disabled) await saveBot();
      return;
    }
    const project = workspace();
    if (controls.disabled || submit.disabled || !project) return;
    const roles = [...selected];
    submit.textContent = editing ? "Saving…" : "Starting…";
    const result = await run(() => {
      if (!editing) return transport.createChat({ root: project.root, roles });
      const previous = editing.room.roles || [];
      return transport.updateRoomRoles({
        root: editing.root, room: editing.room.id,
        add: roles.filter((role) => !previous.includes(role)),
        remove: previous.filter((role) => !roles.includes(role)),
        coordinator: coordinator.value !== (editing.room.coordinator || "") ? coordinator.value : undefined,
      });
    });
    submit.textContent = editing ? "Save participants" : "Start chat";
    if (!result) return;
    dialog.close();
    if (editing) changed();
    else created(project, result);
  });
}
