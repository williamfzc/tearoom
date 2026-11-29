// Centered task-dispatch composer: choose an optional directory, pick ready
// Agent Roles, write the task, then save it as a To do or dispatch in one step.

import { element } from "./ui.js";
import { initMentionInput } from "./mention.js";

const HOME_ROLES_KEY = "tearoom.homeRoles";

function readSavedRoles() {
  try {
    const raw = localStorage.getItem(HOME_ROLES_KEY);
    if (raw === null) return null;
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter((v) => typeof v === "string") : null;
  } catch {
    return null;
  }
}

function saveHomeRoles(roles) {
  try {
    localStorage.setItem(HOME_ROLES_KEY, JSON.stringify([...roles]));
  } catch {
    /* Storage may be unavailable. */
  }
}

function deriveTitle(prompt) {
  const firstLine = prompt
    .split(/\r?\n/)
    .map((line) => line.replace(/\s+/g, " ").trim())
    .find(Boolean) || "Untitled task";
  if (firstLine.length <= 64) return firstLine;
  return `${firstLine.slice(0, 61).trimEnd()}…`;
}

export function initHome(transport, state, { onCreated, openDirectoryDraft, author }) {
  const section = document.getElementById("home-composer");
  const form = document.getElementById("home-form");
  const prompt = document.getElementById("home-prompt");
  const assignBtn = document.getElementById("home-assign");
  const dirBtn = document.getElementById("home-dir");
  const dirLabel = dirBtn?.querySelector(".chip-label");
  const dirClear = document.getElementById("home-dir-clear");
  const errorNode = document.getElementById("home-error");
  const selectionLine = document.getElementById("home-selection");
  const sendBtn = document.getElementById("home-send");
  const saveBtn = document.getElementById("home-save");
  let draftDir = null;
  let busy = false;
  let selected = null;
  let lastSelectionKey = "";
  // Typing @ is the way Roles are assigned here. Choosing a Role adds it to
  // the remembered selection; choosing a selected Role removes it. The main
  // action names the outcome either way.
  const mentions = initMentionInput({
    input: prompt,
    list: document.getElementById("home-mentions"),
    candidates: () => roleOptions().map((role) => {
      const chosen = Boolean(selected?.has(role.name));
      const purpose = role.description && role.description !== role.name ? role.description : "";
      return {
        name: role.name,
        note: [purpose, chosen ? "Selected — choose again to remove" : ""].filter(Boolean).join(" · "),
      };
    }),
    onChoose: (name) => {
      const chosen = effectiveSelection();
      if (chosen.has(name)) chosen.delete(name);
      else chosen.add(name);
      saveHomeRoles(chosen);
      updateSendState();
    },
  });
  assignBtn.addEventListener("pointerdown", (event) => event.preventDefault());
  assignBtn.addEventListener("click", () => mentions.open());

  const roleOptions = () => state.taskWorkspace?.roleOptions ?? [];

  function resolveSelection() {
    const names = new Set(roleOptions().map((r) => r.name));
    if (selected !== null) return new Set([...selected].filter((n) => names.has(n)));
    const saved = readSavedRoles();
    if (saved !== null) return new Set(saved.filter((n) => names.has(n)));
    // No remembered choice and nothing saved: start empty rather than silently
    // preselecting an agent the user did not choose.
    return new Set();
  }

  function showError(message = "") {
    if (!errorNode) return;
    errorNode.textContent = message;
    errorNode.hidden = !message;
  }

  function renderDirectory() {
    if (!dirBtn || !dirLabel || !dirClear) return;
    dirLabel.textContent = draftDir ? draftDir.label : "Task directory (auto)";
    dirBtn.title = draftDir?.directory || "Tearoom creates a task directory automatically when needed";
    dirClear.hidden = !draftDir;
  }

  function resizePrompt() {
    if (!prompt) return;
    prompt.style.height = "auto";
    prompt.style.height = `${Math.min(Math.max(prompt.scrollHeight, 76), 220)}px`;
  }


  // One canonical selection: remembered choices materialize here, Roles that
  // left the library drop out, and the action's label reads the same list the
  // submit will use.
  function effectiveSelection() {
    if (selected === null) selected = resolveSelection();
    const names = new Set(roleOptions().map((r) => r.name));
    for (const name of [...selected]) if (!names.has(name)) selected.delete(name);
    return selected;
  }
  function updateSendState() {
    const chosen = effectiveSelection();
    sendBtn.disabled = saveBtn.disabled = busy || !prompt.value.trim();
    saveBtn.hidden = !chosen.size;
    sendBtn.textContent = chosen.size === 1 ? `Assign to ${[...chosen][0]}`
      : chosen.size > 1 ? `Assign to ${chosen.size} roles` : "Save as To do";
    assignBtn.hidden = !roleOptions().length;
    assignBtn.disabled = busy;
    prompt.readOnly = busy;
    const list = [...chosen];
    const key = JSON.stringify(list);
    selectionLine.hidden = !list.length;
    if (key === lastSelectionKey) return;
    lastSelectionKey = key;
    if (!list.length) {
      selectionLine.replaceChildren();
      return;
    }
    selectionLine.replaceChildren(
      element("span", "home-selection-label", "Assigning to"),
      ...list.map((name) => {
        const chip = element("button", "address-chip", `@${name} ×`);
        chip.type = "button";
        chip.setAttribute("aria-label", `Remove @${name}`);
        chip.addEventListener("click", () => {
          const current = effectiveSelection();
          current.delete(name);
          saveHomeRoles(current);
          updateSendState();
          prompt?.focus();
        });
        return chip;
      }),
    );
  }

  dirBtn?.addEventListener("click", () => {
    if (busy) return;
    openDirectoryDraft?.(draftDir, (choice) => {
      draftDir = choice;
      renderDirectory();
      prompt?.focus();
    });
  });

  dirClear?.addEventListener("click", () => {
    if (busy) return;
    draftDir = null;
    renderDirectory();
    prompt?.focus();
  });

  prompt?.addEventListener("input", () => {
    showError("");
    resizePrompt();
    updateSendState();
  });

  prompt?.addEventListener("keydown", (event) => {
    if (mentions.keydown(event)) return;
    if (event.key !== "Enter" || event.isComposing || event.shiftKey) return;
    event.preventDefault();
    form?.requestSubmit(sendBtn);
  });

  form?.addEventListener("submit", async (event) => {
    event.preventDefault();
    const text = prompt?.value.trim() || "";
    const workspace = state.taskWorkspace;
    if (busy || !text || !workspace) return;
    busy = true;
    showError("");
    updateSendState();
    const saveOnly = event.submitter === saveBtn;
    const roles = saveOnly ? [] : [...effectiveSelection()];
    let createdRoom = null;
    try {
      const title = deriveTitle(text);
      const created = await transport.createTask({ title, note: roles.length ? "" : text, author: author() });
      createdRoom = created.room;
      if (draftDir?.kind === "worktree") {
        await transport.createTaskWorktree({ room: createdRoom.id, directory: draftDir.directory, branch: draftDir.branch });
      } else if (draftDir?.kind === "existing") {
        await transport.bindTaskDirectory({ room: createdRoom.id, kind: "existing", directory: draftDir.directory });
      }
      draftDir = null;
      let sendWarning = null;
      if (roles.length) {
        const updated = await transport.updateRoomRoles({ root: workspace.root, room: createdRoom.id, add: roles, remove: [] });
        createdRoom = updated.room || createdRoom;
        const sent = await transport.send({ root: workspace.root, room: createdRoom.id, text, to: roles, author: author() });
        sendWarning = sent?.warning || null;
      }
      if (!saveOnly) saveHomeRoles(roles);
      prompt.value = "";
      resizePrompt();
      renderDirectory();
      onCreated(workspace, { room: createdRoom, warning: sendWarning });
    } catch (failure) {
      showError(String(failure));
      if (createdRoom) {
        const bindingFailed = Boolean(draftDir);
        prompt.value = "";
        draftDir = null;
        resizePrompt();
        renderDirectory();
        onCreated(workspace, {
          room: createdRoom,
          warning: bindingFailed
            ? `Task saved. Check its directory before assigning work. ${failure}`
            : `Task saved. ${failure}`,
          draft: roles.length ? { text, roles: bindingFailed ? [] : roles } : null,
        });
      }
    } finally {
      busy = false;
      updateSendState();
    }
  });

  return {
    render() {
      renderDirectory();
      resizePrompt();
      updateSendState();
    },
    focus() {
      prompt?.focus();
    },
    element: section,
  };
}
