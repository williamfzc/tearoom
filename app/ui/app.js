// Desktop coordinator for the Project, Task, Bot, and terminal layers.
import { transport } from "./transport.js";
import { createTerminalDrawer } from "./terminal.js";
import { renderBotOnboarding } from "./onboarding.js";
import { renderBotPage } from "./bot-page.js";
import { renderProjectComposer } from "./project-composer.js";
import { renderProjectWorkspace } from "./project-workspace.js";
import { renderTaskComposer } from "./task-composer.js";
import { renderTaskInspector } from "./task-inspector.js";
import { renderRail } from "./rail.js";
import { element } from "./ui.js";

const byId = (id) => document.getElementById(id);
const app = byId("app");
const view = byId("workspace-view");
const peek = byId("side-peek");
const modalHost = byId("modal-host");
const drawer = createTerminalDrawer();

let data, route, peekId, modal, projectRead, taskRead, currentViewKey, currentPeekKey;
let request = 0, polling = false, mutationError = "", lastScrollKey = "", highlighted = null;
const projectViews = new Map();

const project = (id) => data?.projects.find((row) => row.id === id);
const task = (id) => data?.projects.flatMap((row) => row.tasks || []).find((row) => row.id === id);
const bot = (id) => data?.bots.find((row) => row.id === id);
const projectRoute = () => route?.kind === "project" || route?.kind === "board";

function reportMutation(error) {
  mutationError = error ? String(error?.message || error) : "";
  const notice = byId("workspace-notice");
  notice.textContent = mutationError;
  notice.hidden = !mutationError;
}

function clearMutationNotice() {
  if (mutationError) reportMutation(null);
}

function showError(error) {
  const bootError = byId("boot-error");
  byId("boot-error-text").textContent = String(error?.message || error);
  bootError.hidden = Boolean(data);
  if (data) {
    mutationError = "";
    const notice = byId("workspace-notice");
    notice.textContent = String(error?.message || error);
    notice.hidden = false;
  }
}

function closeModal() {
  if (!modal) return;
  modal = null;
  modalHost.hidden = true;
  modalHost.replaceChildren();
}

function navigate(kind, id) {
  if (kind === "project") kind = projectViews.get(id) || ((project(id)?.tasks || []).length > 0 ? "board" : "project");
  if (highlighted && (kind !== "project" || highlighted.projectId !== id)) highlighted = null;
  if (route?.kind !== kind || route.id !== id) { drawer.close(); peekId = null; clearMutationNotice(); }
  closeModal();
  route = { kind, id };
  render(true);
  return refresh(true).then(() => { if (kind === "project") focusComposer(); });
}

function jumpToChat(projectId, seq) {
  projectViews.set(projectId, "project");
  highlighted = seq ? { projectId, seq } : null;
  peekId = null;
  return navigate("project", projectId);
}

function focusComposer() {
  const input = view.querySelector("textarea[name='project_message']");
  if (input && !peekId && !modal) input.focus();
}

function openTask(id) {
  const parent = task(id)?.projectId;
  if (!parent) return;
  if (route?.id !== parent || !projectRoute()) {
    drawer.close();
    route = { kind: "board", id: parent };
    projectViews.set(parent, "board");
    clearMutationNotice();
  }
  closeModal();
  peekId = id;
  clearMutationNotice();
  render(true);
  return refresh(true);
}

function closeTask() {
  const id = peekId;
  peekId = null;
  clearMutationNotice();
  render(true);
  queueMicrotask(() => (id && view.querySelector(`[data-task-id="${id}"]`))?.focus());
}

function openCreate(kind, projectId) {
  modal = kind;
  modalHost.hidden = false;
  const dismiss = () => closeModal();
  if (kind === "bot") {
    renderBotOnboarding(modalHost, { onCancel: dismiss, onCreated: async () => { closeModal(); await refresh(true); } });
  } else if (kind === "project") {
    renderProjectComposer(modalHost, data, {
      onCancel: dismiss,
      onNeedBot: () => openCreate("bot"),
      onCreated: (id) => { closeModal(); return navigate("project", id); },
    });
  } else {
    renderTaskComposer(modalHost, data.projects, {
      projectId: project(projectId)?.id,
      onCancel: dismiss,
      onCreated: (owner, created) => {
        closeModal();
        if (route?.id !== owner || !projectRoute()) route = { kind: "board", id: owner };
        peekId = created.id;
        render(true);
        return refresh(true);
      },
    });
  }
}

function renderEmptyHome(snapshot) {
  const page = element("section", "f6-canvas home-empty");
  const hasBots = Boolean(snapshot?.bots?.length);
  const btn = (label, cls, kind) => Object.assign(element("button", cls, label), { type: "button", onclick: () => openCreate(kind) });
  const actions = element("div", "inline-form");
  actions.append(btn(hasBots ? "New Project" : "New Bot", "primary", hasBots ? "project" : "bot"));
  if (hasBots) actions.append(btn("New Bot", "secondary", "bot"));
  page.append(
    element("h1", "room-title", hasBots ? "No projects yet" : "Tearoom"),
    element("p", "muted", hasBots ? "Create a Project to start dispatching work." : "No projects or bots yet. Create a Bot to get started."),
    actions,
  );
  return page;
}

function inspector(id) {
  const saved = taskRead?.id === id ? taskRead : null;
  const item = saved?.detail || task(id);
  const parent = item && project(item.project_id || item.projectId);
  return renderTaskInspector(item, {
    records: saved?.records, workers: saved?.workers,
    project: parent, projectRecords: projectRead?.id === parent?.id ? projectRead.records : [],
    onJumpToChat: jumpToChat, onClose: closeTask,
    onTerminal: (worker, name) => drawer.show({ worker }, name),
    onDelete: () => { peekId = null; return refresh(true); },
    onRefresh: () => refresh(true), onError: reportMutation,
  });
}

function interactive(node) {
  const selected = document.activeElement;
  return node.contains(selected) && selected.matches("input, select, textarea, [contenteditable]");
}

function render(force = false) {
  if (!data || !route) return;
  renderRail(data, route, peekId, { onNavigate: navigate });
  const { kind, id } = route;
  const selected = projectRoute() ? project(id) : kind === "bot" ? bot(id) : null;
  const read = projectRoute() ? projectRead : null;
  const relevant = read?.id === id ? read : null;
  const members = kind === "bot" ? data.projects.filter((item) => item.bots.includes(id)) : data.bots;
  const key = JSON.stringify([route, selected, relevant, members, peekId, data.bots.length, data.projects.length]);
  if ((key !== currentViewKey || force) && (force || !interactive(view))) {
    currentViewKey = key;
    const prevScroller = view.querySelector("[data-thread-scroll]");
    const prevScrollTop = prevScroller?.scrollTop || 0;
    const nearBottom = prevScroller ? prevScroller.scrollHeight - prevScroller.scrollTop - prevScroller.clientHeight < 120 : true;
    const content = kind === "bot"
      ? renderBotPage(selected, members, {
        bots: data.bots, onRefresh: () => refresh(true), onProject: (target) => navigate("project", target),
        onSelectBot: (target) => navigate("bot", target), onAddBot: () => openCreate("bot"),
      })
      : kind === "home"
        ? renderEmptyHome(data)
        : selected && renderProjectWorkspace(relevant?.detail || selected, {
          bots: members, view: kind === "board" ? "board" : "thread", activeTaskId: peekId,
          tasks: selected.tasks || [], records: relevant?.records || [],
          onTask: openTask, onThread: () => { projectViews.set(id, "project"); return navigate("project", id); },
          onOpenBoard: (targetId) => { projectViews.set(targetId, "board"); return navigate("board", targetId); },
          onCreateTask: () => openCreate("task", id), onRefresh: () => refresh(true),
          onTerminal: (targetProject, member, name) => drawer.show({ project: targetProject, bot: member }, name),
          onWakeTerminal: (targetProject, seq, occurrence) => drawer.show({ project: targetProject, wake: { seq, occurrence } }, `Wake e${seq}`),
          onDelete: () => refresh(true), onError: reportMutation,
        });
    const scroll = view.scrollTop;
    view.replaceChildren(...(content ? [content] : []));
    view.scrollTop = scroll;
    view.hidden = false;
    const scroller = view.querySelector("[data-thread-scroll]");
    if (scroller) syncThreadScroll(scroller, id, relevant?.records?.length || 0, prevScrollTop, nearBottom);
  }
  renderPeek(force);
}

function syncThreadScroll(scroller, id, count, prevScrollTop, nearBottom) {
  const scrollKey = `${id}:${count}`;
  const changed = scrollKey !== lastScrollKey;
  const switchedProject = lastScrollKey.split(":")[0] !== id;
  lastScrollKey = scrollKey;
  const target = highlighted?.projectId === id && scroller.querySelector(`[data-seq="${highlighted.seq}"]`);
  if (target) {
    target.classList.add("record-highlight");
    if (changed || switchedProject) target.scrollIntoView({ block: "center" });
  } else {
    scroller.scrollTop = switchedProject || (changed && nearBottom) ? scroller.scrollHeight : prevScrollTop;
  }
}

function renderPeek(force) {
  peek.hidden = !peekId || !projectRoute();
  if (peek.hidden) { currentPeekKey = null; peek.replaceChildren(); return; }
  const relevantPeek = taskRead?.id === peekId ? taskRead : task(peekId);
  const keyPeek = JSON.stringify([peekId, relevantPeek, projectRead?.records?.length || 0]);
  if ((keyPeek !== currentPeekKey || force) && (force || !interactive(peek))) {
    currentPeekKey = keyPeek;
    const body = peek.querySelector(".peek-scroll") || peek.firstElementChild;
    const scroll = body?.scrollTop || 0;
    peek.replaceChildren(inspector(peekId));
    const nextBody = peek.querySelector(".peek-scroll") || peek.firstElementChild;
    if (nextBody) nextBody.scrollTop = scroll;
  }
}

function selectSurvivingRoute() {
  if (route?.kind === "bot") {
    if (!bot(route.id)) route = { kind: "bot", id: data.bots[0]?.id || null };
    return;
  }
  if (projectRoute() && project(route.id)) return;
  if (route?.kind === "home" && !data.projects.length) return;
  const nextProject = data.projects[0];
  if (nextProject) {
    const nextKind = (nextProject.tasks || []).length > 0 ? "board" : "project";
    route = { kind: nextKind, id: nextProject.id };
  } else {
    route = { kind: "home", id: null };
  }
  drawer.close();
  peekId = null;
}

async function refresh(force = false) {
  const token = ++request;
  try {
    const snapshot = await transport.snapshot();
    if (token !== request) return;
    data = snapshot;
    byId("boot-error").hidden = true;
    app.hidden = false;
    selectSurvivingRoute();
    if (peekId && !task(peekId)) peekId = null;
    const projectId = projectRoute() ? route.id : null;
    const [projectResult, taskResult] = await Promise.all([
      projectId && Promise.all([transport.projectDetail({ project: projectId }), transport.projectRecords({ project: projectId, after: 0 })]),
      peekId && Promise.all([transport.taskDetail({ task: peekId }), transport.taskRecords({ task: peekId, after: 0 }), transport.workerList({ task: peekId })]),
    ]);
    if (token !== request) return;
    if (projectResult) projectRead = { id: projectId, detail: projectResult[0], records: projectResult[1].records };
    if (taskResult) taskRead = { id: peekId, detail: taskResult[0], records: taskResult[1].records, workers: taskResult[2].workers };
    if (!mutationError) byId("workspace-notice").hidden = true;
    render(force);
  } catch (error) {
    if (token === request) showError(error);
  }
}

byId("rail-bots-btn").addEventListener("click", () => navigate("bot", data?.bots?.[0]?.id || null));
byId("add-project-btn").addEventListener("click", () => openCreate("project"));
modalHost.addEventListener("click", (e) => { if (e.target === modalHost) closeModal(); });
window.addEventListener("keydown", (event) => {
  if (event.defaultPrevented) return;
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "n" && data?.projects.length) {
    event.preventDefault();
    openCreate("task", projectRoute() ? route.id : data.projects[0].id);
  } else if (event.key === "Escape") {
    if (modal) closeModal();
    else if (drawer.open) drawer.close();
    else if (peekId) closeTask();
    else if (route?.kind === "board") { projectViews.set(route.id, "project"); navigate("project", route.id); }
  }
});
refresh();
setInterval(async () => {
  if (document.hidden || polling) return;
  polling = true;
  try { await refresh(); } finally { polling = false; }
}, 3000);
