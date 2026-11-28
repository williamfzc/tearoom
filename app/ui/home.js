// Centered task-dispatch composer: choose an optional directory, pick ready
// Agent Roles, write the task, then save it as a To do or dispatch in one step.

import { element } from "./ui.js";

const HOME_ROLES_KEY = "tearoom.homeRoles";
const PREFERRED_AGENTS = ["claude", "codex", "pi"];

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

function defaultRoleName(options) {
  for (const id of PREFERRED_AGENTS) {
    const ready = options.find((r) => (r.name === id || r.agentType === id) && r.configured !== false);
    if (ready) return ready.name;
  }
  return options.find((r) => r.configured !== false)?.name || null;
}

export function initHome(transport, state, { onCreated, openDirectoryDraft, author }) {
  const section = document.getElementById("home-composer");
  const form = document.getElementById("home-form");
  const prompt = document.getElementById("home-prompt");
  const dirBtn = document.getElementById("home-dir");
  const dirLabel = dirBtn?.querySelector(".chip-label");
  const dirClear = document.getElementById("home-dir-clear");
  const agentsBox = document.getElementById("home-agents");
  const errorNode = document.getElementById("home-error");
  const sendBtn = document.getElementById("home-send");
  const saveBtn = document.getElementById("home-save");
  let draftDir = null;
  let busy = false;
  let selected = null;
  let lastOptionsKey = "";

  const roleOptions = () => state.taskWorkspace?.roleOptions ?? [];

  function resolveSelection() {
    const options = roleOptions();
    const names = new Set(options.map((r) => r.name));
    if (selected !== null) {
      const filtered = new Set([...selected].filter((n) => names.has(n)));
      if (filtered.size || !options.length || readSavedRoles() !== null) return filtered;
    }
    const saved = readSavedRoles();
    if (saved !== null) return new Set(saved.filter((n) => names.has(n)));
    const first = defaultRoleName(options);
    return first ? new Set([first]) : new Set();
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

  function renderAgents(force = false) {
    if (!agentsBox) return;
    const options = roleOptions();
    const key = JSON.stringify(options);
    if (!force && key === lastOptionsKey) return;
    lastOptionsKey = key;
    selected = resolveSelection();
    const nodes = options.map((role) => {
      const chip = element("button", "home-agent-chip");
      chip.type = "button";
      const active = selected.has(role.name);
      chip.setAttribute("aria-pressed", String(active));
      if (role.description && role.description !== role.name) {
        chip.title = role.description;
        chip.setAttribute("aria-description", role.description);
      }
      const name = element("span", "home-agent-name", role.name);
      chip.append(name);
      chip.addEventListener("click", () => {
        if (busy) return;
        if (selected.has(role.name)) selected.delete(role.name);
        else selected.add(role.name);
        saveHomeRoles(selected);
        renderAgents(true);
        updateSendState();
        prompt?.focus();
      });
      return chip;
    });
    if (!options.length) {
      nodes.push(element("span", "home-agents-empty", "Set up a role before assigning work"));
    }
    agentsBox.replaceChildren(...nodes);
  }

  function updateSendState() {
    sendBtn.disabled = saveBtn.disabled = busy || !prompt.value.trim();
    saveBtn.hidden = !selected?.size;
    sendBtn.textContent = selected?.size === 1 ? `Assign to ${[...selected][0]}`
      : selected?.size > 1 ? `Assign to ${selected.size} roles` : "Save as To do";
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
    const roles = saveOnly ? [] : [...(selected ?? resolveSelection())].filter((n) => roleOptions().some((r) => r.name === n));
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
      renderAgents();
      resizePrompt();
      updateSendState();
    },
    focus() {
      prompt?.focus();
    },
    element: section,
  };
}
