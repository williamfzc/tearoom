// Desktop task directory chooser. The native adapter owns filesystem and Git
// operations; this module only words and routes the choices.

import { element } from "./ui.js";

// How the header names what the dashboard says the bound directory is; a
// plain folder is named by its own basename.
const KINDS = { managed: "Task directory", worktree: "Worktree", checkout: "Repo" };
const MISSING = "The task directory is missing; choose a directory or use the task directory to repair it.";
// Small inline pictograms for the dialog's binding choices (no icon files,
// no dependencies); the two header chips carry the folder path in index.html.
const ICONS = {
  folder: "M10 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z",
  managed: "M20 6h-8l-2-2H4c-1.11 0-1.99.89-1.99 2L2 18c0 1.11.89 2 2 2h16c1.11 0 2-.89 2-2V8c0-1.11-.89-2-2-2zm-1 8h-3v3h-2v-3h-3v-2h3V9h2v3h3v2z",
  picked: "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z",
  repo: "M6 3a2 2 0 100 4 2 2 0 000-4zM17 3a2 2 0 100 4 2 2 0 000-4zM6 17a2 2 0 100 4 2 2 0 000-4zM5 7h2v10H5zM16 7h2v1a6 6 0 01-6 6H6v-2h6a4 4 0 004-4V7z",
};
const baseName = (path) => path?.split(/[\\/]/).filter(Boolean).at(-1) || path || "";
function iconNode(kind) {
  const node = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  node.setAttribute("viewBox", "0 0 24 24");
  node.setAttribute("aria-hidden", "true");
  node.classList.add("option-icon");
  const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
  path.setAttribute("d", ICONS[kind]);
  node.append(path);
  return node;
}

export function initTaskDirectory(transport, state, selectedRoom, refresh) {
  const button = document.getElementById("room-directory");
  const dialog = document.getElementById("task-directory");
  const title = document.getElementById("task-directory-title");
  const content = dialog.querySelector(".task-directory-content");
  const error = dialog.querySelector(".error");
  const close = dialog.querySelector("[data-close]");
  let busy = false;
  let target = null;
  let draftMode = null;

  const showError = (message = "") => {
    error.textContent = message;
    error.hidden = !message;
  };
  async function run(action) {
    if (busy) return;
    busy = true;
    dialog.setAttribute("aria-busy", "true");
    showError();
    const controls = [...dialog.querySelectorAll("button, input")];
    controls.forEach((control) => { control.disabled = true; });
    try {
      await action();
    } catch (failure) {
      showError(String(failure));
    } finally {
      controls.forEach((control) => { control.disabled = false; });
      dialog.removeAttribute("aria-busy");
      busy = false;
    }
  }

  function choice(label, subtitle, action, icon = null) {
    const option = element("button", "task-directory-option");
    option.type = "button";
    if (icon) option.append(iconNode(icon));
    const text = element("span", "task-directory-option-text");
    text.append(element("span", "task-directory-option-label", label));
    if (subtitle) text.append(element("small", "", subtitle));
    option.append(text);
    option.addEventListener("click", action);
    return option;
  }

  async function finish({ directory } = {}) {
    if (!directory) return;
    dialog.close();
    await refresh();
  }

  async function selectDraftOrBind(kind, directory, label, branch = null) {
    if (draftMode) {
      draftMode.onSelect(kind === "managed" ? null : { kind, directory, label: label || baseName(directory), branch });
      dialog.close();
      return;
    }
    if (kind === "worktree") {
      await finish(await transport.createTaskWorktree({ room: target.id, directory, branch }));
    } else {
      await finish(await transport.bindTaskDirectory({ room: target.id, kind, directory }));
    }
  }

  function showWorktrees(directory, { primary, worktrees, current }, pickedFolder) {
    title.textContent = "Choose a checkout";
    const existing = worktrees.filter(({ path }) => path !== primary);
    const primaryBranch = worktrees.find(({ path }) => path === primary)?.branch || "main";
    const form = element("form", "task-worktree-form");
    const field = element("label", "chat-setup-field", "New worktree branch");
    const branch = document.createElement("input");
    branch.required = true;
    branch.placeholder = "feature/my-task";
    field.append(branch);
    const create = element("button", "chat-setup-secondary", "Create worktree");
    create.type = "submit";
    form.append(field, create);
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      const name = branch.value.trim();
      if (name) run(() => selectDraftOrBind("worktree", directory, `Worktree · ${name}`, name));
    });
    const back = choice("‹ Back", "", showLocations);
    back.classList.add("back-option");
    back.setAttribute("aria-label", "Back");
    content.replaceChildren(
      choice("Primary checkout", primary, () => run(() => selectDraftOrBind("existing", primary, `Repo · ${primaryBranch}`))),
      ...existing.map(({ path, branch: name }) => choice(
        name ? `Worktree · ${name}` : "Detached worktree", path,
        () => run(() => selectDraftOrBind("existing", path, name ? `Worktree · ${name}` : "Detached worktree")),
      )),
      ...(pickedFolder && directory !== current ? [choice("Use selected directory", directory,
        () => run(() => selectDraftOrBind("existing", directory, baseName(directory))), "picked")] : []),
      form,
      back,
    );
    const currentIndex = existing.findIndex(({ path }) => path === current);
    content.children[currentIndex + 1].focus();
  }

  async function inspect(directory, allowFolder = false) {
    const git = await transport.taskWorktrees(directory);
    if (git) showWorktrees(directory, git, allowFolder);
    else if (allowFolder) await selectDraftOrBind("existing", directory, baseName(directory));
    else showError("This folder is no longer a Git repository.");
  }

  function showLocations() {
    title.textContent = target?.directory ? "Task directory" : "Bind directory";
    const options = [];
    if (draftMode?.current?.directory) {
      options.push(element("p", "task-directory-current", draftMode.current.directory));
    } else if (target?.directory) {
      options.push(element("p", "task-directory-current", target.directory));
      if (!target.directoryMissing) options.push(choice("Open directory", "", () => run(async () => {
        await transport.openTaskDirectory(target.id);
        dialog.close();
      })));
    }
    options.push(
      choice("Choose directory…", "", () => run(async () => {
        const { directory } = await transport.pickTaskDirectory();
        if (directory) await inspect(directory, true);
      }), "folder"),
      choice("Use task directory", "Managed by Tearoom", () => run(() => selectDraftOrBind("managed")), "managed"),
    );
    if (state.recentRepositories?.length) {
      options.push(element("h3", "task-directory-subtitle", "Recent repositories"));
      for (const { root, name } of state.recentRepositories) {
        const project = choice(name, "", () => run(() => inspect(root)), "repo");
        project.title = root;
        options.push(project);
      }
    }
    content.replaceChildren(...options);
    const firstOption = content.querySelector("button");
    if (dialog.open) firstOption.focus();
    else firstOption.autofocus = true;
  }

  button.addEventListener("click", () => {
    target = selectedRoom();
    if (!target) return;
    draftMode = null;
    showError(target.directoryMissing ? MISSING : target.directoryError);
    showLocations();
    dialog.showModal();
  });
  close.addEventListener("click", () => dialog.close());
  dialog.addEventListener("cancel", (event) => { if (busy) event.preventDefault(); });

  return {
    refresh() {
      const room = selectedRoom();
      button.hidden = !state.taskWorkspace || !room || state.selected.root !== state.taskWorkspace.root;
      if (button.hidden) return;
      const path = room.directory;
      const branch = room.directoryBranch || "";
      const name = baseName(path);
      const kind = Object.hasOwn(KINDS, room.directoryKind) ? KINDS[room.directoryKind] : "";
      const text = kind && kind !== "Task directory" ? `${kind} · ${branch || name}` : kind || name;
      button.title = room.directoryError || [path, branch].filter(Boolean).join(" · ");
      // The label span only: the button also carries the chip's inline icon.
      // Missing names the vanished directory; a binding that cannot be read
      // names itself unavailable — the tooltip carries the error either way.
      button.querySelector(".chip-label").textContent =
        room.directoryMissing ? "Directory missing · Locate…"
          : room.directoryError ? "Directory unavailable · Locate…"
          : text || "Bind directory";
      button.classList.toggle("directory-missing", Boolean(room.directoryMissing || room.directoryError));
    },
    openDraft(current, onSelect) {
      target = null;
      draftMode = { current, onSelect };
      showError();
      showLocations();
      dialog.showModal();
    },
  };
}
