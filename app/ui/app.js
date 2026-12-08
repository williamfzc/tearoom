// Desktop coordinator for decoupled Projects, Bots Direct Chat, Task Side Peek, and terminal drawer.
import { transport } from "./transport.js";
import { createTerminalDrawer } from "./terminal.js";
import { renderBotOnboarding, renderEmptyHome } from "./onboarding.js";
import { renderBotPage, renderBotSettingsModal } from "./bot-page.js";
import { renderProjectComposer } from "./project-composer.js";
import { renderProjectWorkspace } from "./project-workspace.js";
import { renderTaskComposer } from "./task-composer.js";
import { renderTaskInspector } from "./task-inspector.js";
import { renderRail } from "./rail.js";
import { startLiveClock } from "./live-state.js";
import { copyText } from "./ui.js";
import { renderWorkspaceSettings } from "./workspace-settings.js";
import { bindWorkspaceNotice } from "./workspace-notice.js";
const byId = (id) => document.getElementById(id);
const showNotice = bindWorkspaceNotice(() => navigate("settings", null));
const app = byId("app");
const view = byId("workspace-view");
const peek = byId("side-peek");
const modalHost = byId("modal-host");
const drawer = createTerminalDrawer();

let data, route, peekId, modal, modalFocus, projectRead, taskRead, currentViewKey, currentPeekKey;
let request = 0, polling = false, mutationError = "", lastScrollKey = "", agents = [];

const project = (id) => data?.projects.find((row) => row.id === id);
const allTasks = () => data?.projects.flatMap((row) => row.tasks || []) || [];
const task = (id) => allTasks().find((row) => row.id === id);
const bot = (id) => data?.bots.find((row) => row.id === id);

function reportMutation(error) {
  mutationError = error ? String(error?.message || error) : "";
  showNotice(mutationError);
}

function showError(error) {
  const bootError = byId("boot-error");
  byId("boot-error-text").textContent = String(error?.message || error);
  bootError.hidden = Boolean(data);
  if (data) reportMutation(error);
}

function closeModal() {
  if (!modal) return;
  modal = null;
  modalHost.hidden = true;
  modalHost.replaceChildren();
  app.inert = false;
  modalFocus?.focus();
  modalFocus = null;
}

function navigate(kind, id) {
  if (route?.kind !== kind || route.id !== id) { drawer.close(); peekId = null; reportMutation(null); }
  closeModal();
  route = { kind, id };
  render(true);
  if (kind === "settings") { view.querySelector("h1")?.focus(); return; }
  return refresh(true).then(() => { if (kind === "bot") focusComposer(); });
}

function focusComposer() {
  const input = view.querySelector("[name='project_message']");
  if (input && !peekId && !modal) input.focus();
}

function openTask(id) {
  if (!task(id)) return;
  closeModal();
  peekId = id;
  reportMutation(null);
  render(true);
  return refresh(true);
}

function closeTask() {
  const id = peekId;
  peekId = null;
  reportMutation(null);
  render(true);
  queueMicrotask(() => (id && view.querySelector(`[data-task-id="${id}"]`))?.focus());
}

function showModal(kind, label) {
  modal = kind;
  modalFocus = document.activeElement;
  app.inert = true;
  modalHost.setAttribute("aria-label", label);
  modalHost.hidden = false;
  modalHost.focus();
}

function openCreate(kind, projectId) {
  showModal(kind, `New ${kind}`);
  const dismiss = () => closeModal();
  if (kind === "bot") {
    renderBotOnboarding(modalHost, {
      onCancel: dismiss,
      onCreated: async (created) => { closeModal(); await refresh(true); if (created?.id) navigate("bot", created.id); },
    });
  } else if (kind === "project") {
    renderProjectComposer(modalHost, data, {
      onCancel: dismiss,
      onCreated: (id) => { closeModal(); return navigate("project", id); },
    });
  } else {
    renderTaskComposer(modalHost, data.projects, {
      bots: data.bots || [],
      projectId: project(projectId)?.id,
      onCancel: dismiss,
      onCreated: (owner, created) => {
        closeModal();
        if (route?.kind !== "project" || route?.id !== owner) route = { kind: "project", id: owner };
        peekId = created.id;
        render(true);
        return refresh(true);
      },
    });
  }
}

function openBotSettings(target) {
  showModal("bot-settings", `${target.name} Settings`);
  renderBotSettingsModal(modalHost, target, {
    onCancel: closeModal,
    onSaved: async () => { closeModal(); await refresh(true); },
    onDeleted: async () => { closeModal(); route = { kind: "home", id: null }; await refresh(true); },
  });
}

function inspector(id) {
  const saved = taskRead?.id === id ? taskRead : null;
  const item = saved?.detail || task(id);
  return renderTaskInspector(item, {
    projectTitle: project(item?.project_id ?? item?.projectId)?.title,
    bots: data?.bots || [],
    records: saved?.records,
    workers: saved?.workers,
    onClose: closeTask,
    onTerminal: (worker, name) => drawer.show({ worker }, name),
    onDelete: (deletedId) => { if (deletedId) peekId = null; return refresh(true); },
    onCopyCli: async (target) => copyText(target?.joinRecipe || (await transport.taskDetail({ task: target.id }))?.joinRecipe),
    onRefresh: () => refresh(true),
    onError: reportMutation,
  });
}

function interactive(node) {
  const selected = document.activeElement;
  if (selected.matches("[data-composer][data-empty='true']") && selected.dataset.sending !== "true") return false;
  return node.contains(selected) && selected.matches("input, select, textarea, [contenteditable]");
}
function render(force = false) {
  if (!data || !route) return;
  renderRail(data, route, peekId, { onNavigate: navigate, agents });
  const { kind, id } = route;
  const selected = kind === "project" ? project(id) : kind === "bot" ? bot(id) : null;
  const targetProjectId = kind === "project" ? id : selected?.directProjectId;
  const relevant = projectRead?.id === targetProjectId ? projectRead : null;
  const projectView = kind === "project" && relevant?.detail
    ? { ...selected, ...relevant.detail, tasks: selected?.tasks || [] }
    : selected;
  const key = kind === "settings" ? `settings:${data.home}` :
    JSON.stringify([route, selected, relevant, peekId, data.bots, data.projects.length]);
  if ((key !== currentViewKey || force) && (force || !interactive(view))) {
    currentViewKey = key;
    const prevScroller = view.querySelector("[data-thread-scroll]");
    const prevScrollTop = prevScroller?.scrollTop || 0;
    const restoreComposer = view.querySelector('[name="project_message"]:focus');
    const nearBottom = prevScroller ? prevScroller.scrollHeight - prevScroller.scrollTop - prevScroller.clientHeight < 120 : true;
    const content = kind === "settings" ? renderWorkspaceSettings(data.home, { agents, policy: data.workerPolicy, onRecovered: () => refresh(true) }) : kind === "bot"
      ? renderBotPage(selected, relevant?.detail, {
        records: relevant?.records || [], tasks: allTasks(), agents,
        onTask: openTask,
        onTerminal: (targetProject, member, name) => drawer.show({ project: targetProject, bot: member }, name),
        onWakeTerminal: (targetProject, seq, occurrence) => drawer.show({ project: targetProject, wake: { seq, occurrence } }, `Wake e${seq}`),
        onOpenSettings: openBotSettings,
        onAddBot: () => openCreate("bot"),
        onRefresh: () => refresh(true),
        onError: reportMutation,
      })
      : kind === "home" || !selected
        ? renderEmptyHome(openCreate)
        : renderProjectWorkspace(projectView, {
          bots: data.bots || [], activeTaskId: peekId, tasks: selected.tasks || [],
          onTask: openTask, onCreateTask: () => openCreate("task", id),
          onRefresh: () => refresh(true), onDelete: () => refresh(true), onError: reportMutation,
          onCopyCli: async (pid) => (await transport.projectDetail({ project: pid }))?.joinRecipe,
        });
    const scroll = view.scrollTop;
    view.replaceChildren(...(content ? [content] : []));
    view.scrollTop = scroll;
    view.hidden = false;
    if (restoreComposer && !modal) view.querySelector('[name="project_message"]')?.focus({ preventScroll: true });
    const scroller = view.querySelector("[data-thread-scroll]");
    if (scroller) syncThreadScroll(scroller, targetProjectId || "", relevant?.records?.length || 0, prevScrollTop, nearBottom);
  }
  renderPeek(force);
}
function syncThreadScroll(scroller, id, count, prevScrollTop, nearBottom) {
  const scrollKey = `${id}:${count}`;
  const changed = scrollKey !== lastScrollKey;
  const switched = lastScrollKey.split(":")[0] !== id;
  lastScrollKey = scrollKey;
  scroller.scrollTop = switched || (changed && nearBottom) ? scroller.scrollHeight : prevScrollTop;
}

function renderPeek(force) {
  peek.hidden = !peekId;
  if (peek.hidden) { currentPeekKey = null; delete peek.dataset.taskId; peek.replaceChildren(); return; }
  const relevantPeek = taskRead?.id === peekId ? taskRead : task(peekId);
  const keyPeek = JSON.stringify([peekId, relevantPeek, data?.bots]);
  if ((keyPeek !== currentPeekKey || force) && (force || !interactive(peek))) {
    currentPeekKey = keyPeek;
    const body = peek.querySelector(".peek-scroll") || peek.firstElementChild;
    const scroll = peek.dataset.taskId === peekId ? body?.scrollTop || 0 : 0;
    const close = '[aria-label="Close Task"]', active = document.activeElement;
    const nextControl = { task_comment: '[name="task_comment"]', status_reason: '[name="status"]', task_activity: '[name="task_activity"]', task_files: '[name="task_files"]' };
    const focus = peek.dataset.taskId !== peekId || !peek.querySelector(close) || peek.querySelector(close) === active
      ? close : (peek.contains(active) ? nextControl[active.getAttribute("name")] : null);
    peek.replaceChildren(inspector(peekId));
    peek.dataset.taskId = peekId;
    const nextBody = peek.querySelector(".peek-scroll") || peek.firstElementChild;
    if (nextBody) nextBody.scrollTop = scroll;
    if (focus && !modal && !drawer.open) peek.querySelector(focus)?.focus({ preventScroll: true });
  }
}

function selectSurvivingRoute() {
  if (route?.kind === "settings") return;
  if (route?.kind === "bot") {
    if (!bot(route.id)) route = data.bots[0] ? { kind: "bot", id: data.bots[0].id } : { kind: "home", id: null };
    return;
  }
  if (route?.kind === "project" && project(route.id)) return;
  if (data.projects[0]) route = { kind: "project", id: data.projects[0].id };
  else if (data.bots[0]) route = { kind: "bot", id: data.bots[0].id };
  else route = { kind: "home", id: null };
  drawer.close();
  peekId = null;
}

async function refresh(force = false) {
  const token = ++request;
  try {
    const [snapshot, agentsRes] = await Promise.all([
      transport.snapshot(),
      agents.length ? Promise.resolve({ agents }) : transport.agents().catch(() => ({ agents: [] })),
    ]);
    if (token !== request) return;
    if (agentsRes?.agents?.length) agents = agentsRes.agents;
    data = snapshot;
    byId("boot-error").hidden = true;
    app.hidden = false;
    selectSurvivingRoute();
    if (peekId && !task(peekId)) peekId = null;
    const activeProjectId = route.kind === "project" ? route.id : route.kind === "bot" ? bot(route.id)?.directProjectId : null;
    const [projectResult, taskResult] = await Promise.all([
      activeProjectId && (route.kind === "bot" || route.kind === "project")
        ? Promise.all([transport.projectDetail({ project: activeProjectId }), transport.projectRecords({ project: activeProjectId, after: 0 })])
        : null,
      peekId && Promise.all([transport.taskDetail({ task: peekId }), transport.taskRecords({ task: peekId, after: 0 }), transport.workerList({ task: peekId })]),
    ]);
    if (token !== request) return;
    if (projectResult) projectRead = { id: activeProjectId, detail: projectResult[0], records: projectResult[1].records };
    if (taskResult) taskRead = { id: peekId, detail: taskResult[0], records: taskResult[1].records, workers: taskResult[2].workers };
    if (!mutationError) showNotice(data.serviceError || "", { recovery: Boolean(data.serviceError) });
    render(force);
  } catch (error) {
    if (token === request) showError(error);
  }
}

byId("add-project-btn").addEventListener("click", () => openCreate("project"));
byId("add-bot-btn").addEventListener("click", () => openCreate("bot"));
byId("workspace-settings-button").addEventListener("click", () => navigate("settings", null));
modalHost.addEventListener("click", (e) => { if (e.target === modalHost) closeModal(); });
window.addEventListener("keydown", (event) => {
  if (event.defaultPrevented && !(event.key === "Escape" && event.target.matches?.("[data-composer]"))) return;
  if (!modal && (event.metaKey || event.ctrlKey) && event.key === "," && data) {
    event.preventDefault();
    navigate("settings", null);
  } else if (!modal && (event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "n" && data?.projects.length) {
    event.preventDefault();
    openCreate("task", route?.kind === "project" ? route.id : data.projects[0].id);
  } else if (event.key === "Escape") {
    if (modal) closeModal();
    else if (drawer.open) drawer.close();
    else if (peekId) closeTask();
  }
});
window.addEventListener("error", (event) => showError(event.error || event.message));
window.addEventListener("unhandledrejection", (event) => showError(event.reason));
startLiveClock();
refresh();
setInterval(async () => {
  if (document.hidden || polling) return;
  polling = true;
  try { await refresh(); } finally { polling = false; }
}, 3000);
