// Desktop task intake and the Room roster editor: a new task from a title, or
// a Room's participants at creation or later. Bots are managed by bot-setup.js,
// which this editor opens above itself and follows when it closes.

import { element } from "./ui.js";

export function initRoomCreate(transport, state, { room, created, changed, author, bots }) {
  if (!transport.capabilities.create) return;

  const get = (id) => document.getElementById(id);
  const dialog = get("room-create");
  const form = get("room-create-form");
  const controls = get("room-create-controls");
  const options = get("chat-role-options");
  const hint = get("chat-role-hint");
  const error = get("room-create-error");
  const note = get("room-create-note");
  const field = (name) => form.elements.namedItem(name);
  const location = field("workspace");
  const coordinator = field("coordinator");
  const submit = field("create");
  const cancel = field("cancel");
  let workspaces = [];
  let editing = null;
  let taskIntake = false;
  let selected = new Set();

  // Role options read from the live store, not the open-time snapshot: a Bot
  // editor round trip updates the project's saved Bots in place.
  const workspace = () => state.workspaces.find(({ root }) => root === location.value);

  function feedback(node, message = "") {
    node.textContent = message;
    node.hidden = !message;
  }

  function updateChoices() {
    const roles = [...selected];
    const previous = coordinator.value;
    coordinator.replaceChildren(new Option("None", ""), ...roles.map((role) => new Option(role, role)));
    coordinator.value = roles.includes(previous) ? previous : "";
    const catalogDraft = editing?.root === state.taskWorkspace?.root && editing?.room.progress === "todo";
    submit.disabled = !taskIntake && !catalogDraft && !roles.length;
    hint.textContent = taskIntake ? "" : !workspace() ? "Choose a project folder."
      : options.hidden ? "No Bots saved yet."
        : editing ? ""
          : roles.length > 1 ? `${roles[0]} replies by default. Use @ to ask another Bot.`
            : "Choose who to work with.";
    hint.hidden = !hint.textContent;
  }

  // `keep` preserves the editor's pending checks and coordinator across a Bot
  // editor round trip; a plain render re-reads the Room's current roster.
  function renderProject(keep = false) {
    const project = workspace();
    const roles = project?.roleOptions ?? [];
    if (!keep) selected = new Set(editing?.room.roles ?? []);
    const rows = roles.map(({ name, agentType, description, model }) => {
      const row = element("label", "chat-role-option");
      const checkbox = document.createElement("input");
      checkbox.type = "checkbox";
      checkbox.value = name;
      checkbox.checked = selected.has(name);
      row.append(checkbox);
      const label = element("span", "chat-role-label", name);
      if (agentType) label.append(" ", element("small", "chat-role-agent", agentType));
      if (model) label.append(" ", element("small", "chat-role-model", model));
      if (description && description !== name) label.append(element("small", "chat-role-description", description));
      row.append(label);
      return row;
    });
    options.replaceChildren(...rows);
    options.hidden = taskIntake || !roles.length;
    // The Bot editor link stays: saved Bots list as checkboxes, and more can
    // be added from here without leaving the Room's editor.
    field("bots").hidden = taskIntake || (editing && editing.root !== state.taskWorkspace?.root);
    updateChoices();
    if (!keep) coordinator.value = editing?.room.coordinator || "";
  }

  function renderWorkspaces(preferred) {
    location.replaceChildren(new Option("Select a project", ""),
      ...workspaces.map(({ root, name }) => new Option(name || root, root)));
    location.value = preferred || workspaces[0]?.root || "";
    get("chat-project").hidden = Boolean(editing) || taskIntake || workspaces.length < 2;
    renderProject();
  }

  function showMode(editor, preferred) {
    editing = editor;
    taskIntake = !editor && Boolean(state.taskWorkspace);
    form.reset();
    feedback(error);
    feedback(note);
    get("chat-coordinator").hidden = !editing;
    get("task-name-field").hidden = Boolean(editing);
    get("task-note-field").hidden = !taskIntake;
    field("taskName").required = taskIntake;
    field("taskName").placeholder = taskIntake ? "" : "Optional";
    get("room-create-title").textContent = editing ? "Participants" : "New task";
    submit.textContent = editing ? "Save participants" : "Create task";
    cancel.textContent = "Cancel";
    renderWorkspaces(preferred);
    if (!dialog.open) dialog.showModal();
    const initial = editing
      ? options.querySelector("input") || (!field("bots").hidden && field("bots")) || cancel
      : field("taskName");
    initial?.focus();
  }

  function open(editor = null) {
    workspaces = [...state.workspaces];
    const preferred = editor?.root ?? state.taskWorkspace?.root ?? state.selected?.root;
    showMode(editor, preferred);
  }

  for (const id of ["new-chat", "gate-new-chat", "empty-new-task"]) {
    if (id !== "empty-new-task") get(id).hidden = false;
    get(id).addEventListener("click", () => open());
  }
  const people = get("room-people");
  people.hidden = false;
  people.addEventListener("click", () => {
    const current = room();
    if (state.selected && current) open({ root: state.selected.root, room: current });
  });

  if (bots) {
    bots.onClosed(() => {
      if (!dialog.open) return;
      feedback(error);
      feedback(note);
      renderProject(true);
    });
  }
  field("bots").addEventListener("click", () => bots?.open(location.value));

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
  field("taskNote").addEventListener("keydown", (event) => {
    if ((event.metaKey || event.ctrlKey) && event.key === "Enter") { event.preventDefault(); form.requestSubmit(); }
  });
  dialog.addEventListener("cancel", (event) => {
    if (controls.disabled) event.preventDefault();
  });

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const project = workspace();
    if (controls.disabled || submit.disabled || !project) return;
    const roles = [...selected];
    submit.textContent = editing ? "Saving…" : "Starting…";
    const result = await run(() => {
      if (taskIntake) return transport.createTask({
        title: field("taskName").value.trim(), note: field("taskNote").value.trim(), author: author(),
      });
      if (!editing) return transport.createChat({ root: project.root, roles, name: field("taskName").value.trim() });
      const previous = editing.room.roles || [];
      return transport.updateRoomRoles({
        root: editing.root, room: editing.room.id,
        add: roles.filter((role) => !previous.includes(role)),
        remove: previous.filter((role) => !roles.includes(role)),
        coordinator: coordinator.value !== (editing.room.coordinator || "") ? coordinator.value : undefined,
      });
    });
    submit.textContent = editing ? "Save participants" : "Create task";
    if (!result) return;
    dialog.close();
    if (editing) changed();
    else created(project, result);
  });
}
