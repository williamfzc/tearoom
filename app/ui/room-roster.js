// Desktop editor for which saved roles participate in a Room.

import { element } from "./ui.js";

export function initRoomRoster(transport, state, { room, changed }) {
  if (!transport.capabilities.create) return;
  const dialog = document.getElementById("room-create");
  const form = document.getElementById("room-create-form");
  const controls = form.querySelector("fieldset");
  const options = document.getElementById("chat-role-options");
  const hint = document.getElementById("chat-role-hint");
  const error = document.getElementById("room-create-error");
  const { coordinator, create, cancel } = form.elements;
  const people = document.getElementById("room-people");
  let editing;

  function selectedRoles() {
    return [...options.querySelectorAll("input:checked")].map(({ value }) => value);
  }

  function updateChoices(preferred = coordinator.value) {
    const roles = selectedRoles();
    coordinator.replaceChildren(new Option("None", ""), ...roles.map((role) => new Option(role, role)));
    coordinator.value = roles.includes(preferred) ? preferred : "";
    create.disabled = !roles.length && !(editing.root === state.taskWorkspace?.root && editing.room.progress === "todo");
  }

  people.hidden = false;
  people.addEventListener("click", () => {
    const current = room();
    if (!state.selected || !current) return;
    editing = { root: state.selected.root, room: current };
    const roles = state.workspaces.find(({ root }) => root === editing.root)?.roleOptions ?? [];
    options.replaceChildren(...roles.map(({ name, description }) => {
      const checkbox = Object.assign(document.createElement("input"), {
        type: "checkbox", value: name, checked: current.roles?.includes(name),
      });
      const label = element("span", "chat-role-label", name);
      if (description && description !== name) label.append(element("small", "chat-role-description", description));
      const row = element("label", "chat-role-option");
      row.append(checkbox, label);
      return row;
    }));
    hint.textContent = roles.length ? "" : "Create a role from Roles before adding participants.";
    hint.hidden = Boolean(roles.length);
    error.hidden = true;
    dialog.querySelector("details").open = Boolean(current.coordinator);
    updateChoices(current.coordinator);
    dialog.showModal();
    (options.querySelector("input") || cancel).focus();
  });

  options.addEventListener("change", () => updateChoices());
  cancel.addEventListener("click", () => dialog.close());
  dialog.addEventListener("cancel", (event) => {
    if (controls.disabled) event.preventDefault();
  });

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (controls.disabled || create.disabled) return;
    const roles = selectedRoles();
    const previous = editing.room.roles ?? [];
    controls.disabled = true;
    error.hidden = true;
    try {
      await transport.updateRoomRoles({
        root: editing.root, room: editing.room.id,
        add: roles.filter((role) => !previous.includes(role)),
        remove: previous.filter((role) => !roles.includes(role)),
        coordinator: coordinator.value !== (editing.room.coordinator || "") ? coordinator.value : undefined,
      });
      dialog.close();
      await changed();
    } catch (failure) {
      error.textContent = String(failure);
      error.hidden = false;
    } finally {
      controls.disabled = false;
    }
  });
}
