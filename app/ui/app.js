// Desktop app coordinator: single-workspace polling, view routing, tab strip, rail search, and in-app creation.
import { createBotPage } from "./bot-page.js";
import { renderBotOnboarding } from "./onboarding.js";
import { renderProjectComposer } from "./project-composer.js";
import { createProjectView } from "./project-view.js";
import { renderRail } from "./rail.js";
import { createRoomView } from "./room-view.js";
import { createTabStrip } from "./tabs.js";
import { createTaskComposer } from "./task-composer.js";
import { createTerminalDrawer } from "./terminal.js";
import { transport } from "./transport.js";

const els = {
  onboarding: document.getElementById("onboarding"),
  app: document.getElementById("app"),
  railSearch: document.getElementById("rail-search"),
  openTabs: document.getElementById("open-tabs"),
  botsList: document.getElementById("rail-bots"),
  projectsList: document.getElementById("rail-projects"),
  botPage: document.getElementById("bot-page"),
  botComposer: document.getElementById("bot-composer"),
  projectView: document.getElementById("project-view"),
  projectComposer: document.getElementById("project-composer"),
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
let railQuery = "";
let refreshing = false;
let lastChromeKey = "";

function showBootError(err) {
  const gate = document.getElementById("boot-error");
  const text = document.getElementById("boot-error-text");
  if (!gate || !text) return;
  els.app.hidden = true;
  els.onboarding.hidden = true;
  text.textContent = String(err?.message || err || "unknown startup error");
  gate.hidden = false;
}
window.addEventListener("error", (e) => { if (els.app.hidden && els.onboarding.hidden) showBootError(e.message || e.error); });
window.addEventListener("unhandledrejection", (e) => { if (els.app.hidden && els.onboarding.hidden) showBootError(e.reason); });

const tabs = createTabStrip(els.openTabs, {
  onSelect: (next) => openRoute(next),
  onEmpty: () => pickDefaultRoute(),
});

const botPage = createBotPage(els.botPage, {
  onOpenRoom: (id) => openRoute({ kind: "room", id }),
  onCreateProject: () => openProjectComposer(),
  onNewTask: (projectId) => openTaskComposer(projectId),
  onRefresh: () => refresh(true),
});

const projectView = createProjectView(els.projectView, {
  onNewTask: (projectId) => openTaskComposer(projectId),
  onOpenRoom: (id) => openRoute({ kind: "room", id }),
  onOpenTerminal: (roomId, botId, roster) => drawer.show(roomId, botId, roster),
  onSend: (roomId, payload) => sendToRoom(roomId, payload),
  onRefresh: () => refresh(true),
});

const roomView = createRoomView(els.roomView, {
  onOpenProject: (id) => openRoute({ kind: "project", id }),
  onOpenRoom: (id) => openRoute({ kind: "room", id }),
  onOpenTerminal: (roomId, botId, roster) => drawer.show(roomId, botId, roster),
  onDuplicateTask: (detail, records) => duplicateTask(detail, records),
  onSend: (roomId, payload) => sendToRoom(roomId, payload),
  onRefresh: () => refresh(true),
});

const taskComposer = createTaskComposer(els.taskComposer, {
  onCancel: (projectId) => openRoute({ kind: "project", id: projectId }),
  onCreated: async (roomId) => { await refresh(true); await openRoute({ kind: "room", id: roomId }); },
});

async function sendToRoom(roomId, { text, to, joinIds, idempotencyKey }) {
  if (joinIds?.length) {
    await transport.roomUpdate({ room: roomId, addBots: joinIds });
  }
  await transport.sendMessage({ room: roomId, text, to, author: null, replyTo: null, progress: null, idempotencyKey });
  await refresh(true);
}

function duplicateTask(detail, records) {
  const first = records?.[0]?.content;
  const note = typeof first === "string" ? first : (first?.text || "");
  openTaskComposer(detail.parent, {
    title: detail.title ? `${detail.title} (copy)` : "",
    bots: (detail.roster || []).map((m) => m.id),
    tags: detail.tags || [],
    note,
  });
}

function showPane(name) {
  if (name !== "room" && name !== "project" && drawer.open) drawer.close();
  els.botPage.hidden = name !== "bot";
  els.botComposer.hidden = name !== "bot-composer";
  els.projectView.hidden = name !== "project";
  els.projectComposer.hidden = name !== "project-composer";
  els.roomView.hidden = name !== "room";
  els.taskComposer.hidden = name !== "task-composer";
  els.emptyStage.hidden = name !== "empty";
}

function openTaskComposer(projectId, prefill = null) {
  const proj = snapshot?.projects?.find((p) => p.id === projectId) || snapshot?.projects?.[0];
  if (!proj) return openProjectComposer();
  route = { kind: "task-composer", id: proj.id };
  renderChrome();
  showPane("task-composer");
  taskComposer.render(proj, snapshot.bots, prefill, snapshot.workspaceTags || []);
}

function openProjectComposer() {
  if (!snapshot?.bots?.length) return;
  route = { kind: "project-composer", id: "new" };
  renderChrome();
  showPane("project-composer");
  renderProjectComposer(els.projectComposer, snapshot, {
    onCancel: () => pickDefaultRoute(),
    onCreated: async (id) => { await refresh(true); await openRoute({ kind: "project", id }); },
  });
}

const railHandlers = {
  onOpenBot: (id) => openRoute({ kind: "bot", id }),
  onOpenProject: (id) => openRoute({ kind: "project", id }),
  onOpenRoom: (id) => openRoute({ kind: "room", id }),
};

function renderChrome(force = true) {
  const key = JSON.stringify([route, railQuery, snapshot?.bots?.map((b) => [b.id, b.name, b.activeCount, b.needsYouCount]), snapshot?.projects?.map((p) => [p.id, p.title, p.needsYou, p.counts, p.active.map((t) => [t.id, t.title, t.progress, t.needsYou]), p.history.length])]);
  if (!force && key === lastChromeKey) return;
  lastChromeKey = key;
  renderRail(els, snapshot, route, railHandlers, railQuery);
  tabs.render(snapshot, route);
}

async function openRoute(next) {
  if (drawer.open && drawer.context?.room !== next.id) drawer.close();
  route = next;
  tabs.record(next);
  renderChrome();
  if (next.kind === "bot") {
    const bot = snapshot.bots.find((b) => b.id === next.id);
    if (!bot) return pickDefaultRoute();
    showPane("bot");
    await botPage.render(bot, snapshot);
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
  route = { kind: "empty", id: "empty" };
  showPane("empty");
}

async function refresh(force = false) {
  if (refreshing && !force) return;
  if (!force && document.hidden) return;
  refreshing = true;
  try {
    snapshot = await transport.workspaceSnapshot();
    els.newTaskBtn.disabled = !snapshot?.projects?.length;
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
    if (!route) return await pickDefaultRoute();
    renderChrome(force);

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
    } else if (force && route.kind !== "task-composer" && route.kind !== "project-composer" && route.kind !== "bot-composer") {
      await openRoute(route);
    }
  } finally {
    refreshing = false;
  }
}

els.railSearch?.addEventListener("input", () => {
  railQuery = els.railSearch.value;
  renderRail(els, snapshot, route, railHandlers, railQuery);
});
els.newTaskBtn.addEventListener("click", () => openTaskComposer(route?.kind === "project" ? route.id : snapshot?.projects?.[0]?.id));
els.addProjectBtn.addEventListener("click", () => openProjectComposer());
els.emptyCreateProject.addEventListener("click", () => openProjectComposer());
els.addBotBtn.addEventListener("click", async () => {
  route = { kind: "bot-composer", id: "new" };
  renderChrome();
  showPane("bot-composer");
  await renderBotOnboarding(els.botComposer, {
    cancelable: true,
    onCancel: () => pickDefaultRoute(),
    onCreated: async (bot) => { await refresh(true); await openRoute({ kind: "bot", id: bot.id }); },
  });
});

window.addEventListener("keydown", (e) => {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    els.railSearch?.focus();
    els.railSearch?.select();
    return;
  }
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "n" && snapshot?.projects?.length) {
    e.preventDefault();
    openTaskComposer(route?.kind === "project" ? route.id : snapshot.projects[0].id);
    return;
  }
  const tag = e.target?.tagName;
  const typing = tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || e.target?.isContentEditable;
  if (e.key === "Escape") {
    if (e.target === els.railSearch && railQuery) {
      railQuery = "";
      els.railSearch.value = "";
      renderRail(els, snapshot, route, railHandlers, "");
    } else if (drawer.open) drawer.close();
    else if (route?.kind === "project" && !typing) projectView.clearFilters();
    return;
  }
  if (typing || e.metaKey || e.ctrlKey || e.altKey) return;
  const k = e.key.toLowerCase();
  if ((k === "f" || e.key === "/") && route?.kind === "project") {
    e.preventDefault();
    projectView.focusFilter();
  } else if (k === "l") {
    if (route?.kind === "room") { e.preventDefault(); roomView.toggleTags(); }
    else if (route?.kind === "project") { e.preventDefault(); projectView.toggleTags(); }
  }
});

refresh(true)
  .then(() => setInterval(() => refresh(false).catch(() => {}), 2500))
  .catch((err) => showBootError(err));
