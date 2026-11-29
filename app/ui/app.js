// Tearoom face controller: selection by workspace and Room, polling, and sending
// for the local desktop and paired-Mac app.

import { renderRoster, refreshRoster, initMenus } from "./ui.js";
import { MessageList } from "./message-list.js";
import { RoomList, rememberRoom, restoreRoom } from "./room-list.js";
import { Composer } from "./composer.js";
import { createTerminalDrawer } from "./terminal.js";
import { initRoomDelete } from "./room-delete.js";
import { initRoomLink } from "./room-link.js";
import { initRoomRoster } from "./room-roster.js";
import { initRoleSetup } from "./bot-setup.js";
import { initRoomProgress } from "./room-progress.js";
import { initTaskDirectory } from "./task-directory.js";
import { initHome } from "./home.js";
import { transport } from "./transport.js";
import { initGates } from "./gate.js";

const ui = {
  app: document.getElementById("app"),
  empty: document.getElementById("empty"),
  panel: document.getElementById("room-panel"),
  roomName: document.getElementById("room-name"),
  roomRoles: document.getElementById("room-roles"),
  status: document.getElementById("stream-status"),
  records: document.getElementById("records"),
};
const drawer = transport.capabilities.terminal ? createTerminalDrawer(ui.records) : null;
ui.app.classList.toggle("desktop-face", transport.kind === "desktop");
if (transport.kind === "desktop") document.getElementById("rail-title").textContent = "Tasks";
initMenus();
const composer = new Composer({
  composer: document.getElementById("composer"),
  suggestions: document.getElementById("mention-options"),
  selected: document.getElementById("selected-recipients"),
  bar: document.getElementById("recipient-bar"),
  context: document.getElementById("recipient-context"),
  text: document.getElementById("text"),
  error: document.getElementById("compose-error"),
  send: document.getElementById("send"),
});
const state = { workspaces: [], workspacesKey: null, selected: null, request: 0, poll: 0, rolesKey: null, evidence: null, autoOpen: true };
const messages = new MessageList(ui.records, ui.status, isRoleSender, openRolePanel);
const roomList = new RoomList(document.getElementById("rooms"), document.getElementById("room-search"), selectRoom, (root, room, role) => {
  selectRoom(root, room);
  // Without a role the marker reports a missing task directory: focus its control.
  if (role) openRolePanel(role);
  else document.getElementById("room-directory").focus({ preventScroll: true });
});
const refreshRoomProgress = initRoomProgress(transport, () => {
  const room = selectedRoom();
  return room && { ...room, root: state.selected.root };
}, () => composer.author, async () => { await refreshState(); await loadHistory(); });
const taskDirectory = initTaskDirectory(transport, state, selectedRoom, refreshState);
const roomDelete = initRoomDelete(document.getElementById("room-delete"), transport, {
  status: (text) => messages.status(text),
  onDeleted: () => { rememberRoom(null); closeRoom(); refreshState(); },
});
const roomLink = initRoomLink(document.getElementById("room-link"), transport, {
  status: (text) => messages.status(text),
});
const gates = initGates(transport, {
  afterPick: async () => { state.workspacesKey = null; await refreshState(); },
  pickError: (error) => messages.status(error),
  afterConnect: async () => {
    closeRoom();
    composer.clearDrafts(); rememberRoom(null);
    state.autoOpen = true; state.workspacesKey = null;
    gates.showApp();
    await refreshState();
  },
});
initRoleSetup(transport, state, { changed: refreshState });
initRoomRoster(transport, state, { room: selectedRoom, changed: async () => { await refreshState(); composer.focus(); } });
const home = initHome(transport, state, {
  onCreated: (workspace, details) => { openNewRoom(workspace, details); refreshState(); },
  openDirectoryDraft: taskDirectory.openDraft,
  author: () => composer.author,
});
const newTaskBtn = document.getElementById("new-chat");
if (transport.capabilities.create && newTaskBtn) newTaskBtn.addEventListener("click", openHome);
document.addEventListener("keydown", (event) => {
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "n" && transport.capabilities.create && state.taskWorkspace) {
    event.preventDefault(); openHome();
  }
});
function updateIdleSurface() {
  const inRoom = Boolean(state.selected);
  const showHome = !inRoom && Boolean(state.taskWorkspace);
  // New task opens only the task composer; hide it when there is no destination.
  if (newTaskBtn) newTaskBtn.hidden = !transport.capabilities.create || !state.taskWorkspace;
  if (!showHome) ui.app.classList.remove("new-task-open");
  ui.panel.hidden = !inRoom;
  home.element.hidden = !showHome;
  ui.empty.hidden = inRoom || showHome;
  if (showHome) home.render();
}
function openHome() {
  state.autoOpen = false;
  closeRoom();
  ui.app.classList.add("new-task-open");
  rememberRoom(null);
  roomList.render(state.workspaces, state.selected);
  roomList.setTaskView("active"); home.focus();
}
function openNewRoom(workspace, { room, warning, draft }) {
  const current = state.workspaces.find(({ root }) => root === workspace.root);
  if (current) current.rooms = [...(current.rooms ?? []).filter(({ id }) => id !== room.id), room];
  else state.workspaces.push({ ...workspace, rooms: [room] });
  state.poll += 1; // An older workspace read cannot hide the newly created room.
  gates.showApp();
  roomList.clearSearch();
  selectRoom(workspace.root, room);
  if (draft) composer.restoreAssignment(draft); if (warning) composer.error(warning, true);
}
const totalRooms = () => state.workspaces.reduce((sum, workspace) => sum + (workspace.rooms?.length || 0), 0);
function selectedRoom(selection = state.selected) {
  const workspace = selection && state.workspaces.find((w) => w.root === selection.root);
  return workspace?.rooms?.find((room) => room.id === selection.id) || null;
}

function updateComposer(room) {
  const options = state.workspaces.find(({ root }) => root === state.selected.root)?.roleOptions ?? [];
  composer.setRoom(state.selected, room, options);
}
function updateRoomChrome(room) {
  ui.roomName.textContent = room.name;
  // The label span only: the button also carries the chip's inline icon.
  document.querySelector("#room-people .chip-label").textContent =
    state.selected.root === state.taskWorkspace?.root && !room.roles?.length
      ? "Add participants" : "Participants";
  renderRoster(ui.roomRoles, room, drawer ? openRolePanel : null);
  drawer?.updateRoles(room.roles ?? []);
  refreshSelectedRoster();
}
function isRoleSender(author) {
  if (!drawer) return false;
  const room = selectedRoom();
  return Boolean(room?.roles?.includes(author));
}
function openRolePanel(role) {
  if (!state.selected || !drawer) return;
  drawer.show(state.selected.root, state.selected.id, role, selectedRoom()?.roles);
}
async function loadHistory() {
  if (!state.selected) return;
  const { root, id } = state.selected;
  const request = ++state.request;
  const stick =
    ui.records.scrollHeight - ui.records.scrollTop - ui.records.clientHeight < 90;
  try {
    const data = await transport.records(root, id, messages.lastSeq);
    if (state.selected?.id !== id || state.selected?.root !== root || request !== state.request) return;
    for (const record of data.records || []) messages.append(record, composer.author);
    if (!messages.count) messages.showEmpty();
    messages.status("");
    if (state.evidence !== null && messages.jumpTo(state.evidence, true)) state.evidence = null;
    else if (stick) ui.records.scrollTop = ui.records.scrollHeight;
  } catch {
    if (request === state.request) messages.status("Read failed");
  }
}

function selectRoom(root, room, evidence = null) {
  state.autoOpen = false;
  if (state.selected?.root === root && state.selected?.id === room.id) {
    ui.app.classList.add("in-room");
    if (evidence !== null) state.evidence = messages.jumpTo(evidence, true) ? null : evidence;
    return;
  }
  drawer?.close();
  state.selected = { root, id: room.id };
  state.evidence = evidence;
  refreshRoomProgress();
  taskDirectory.refresh();
  rememberRoom(state.selected);
  state.request += 1;
  state.rolesKey = JSON.stringify(room.roles || []);
  messages.reset();
  updateIdleSurface();
  updateRoomChrome(room);
  updateComposer(room);
  roomDelete.target({ root, id: room.id, name: room.name });
  roomLink.target({ root, id: room.id, name: room.name, catalog: root === state.taskWorkspace?.root });
  roomList.render(state.workspaces, state.selected);
  messages.status("Reading…");
  loadHistory();
  ui.app.classList.remove("new-task-open");
  ui.app.classList.add("in-room");
  if (evidence === null) composer.focus();
}
function closeRoom() {
  drawer?.close();
  state.selected = null;
  state.evidence = null;
  refreshRoomProgress();
  taskDirectory.refresh();
  roomDelete.target(null);
  roomLink.target(null);
  composer.setRoom(null);
  state.request += 1;
  messages.reset();
  updateIdleSurface();
  ui.app.classList.remove("in-room", "new-task-open");
}

async function refreshState() {
  const request = ++state.poll;
  // The poll and visibility handler run before pairing too; keep the
  // connect screen up until a token exists.
  if (transport.kind === "remote" && !transport.connected()) {
    gates.showConnect();
    return false;
  }
  let data;
  try {
    data = await transport.listWorkspaces();
  } catch (error) {
    if (request === state.poll) gates.showGate(String(error));
    return false;
  }
  if (request !== state.poll) return false;
  gates.setRecentProjects(data.recentProjects);
  composer.setAuthor(data.actor);
  state.recentRepositories = data.recentRepositories || [];
  state.taskWorkspace = data.taskWorkspace && { ...data.taskWorkspace, catalog: true };
  const projects = Array.isArray(data.workspaces) ? data.workspaces : [];
  const workspaces = state.taskWorkspace ? [state.taskWorkspace, ...projects] : projects;
  ui.app.classList.toggle("task-face", Boolean(state.taskWorkspace));
  ui.empty.querySelector(".empty-hint").textContent = "Select a room";
  const key = JSON.stringify(workspaces);
  if (key !== state.workspacesKey) {
    state.workspacesKey = key;
    state.workspaces = workspaces;
    const room = selectedRoom();
    refreshRoomProgress();
    taskDirectory.refresh();
    // The selected room may have vanished with its workspace.
    if (state.selected && !room) closeRoom();
    if (room) {
      const rolesKey = JSON.stringify(room.roles || []);
      if (rolesKey !== state.rolesKey) {
        state.rolesKey = rolesKey;
        updateRoomChrome(room);
        // Re-read history so label affordances follow the new roster.
        messages.reset();
        loadHistory();
      }
      updateComposer(room);
    }
    roomList.render(state.workspaces, state.selected);
    if (state.autoOpen) restoreRoom(state.workspaces, (root, room) => {
      if (root === state.taskWorkspace?.root && room.progress === "delivered") roomList.setTaskView("history");
      selectRoom(root, room, room.outcome?.seq);
    });
  }
  if (!state.taskWorkspace && state.autoOpen && totalRooms() === 1) {
    const first = state.workspaces.find((w) => w.rooms?.length);
    if (first) selectRoom(first.root, first.rooms[0]);
  }
  updateIdleSurface();
  if (state.taskWorkspace || totalRooms()) gates.showApp();
  else gates.showGate("");
  refreshSelectedRoster();
  return true;
}
function refreshSelectedRoster() {
  const selection = state.selected;
  if (drawer && selection) refreshRoster(ui.roomRoles, selection, () => state.selected === selection,
    (states) => composer.setRoleStates(states));
}

document.getElementById("home-back").addEventListener("click", backToTasks);
document.getElementById("back").addEventListener("click", backToTasks);
function backToTasks() {
  const previous = state.selected;
  closeRoom();
  rememberRoom(null);
  roomList.render(state.workspaces, state.selected);
  if (previous) roomList.focus(previous);
  else newTaskBtn.focus();
}
document.getElementById("composer").addEventListener("tearoom:send", async () => {
  const selection = state.selected;
  if (!selection) return;
  messages.status("Sending…");
  const outcome = await composer.send(selection, loadHistory);
  if (outcome === "sent" || outcome === "warning") refreshState();
  if (state.selected !== selection) return;
  messages.status({ warning: "Saved; collaboration did not start", failed: "Not sent" }[outcome] || "");
});
document.addEventListener("visibilitychange", () => { if (!document.hidden) refreshState().then(() => loadHistory()); });
setInterval(() => { if (!document.hidden) refreshState().then(() => loadHistory()); }, 2500);
(async () => {
  if (transport.kind === "remote" && !transport.connected()) { gates.showConnect(); return; }
  gates.showApp();
  if (transport.kind === "desktop") await transport.bootstrapAgents?.().catch(() => null);
  await refreshState();
  if (state.taskWorkspace && !state.selected) home.focus();
})();
