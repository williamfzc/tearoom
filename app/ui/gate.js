// Startup errors, explicit legacy project selection, and phone pairing.
// The phone pairs
// with the Mac using the address and code printed by `tearoom collab pair`.
// The app controller supplies the hooks that run once a gate is passed.

export function initGates(transport, hooks) {
  const ids = {
    app: "app", gate: "gate", gateHint: "gate-hint", gateError: "gate-error",
    pick: "pick", addProject: "add-project", emptyOpenProject: "empty-open-project",
    reconnect: "reconnect", connect: "connect",
    connectForm: "connect-form", connectAddress: "connect-address", connectCode: "connect-code",
    connectError: "connect-error", connectSubmit: "connect-submit",
  };
  const els = Object.fromEntries(Object.entries(ids).map(([key, id]) => [key, document.getElementById(id)]));
  const gateRecent = document.getElementById("gate-recent");
  const dialog = document.getElementById("project-picker");
  let recentKey = "";
  let opening = false;

  async function openProject(open, errorNode) {
    if (opening) return;
    opening = true;
    if (errorNode) errorNode.hidden = true;
    try {
      const result = await open();
      if (!result.root) return;
      if (dialog.open) dialog.close();
      await hooks.afterPick();
    } catch (error) {
      if (errorNode) {
        errorNode.textContent = String(error);
        errorNode.hidden = false;
      } else if (els.gate.hidden) hooks.pickError(String(error));
      else showGate(String(error));
    } finally {
      opening = false;
    }
  }

  function setRecentProjects(projects) {
    if (transport.kind !== "desktop") return;
    const recent = Array.isArray(projects) ? projects : [];
    const key = JSON.stringify(recent);
    if (key === recentKey) return;
    recentKey = key;
    gateRecent.hidden = !recent.length;
    for (const section of [gateRecent, dialog]) {
      const list = section.querySelector(".recent-project-list");
      list.replaceChildren(...recent.map(({ root, name }) => {
        const button = document.createElement("button");
        button.type = "button";
        button.textContent = name;
        button.title = root;
        button.addEventListener("click", () => openProject(() => transport.openWorkspace(root), section.querySelector(".error")));
        return button;
      }));
    }
  }

  const showGate = (message, hasWorkspace = false) => {
    els.gateError.textContent = message || "";
    els.gateError.hidden = !message;
    els.pick.hidden = transport.kind !== "desktop";
    els.gate.querySelector("#gate-new-chat").hidden = transport.kind !== "desktop" || !hasWorkspace;
    els.reconnect.hidden = transport.kind !== "remote";
    els.gateHint.textContent =
      transport.kind === "remote"
        ? message
          ? "The phone could not read the paired workspace. Tearoom keeps trying; check the Mac's service."
          : "Your Mac’s project has no rooms yet. Start a chat on the Mac."
        : message
          ? "Tearoom could not load the task list."
          : hasWorkspace
            ? "Create a task with your saved Bots."
            : gateRecent.hidden
              ? "Open a Tearoom project or set up Bots in a new folder."
              : "Choose a recent project or open a folder.";
    els.app.hidden = true;
    els.gate.hidden = false;
  };

  const showConnect = () => {
    els.app.hidden = true;
    els.gate.hidden = true;
    els.reconnect.hidden = true;
    els.connect.hidden = false;
  };

  // One authority for "the face is usable": every gate path that succeeds
  // comes back through here, so a recovered poll cannot leave the app hidden.
  const showApp = () => {
    els.gate.hidden = true;
    els.connect.hidden = true;
    els.app.hidden = false;
  };

  const pickProject = (error) => openProject(() => transport.pickWorkspace(), error);
  els.addProject.hidden = !transport.capabilities.pick;
  els.addProject.addEventListener("click", () => {
    if (gateRecent.hidden) pickProject();
    else dialog.showModal();
  });
  // The empty task list offers the same picker one click closer to first use.
  els.emptyOpenProject.addEventListener("click", () => els.addProject.click());
  els.pick.addEventListener("click", () => pickProject());
  document.getElementById("browse-project").addEventListener("click", () => pickProject(dialog.querySelector(".error")));

  // A revoked token or a changed Mac must not leave the phone on a dead gate:
  // forget the pairing and return to the address/code screen.
  els.reconnect.addEventListener("click", () => {
    transport.disconnect?.();
    showConnect();
  });

  if (transport.savedAddress) els.connectAddress.value = transport.savedAddress();
  els.connectForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    els.connectError.textContent = "";
    els.connectError.hidden = true;
    els.connectSubmit.disabled = true;
    try {
      await transport.pair(els.connectAddress.value, els.connectCode.value);
      hooks.afterConnect();
    } catch (error) {
      els.connectError.textContent = String(error);
      els.connectError.hidden = false;
    } finally {
      els.connectSubmit.disabled = false;
    }
  });

  return { showApp, showGate, showConnect, setRecentProjects };
}
