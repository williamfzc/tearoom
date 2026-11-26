// The desktop chat draft and participant editor. The transport owns the
// durable first send and roster changes.

import { avatarFill, element } from "./ui.js";

export function initRoomCreate(transport, state, { author, room, created, changed }) {
  if (!transport.capabilities.create) return;

  const dialog = document.getElementById("room-create");
  const form = document.getElementById("room-create-form");
  const controls = document.getElementById("room-create-controls");
  const options = document.getElementById("chat-role-options");
  const hint = document.getElementById("chat-role-hint");
  const error = document.getElementById("room-create-error");
  const setup = document.getElementById("chat-role-setup");
  const field = (name) => form.elements.namedItem(name);
  const name = field("name");
  const message = field("message");
  const location = field("workspace");
  const recipient = field("recipient");
  const coordinator = field("coordinator");
  const submit = field("create");
  let workspaces = [];
  let editing = null;
  let attempt = null;
  let recipientChosen = false;

  const workspace = () => workspaces.find(({ root }) => root === location.value);
  const checked = () => [...options.querySelectorAll("input:checked")].map((input) => input.value);

  function showError(message = "") {
    error.textContent = message;
    error.hidden = !message;
  }

  function updateChoices() {
    const roles = checked();
    const previousRecipient = recipientChosen ? recipient.value : "";
    recipient.replaceChildren(new Option("Choose a recipient", ""),
      ...roles.map((role) => new Option(role, role)));
    recipient.value = roles.length === 1 ? roles[0] : roles.includes(previousRecipient) ? previousRecipient : "";
    if (roles.length < 2) recipientChosen = false;
    recipient.disabled = roles.length <= 1;

    const previousCoordinator = coordinator.value;
    coordinator.replaceChildren(new Option("None", ""), ...roles.map((role) => new Option(role, role)));
    coordinator.value = roles.includes(previousCoordinator) ? previousCoordinator : "";

    const hasOptions = (workspace()?.roleOptions ?? []).length > 0;
    hint.textContent = !workspace() ? "Choose a project to see its roles."
      : !hasOptions ? "Save a role to get started."
        : !roles.length ? "Choose at least one role."
          : editing ? "Added participants can read this chat. Send them a message when they’re needed."
            : "";
    submit.disabled = !roles.length || (!editing && (!message.value.trim() || !recipient.value));
  }

  function renderRoles(selected) {
    const project = workspace();
    const roles = project?.roleOptions ?? [];
    options.replaceChildren(...roles.map(({ name, description }) => {
      const row = element("label", "chat-role-option");
      const checkbox = document.createElement("input");
      checkbox.type = "checkbox";
      checkbox.value = name;
      checkbox.checked = selected.includes(name);
      const avatar = element("span", "avatar");
      avatar.setAttribute("aria-hidden", "true");
      avatarFill(avatar, name);
      const label = element("span", "chat-role-label", name);
      if (description) label.append(element("small", "chat-role-description", description));
      row.append(checkbox, avatar, label);
      return row;
    }));
    options.hidden = !roles.length;
    setup.hidden = !project;
    updateChoices();
  }

  function renderWorkspaces(preferred) {
    location.replaceChildren(new Option("Select a project", ""),
      ...workspaces.map(({ root, name }) => new Option(name || root, root)));
    location.value = preferred || workspaces[0]?.root || "";
    renderProject();
  }

  function renderProject() {
    recipientChosen = false;
    const available = workspace()?.roleOptions ?? [];
    renderRoles(editing?.room.roles ?? (available.length === 1 ? [available[0].name] : []));
    coordinator.value = editing?.room.coordinator || "";
    setup.open = Boolean(workspace() && !available.length);
  }

  async function loadAgents() {
    const select = field("agent");
    try {
      const agents = await transport.availableAgents();
      if (!dialog.open) return;
      select.replaceChildren(new Option(agents.length ? "Choose a tool" : "No supported tools found", ""),
        ...agents.map(({ id, name }) => new Option(name, id)));
      if (agents.length === 1) select.value = agents[0].id;
    } catch (failure) {
      if (dialog.open) showError(String(failure));
    }
  }

  function open(editor) {
    editing = editor;
    attempt = null;
    form.reset();
    showError();
    workspaces = [...state.workspaces];
    document.getElementById("chat-opening").hidden = Boolean(editing);
    document.getElementById("chat-first-recipient").hidden = Boolean(editing);
    document.getElementById("chat-coordinator").hidden = !editing;
    document.getElementById("room-create-title").textContent = editing ? "Participants" : "New chat";
    submit.textContent = editing ? "Save participants" : "Send and start chat";
    renderWorkspaces(editing?.root ?? state.selected?.root);
    dialog.showModal();
    if (editing) (options.querySelector("input") ?? setup.querySelector("summary")).focus();
    else message.focus();
    loadAgents();
  }

  for (const id of ["new-chat", "gate-new-chat"]) {
    const button = document.getElementById(id);
    button.hidden = false;
    button.addEventListener("click", () => open(null));
  }
  const people = document.getElementById("room-people");
  people.hidden = false;
  people.addEventListener("click", () => {
    const current = room();
    if (state.selected && current) open({ root: state.selected.root, room: current });
  });

  async function run(action) {
    if (controls.disabled) return;
    controls.disabled = true;
    showError();
    try {
      return await action();
    } catch (failure) {
      showError(String(failure));
    } finally {
      controls.disabled = false;
    }
  }

  location.addEventListener("change", () => {
    showError();
    renderProject();
  });
  options.addEventListener("change", updateChoices);
  recipient.addEventListener("change", () => {
    recipientChosen = Boolean(recipient.value);
    updateChoices();
  });
  message.addEventListener("input", () => {
    showError();
    updateChoices();
  });
  name.addEventListener("input", () => showError());
  field("cancel").addEventListener("click", () => dialog.close());
  dialog.addEventListener("cancel", (event) => {
    if (controls.disabled) event.preventDefault();
  });

  field("folder").addEventListener("click", async () => {
    const picked = await run(() => transport.pickWorkspace(true));
    if (!picked?.root || picked.root === location.value) return;
    if (!workspaces.some(({ root }) => root === picked.root)) workspaces.push(picked);
    renderWorkspaces(picked.root);
  });

  field("addRole").addEventListener("click", async () => {
    const project = workspace();
    const roleName = field("roleName").value.trim();
    const agent = field("agent").value;
    if (!project || !roleName || !agent) {
      showError("Enter a role name and choose an Agent tool.");
      return;
    }
    const result = await run(() => transport.saveProjectRole({
      root: project.root, name: roleName, agent, instructions: field("instructions").value.trim(),
    }));
    if (!result) return;
    project.roleOptions = result.roleOptions ?? [...(project.roleOptions ?? []), result.role];
    if (result.name) project.name = result.name;
    renderRoles([...checked(), result.role.name]);
    setup.open = false;
    field("roleName").value = "";
    field("instructions").value = "";
  });

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const project = workspace();
    if (controls.disabled || submit.disabled || !project) return;
    const roles = checked();
    submit.textContent = editing ? "Saving…" : "Sending…";
    if (editing) {
      const previous = editing.room.roles || [];
      const result = await run(() => transport.updateRoomRoles({
        root: editing.root, room: editing.room.id,
        add: roles.filter((role) => !previous.includes(role)),
        remove: previous.filter((role) => !roles.includes(role)),
        coordinator: coordinator.value !== (editing.room.coordinator || "") ? coordinator.value : undefined,
      }));
      submit.textContent = "Save participants";
      if (result) {
        dialog.close();
        changed();
      }
      return;
    }

    const text = message.value.trim();
    const payload = {
      root: project.root, name: name.value.trim() || suggestedName(text, project.rooms ?? []),
      roles, to: [recipient.value], text, author: author(),
    };
    const fingerprint = JSON.stringify(payload);
    if (attempt?.fingerprint !== fingerprint) attempt = { fingerprint, key: newChatKey() };
    const result = await run(() => transport.startChat({ ...payload, key: attempt.key }));
    submit.textContent = "Send and start chat";
    if (result) {
      dialog.close();
      created(project, result);
    }
  });
}

function suggestedName(text, rooms) {
  const line = text.split(/\r?\n/, 1)[0].replace(/[\\/]/g, " ").replace(/^\.+/, "").trim();
  const base = Array.from(line).slice(0, 44).join("").trim() || "New chat";
  let name = base;
  for (let number = 2; rooms.some((room) => room.name === name || room.id === name); number += 1) {
    name = base + " (" + number + ")";
  }
  return name;
}

function newChatKey() {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)),
    (byte) => byte.toString(16).padStart(2, "0")).join("");
}
