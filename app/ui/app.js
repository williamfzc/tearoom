// Desktop app coordinator: single-workspace polling, view routing, and in-app Bot/Project/Task creation.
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
  renderRail(els, snapshot, route, railHandlers);
  showPane("task-composer");
  taskComposer.render(proj, snapshot.bots, prefill, snapshot.workspaceTags || []);
}

function openProjectComposer() {
  if (!snapshot?.bots?.length) return;
  route = { kind: "project-composer", id: "new" };
  renderRail(els, snapshot, route, railHandlers);
  showPane("project-composer");

  const head = element("header", "room-head");
  head.append(element("h1", "room-title", "New Project Room"));
  const scroll = element("div", "view-scroll");
  const inner = element("div", "view-inner");
  const form = element("form", "panel-box");
  form.autocomplete = "off";
  const titleIn = Object.assign(document.createElement("input"), { className: "text-input", placeholder: "Project name (e.g. Tearoom, Release v0.5)…" });
  const selected = new Set([snapshot.bots[0].id]);
  let coordinator = snapshot.bots[0].id;
  const rosterRow = element("div", "chip-row");
  const coordRow = element("div", "chip-row");

  const syncChips = () => {
    rosterRow.replaceChildren(...snapshot.bots.map((b) => {
      const on = selected.has(b.id);
      const pill = element("button", "toggle-pill", `@${b.name}`);
      pill.type = "button";
      pill.setAttribute("aria-pressed", String(on));
      pill.addEventListener("click", () => {
        if (on && selected.size > 1) { selected.delete(b.id); if (coordinator === b.id) coordinator = ""; }
        else selected.add(b.id);
        syncChips();
      });
      return pill;
    }));
    const staff = snapshot.bots.filter((b) => selected.has(b.id));
    coordRow.replaceChildren(
      ...["", ...staff.map((b) => b.id)].map((id) => {
        const label = id ? `@${staff.find((b) => b.id === id).name}` : "None";
        const btn = element("button", "toggle-pill", label);
        btn.type = "button";
        btn.setAttribute("aria-pressed", String(coordinator === id));
        btn.addEventListener("click", () => { coordinator = id; syncChips(); });
        return btn;
      }),
    );
  };
  syncChips();

  const errEl = element("p", "error");
  errEl.hidden = true;
  const createBtn = element("button", "primary", "Create Project");
  createBtn.type = "submit";
  const cancelBtn = element("button", "secondary", "Cancel");
  cancelBtn.type = "button";
  cancelBtn.addEventListener("click", () => pickDefaultRoute());
  const actions = element("div", "inline-form");
  actions.append(createBtn, cancelBtn);

  form.append(
    element("span", "field-label", "Project title"), titleIn,
    element("span", "field-label", "Roster (select at least one Bot)"), rosterRow,
    element("span", "field-label", "Coordinator (optional — wakes when child tasks finish)"), coordRow,
    errEl, actions,
  );
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    errEl.hidden = true;
    try {
      const created = await transport.roomCreate({
        title: titleIn.value.trim(), parent: null, bots: [...selected],
        coordinator: coordinator || null, note: null, assignText: null, idempotencyKey: null,
      });
      await refresh(true);
      await openRoute({ kind: "project", id: created.id });
    } catch (err) { errEl.textContent = String(err?.message || err); errEl.hidden = false; }
  });
  inner.append(form); scroll.append(inner);
  els.projectComposer.replaceChildren(head, scroll);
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
  } else if (force && route.kind !== "task-composer" && route.kind !== "project-composer" && route.kind !== "bot-composer") {
    await openRoute(route);
  }
}

els.newTaskBtn.addEventListener("click", () => openTaskComposer(route?.kind === "project" ? route.id : snapshot?.projects?.[0]?.id));
els.addProjectBtn.addEventListener("click", () => openProjectComposer());
els.emptyCreateProject.addEventListener("click", () => openProjectComposer());
els.addBotBtn.addEventListener("click", async () => {
  route = { kind: "bot-composer", id: "new" };
  renderRail(els, snapshot, route, railHandlers);
  showPane("bot-composer");
  await renderBotOnboarding(els.botComposer, {
    cancelable: true,
    onCancel: () => pickDefaultRoute(),
    onCreated: async (bot) => { await refresh(true); await openRoute({ kind: "bot", id: bot.id }); },
  });
});

window.addEventListener("keydown", (e) => {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "n" && snapshot?.projects?.length) {
    e.preventDefault();
    openTaskComposer(route?.kind === "project" ? route.id : snapshot.projects[0].id);
    return;
  }
  const tag = e.target?.tagName;
  const typing = tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || e.target?.isContentEditable;
  if (e.key === "Escape") {
    if (drawer.open) drawer.close();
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

refresh(true).then(() => setInterval(() => refresh(false).catch(() => {}), 2500));
