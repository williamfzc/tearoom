// Desktop app coordinator: single-workspace polling, view routing, and modal-free Bot/Project creation.
import { createBotPage } from "./bot-page.js";
import { renderBotOnboarding } from "./onboarding.js";
import { createProjectView } from "./project-view.js";
import { renderRail } from "./rail.js";
import { createRoomView } from "./room-view.js";
import { createTaskComposer } from "./task-composer.js";
import { createTerminalDrawer } from "./terminal.js";
import { transport } from "./transport.js";
import { element } from "./ui.js";

const els = {
  onboarding: document.getElementById("onboarding"),
  app: document.getElementById("app"),
  botsList: document.getElementById("rail-bots"),
  projectsList: document.getElementById("rail-projects"),
  botPage: document.getElementById("bot-page"),
  projectView: document.getElementById("project-view"),
  roomView: document.getElementById("room-view"),
  taskComposer: document.getElementById("task-composer"),
  emptyStage: document.getElementById("empty-workspace"),
  newTaskBtn: document.getElementById("new-task-btn"),
  addBotBtn: document.getElementById("add-bot-btn"),
  addProjectBtn: document.getElementById("add-project-btn"),
  emptyCreateProject: document.getElementById("empty-create-project"),
};

const drawer = createTerminalDrawer();
let snapshot = null;
let route = null;
let pollTimer = null;

const botPage = createBotPage(els.botPage, {
  onOpenRoom: (id) => openRoute({ kind: "room", id }),
  onRefresh: () => refresh(true),
});

const projectView = createProjectView(els.projectView, {
  onNewTask: (projectId) => openTaskComposer(projectId),
  onOpenRoom: (id) => openRoute({ kind: "room", id }),
  onOpenTerminal: (roomId, botId, roster) => drawer.show(roomId, botId, roster),
  onSend: (roomId, payload) => sendToRoom(roomId, payload),
});

const roomView = createRoomView(els.roomView, {
  onOpenProject: (id) => openRoute({ kind: "project", id }),
  onOpenRoom: (id) => openRoute({ kind: "room", id }),
  onOpenTerminal: (roomId, botId, roster) => drawer.show(roomId, botId, roster),
  onSend: (roomId, payload) => sendToRoom(roomId, payload),
  onRefresh: () => refresh(true),
});

const taskComposer = createTaskComposer(els.taskComposer, {
  onCancel: (projectId) => openRoute({ kind: "project", id: projectId }),
  onCreated: async (roomId) => { await refresh(true); await openRoute({ kind: "room", id: roomId }); },
});

async function sendToRoom(roomId, { text, to, joinIds, idempotencyKey }) {
  if (joinIds?.length) {
    await transport.roomBotsUpdate({ room: roomId, add: joinIds, remove: [], coordinator: null });
  }
  await transport.sendMessage({ room: roomId, text, to, author: null, replyTo: null, progress: null, idempotencyKey });
  await refresh(true);
}

function showPane(name) {
  els.botPage.hidden = name !== "bot";
  els.projectView.hidden = name !== "project";
  els.roomView.hidden = name !== "room";
  els.taskComposer.hidden = name !== "task-composer";
  els.emptyStage.hidden = name !== "empty";
}

function openTaskComposer(projectId) {
  const proj = snapshot?.projects?.find((p) => p.id === projectId) || snapshot?.projects?.[0];
  if (!proj) return createProjectInline();
  route = { kind: "task-composer", id: proj.id };
  renderRail(els, snapshot, route, railHandlers);
  showPane("task-composer");
  taskComposer.render(proj, snapshot.bots);
}

async function createProjectInline() {
  if (!snapshot?.bots?.length) return;
  showPane("empty");
  const card = element("form", "gate-card");
  const titleIn = Object.assign(document.createElement("input"), { className: "text-input", placeholder: "Project title (e.g. Tearoom)" });
  const errEl = element("p", "error");
  errEl.hidden = true;
  const createBtn = element("button", "primary", "Create Project");
  createBtn.type = "submit";
  const cancelBtn = element("button", "secondary", "Cancel");
  cancelBtn.type = "button";
  cancelBtn.addEventListener("click", () => refresh(true));
  const row = element("div", "inline-form");
  row.append(createBtn, cancelBtn);
  card.append(element("h2", "", "New Project Room"), titleIn, errEl, row);
  card.addEventListener("submit", async (e) => {
    e.preventDefault();
    try {
      const created = await transport.roomCreate({
        title: titleIn.value.trim(),
        parent: null,
        bots: [snapshot.bots[0].id],
        coordinator: snapshot.bots[0].id,
        note: null,
        assignText: null,
        idempotencyKey: null,
      });
      await refresh(true);
      await openRoute({ kind: "project", id: created.id });
    } catch (err) { errEl.textContent = String(err?.message || err); errEl.hidden = false; }
  });
  els.emptyStage.replaceChildren(card);
  titleIn.focus();
}

const railHandlers = {
  onOpenBot: (id) => openRoute({ kind: "bot", id }),
  onOpenProject: (id) => openRoute({ kind: "project", id }),
  onOpenRoom: (id) => openRoute({ kind: "room", id }),
};

async function openRoute(next) {
  route = next;
  renderRail(els, snapshot, route, railHandlers);
  if (next.kind === "bot") {
    const bot = snapshot.bots.find((b) => b.id === next.id);
    if (!bot) return pickDefaultRoute();
    showPane("bot");
    await botPage.render(bot);
  } else if (next.kind === "project") {
    const proj = snapshot.projects.find((p) => p.id === next.id);
    if (!proj) return pickDefaultRoute();
    const [detail, recRes] = await Promise.all([
      transport.roomDetail({ room: proj.id }),
      transport.roomRecords({ room: proj.id, after: 0 }),
    ]);
    showPane("project");
    projectView.render(proj, detail, recRes?.records || [], snapshot);
  } else if (next.kind === "room") {
    const [detail, recRes] = await Promise.all([
      transport.roomDetail({ room: next.id }),
      transport.roomRecords({ room: next.id, after: 0 }),
    ]);
    showPane("room");
    roomView.render(detail, recRes?.records || [], snapshot);
  }
}

function pickDefaultRoute() {
  if (snapshot?.projects?.length) return openRoute({ kind: "project", id: snapshot.projects[0].id });
  if (snapshot?.bots?.length) return openRoute({ kind: "bot", id: snapshot.bots[0].id });
  showPane("empty");
}

async function refresh(force = false) {
  snapshot = await transport.workspaceSnapshot();
  if (!snapshot?.initialized || !snapshot.bots?.length) {
    els.app.hidden = true;
    els.onboarding.hidden = false;
    await renderBotOnboarding(els.onboarding, {
      cancelable: false,
      onCreated: async (bot) => { await refresh(true); await openRoute({ kind: "bot", id: bot.id }); },
    });
    return;
  }
  els.onboarding.hidden = true;
  els.app.hidden = false;
  if (!route) return pickDefaultRoute();
  renderRail(els, snapshot, route, railHandlers);

  if (route.kind === "room" && roomView.currentId() === route.id && !force) {
    const [detail, recRes] = await Promise.all([
      transport.roomDetail({ room: route.id }),
      transport.roomRecords({ room: route.id, after: roomView.lastAfter() }),
    ]);
    if (recRes?.records?.length) roomView.appendRecords(recRes.records, detail, snapshot.bots);
  } else if (route.kind === "project" && projectView.currentId() === route.id && !force) {
    const [detail, recRes] = await Promise.all([
      transport.roomDetail({ room: route.id }),
      transport.roomRecords({ room: route.id, after: projectView.lastAfter() }),
    ]);
    if (recRes?.records?.length) projectView.appendRecords(recRes.records, detail, snapshot.bots);
  } else if (force && route.kind !== "task-composer") {
    await openRoute(route);
  }
}

els.newTaskBtn.addEventListener("click", () => openTaskComposer(route?.kind === "project" ? route.id : snapshot?.projects?.[0]?.id));
els.addProjectBtn.addEventListener("click", () => createProjectInline());
els.emptyCreateProject.addEventListener("click", () => createProjectInline());
els.addBotBtn.addEventListener("click", async () => {
  els.app.hidden = true;
  els.onboarding.hidden = false;
  await renderBotOnboarding(els.onboarding, {
    cancelable: true,
    onCancel: () => refresh(true),
    onCreated: async (bot) => { await refresh(true); await openRoute({ kind: "bot", id: bot.id }); },
  });
});

window.addEventListener("keydown", (e) => {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "n" && snapshot?.projects?.length) {
    e.preventDefault();
    openTaskComposer(route?.kind === "project" ? route.id : snapshot.projects[0].id);
  }
});

async function boot() {
  await refresh(true);
  pollTimer = setInterval(() => refresh(false).catch(() => {}), 2500);
}
boot();
