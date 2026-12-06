// Desktop coordinator for the Project, Task, and terminal layers.
import { transport } from "./transport.js";
import { createTerminalDrawer } from "./terminal.js";
import { renderBotOnboarding } from "./onboarding.js";
import { renderBotPage } from "./bot-page.js";
import { renderProjectComposer } from "./project-composer.js";
import { renderProjectWorkspace, setBoardFilter } from "./project-workspace.js";
import { renderTaskComposer } from "./task-composer.js";
import { renderTaskInspector } from "./task-inspector.js";
import { renderRail } from "./rail.js";
import { icon } from "./ui.js";

const byId = (id) => document.getElementById(id);
const app = byId("app");
const gate = byId("onboarding");
const view = byId("workspace-view");
const peek = byId("side-peek");
const modalHost = byId("modal-host");
const drawer = createTerminalDrawer();
document.querySelector(".rail-search-icon")?.append(icon("search", 14));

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
  queueMicrotask(() => (id && (view.querySelector(`[data-task-id="${id}"]`) || document.querySelector(`#rail-needs [data-need-task="${id}"], #rail-projects [data-task-id="${id}"]`)))?.focus());
}

function openCreate(kind, projectId) {
  modal = kind;
  modalHost.hidden = false;
  const dismiss = () => closeModal();
  if (kind === "bot") {
    renderBotOnboarding(modalHost, { cancelable: true, onCancel: dismiss, onCreated: async () => { closeModal(); await refresh(true); } });
  } else if (kind === "project") {
    renderProjectComposer(modalHost, data, { onCancel: dismiss, onCreated: (id) => { closeModal(); return navigate("project", id); } });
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

function rail() {
  renderRail(data, route, peekId, { query: byId("rail-search").value, onNavigate: navigate, onOpenTask: openTask });
}

function inspector(id, insidePeek) {
  const saved = taskRead?.id === id ? taskRead : null;
  const item = saved?.detail || task(id);
  const parent = item && project(item.project_id || item.projectId);
  return renderTaskInspector(item, {
    peek: insidePeek, records: saved?.records, workers: saved?.workers,
    project: parent, projectRecords: projectRead?.id === parent?.id ? projectRead.records : [],
    siblingTasks: parent?.tasks || [],
    onExpand: (target) => navigate("task", target), onNavigateTask: openTask, onJumpToChat: jumpToChat,
    onClose: closeTask, onProject: (target) => navigate("board", target),
    onTerminal: (worker, name) => drawer.show({ worker }, name),
    onDelete: () => {
      if (insidePeek) peekId = null;
      else if (parent) route = { kind: "board", id: parent.id };
      return refresh(true);
    },
    onRefresh: () => refresh(true), onError: reportMutation,
  });
}

function interactive(node) {
  const selected = document.activeElement;
  return node.contains(selected) && selected.matches("input, select, textarea, [contenteditable]");
}

function render(force = false) {
  if (!data?.bots.length || !route) return;
  rail();
  const { kind, id } = route;
  const selected = projectRoute() ? project(id) : kind === "task" ? task(id) : bot(id);
  const read = projectRoute() ? projectRead : kind === "task" ? taskRead : null;
  const relevant = read?.id === id ? read : null;
  const members = kind === "bot" ? data.projects.filter((item) => item.bots.includes(id)) : data.bots;
  const key = JSON.stringify([route, selected, relevant, members, peekId]);
  if ((key !== currentViewKey || force) && (force || !interactive(view))) {
    currentViewKey = key;
    const prevScroller = view.querySelector("[data-thread-scroll]");
    const prevScrollTop = prevScroller?.scrollTop || 0;
    const nearBottom = prevScroller ? prevScroller.scrollHeight - prevScroller.scrollTop - prevScroller.clientHeight < 120 : true;
    const content = kind === "bot"
      ? selected && renderBotPage(selected, members, {
        onRefresh: () => refresh(true), onProject: (target) => navigate("project", target), onTask: openTask,
      })
      : kind === "task" ? inspector(id, false)
        : selected && renderProjectWorkspace(relevant?.detail || selected, {
          bots: members, view: kind === "board" ? "board" : "thread", activeTaskId: peekId,
          tasks: selected.tasks || [], records: relevant?.records || [],
          onTask: openTask, onThread: () => { projectViews.set(id, "project"); return navigate("project", id); },
          onOpenBoard: (targetId, filter) => { projectViews.set(targetId, "board"); if (filter) setBoardFilter(targetId, filter); return navigate("board", targetId); },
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
    if (scroller) {
      const scrollKey = `${id}:${relevant?.records?.length || 0}`;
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
  }
  peek.hidden = !peekId || !projectRoute();
  if (peek.hidden) {
    currentPeekKey = null;
    peek.replaceChildren();
  } else {
    const relevantPeek = taskRead?.id === peekId ? taskRead : task(peekId);
    const keyPeek = JSON.stringify([peekId, relevantPeek, projectRead?.records?.length || 0]);
    if ((keyPeek !== currentPeekKey || force) && (force || !interactive(peek))) {
      currentPeekKey = keyPeek;
      const body = peek.querySelector(".peek-scroll") || peek.firstElementChild;
      const scroll = body?.scrollTop || 0;
      peek.replaceChildren(inspector(peekId, true));
      const nextBody = peek.querySelector(".peek-scroll") || peek.firstElementChild;
      if (nextBody) nextBody.scrollTop = scroll;
    }
  }
}

function selectSurvivingRoute() {
  const match = projectRoute() ? project(route.id) : route?.kind === "task" ? task(route.id) : bot(route?.id);
  if (match) return;
  const nextProject = data.projects[0];
  const nextKind = nextProject && ((nextProject.tasks || []).length > 0 ? "board" : "project");
  route = nextProject ? { kind: nextKind, id: nextProject.id } : { kind: "bot", id: data.bots[0].id };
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
    if (!data.bots.length) {
      app.hidden = true;
      gate.hidden = false;
      if (!gate.firstElementChild) {
        renderBotOnboarding(gate, {
          firstRun: true,
          onCreated: (projectId) => { gate.replaceChildren(); return navigate("project", projectId); },
        });
      }
      return;
    }
    app.hidden = false;
    gate.hidden = true;
    gate.replaceChildren();
    selectSurvivingRoute();
    if (peekId && !task(peekId)) peekId = null;
    const projectId = projectRoute() ? route.id : null;
    const taskId = route.kind === "task" ? route.id : peekId;
    const [projectResult, taskResult] = await Promise.all([
      projectId && Promise.all([transport.projectDetail({ project: projectId }), transport.projectRecords({ project: projectId, after: 0 })]),
      taskId && Promise.all([transport.taskDetail({ task: taskId }), transport.taskRecords({ task: taskId, after: 0 }), transport.workerList({ task: taskId })]),
    ]);
    if (token !== request) return;
    if (projectResult) projectRead = { id: projectId, detail: projectResult[0], records: projectResult[1].records };
    if (taskResult) taskRead = { id: taskId, detail: taskResult[0], records: taskResult[1].records, workers: taskResult[2].workers };
    if (!mutationError) byId("workspace-notice").hidden = true;
    render(force);
  } catch (error) {
    if (token === request) showError(error);
  }
}

byId("rail-search").addEventListener("input", () => { if (data?.bots.length) rail(); });
byId("add-bot-btn").addEventListener("click", () => openCreate("bot"));
byId("add-project-btn").addEventListener("click", () => openCreate("project"));
modalHost.addEventListener("click", (e) => { if (e.target === modalHost) closeModal(); });
const newTask = () => openCreate("task", projectRoute() ? route.id : task(route?.id)?.projectId);
window.addEventListener("keydown", (event) => {
  if (event.defaultPrevented) return;
  if (event.metaKey || event.ctrlKey) {
    if (event.key.toLowerCase() === "k") { event.preventDefault(); byId("rail-search").focus(); }
    else if (event.key.toLowerCase() === "n" && data?.projects.length) { event.preventDefault(); newTask(); }
  } else if (event.key === "Escape") {
    if (modal) closeModal();
    else if (drawer.open) drawer.close();
    else if (peekId) closeTask();
    else if (route?.kind === "board") navigate("project", route.id);
  }
});
refresh();
setInterval(async () => {
  if (document.hidden || polling) return;
  polling = true;
  try { await refresh(); } finally { polling = false; }
}, 3000);
