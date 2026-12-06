// Desktop coordinator for the Project, Task, and terminal layers.
import { transport } from "./transport.js";
import { createTerminalDrawer } from "./terminal.js";
import { renderBotOnboarding } from "./onboarding.js";
import { renderBotPage } from "./bot-page.js";
import { renderProjectComposer } from "./project-composer.js";
import { renderProjectWorkspace } from "./project-workspace.js";
import { renderTaskComposer } from "./task-composer.js";
import { renderTaskInspector } from "./task-inspector.js";
import { renderRail } from "./rail.js";
import { icon } from "./ui.js";

const byId = (id) => document.getElementById(id);
const app = byId("app");
const gate = byId("onboarding");
const view = byId("workspace-view");
const peek = byId("side-peek");
const drawer = createTerminalDrawer();
document.querySelector(".rail-search-icon")?.append(icon("search", 14));

let data;
let route;
let peekId;
let form;
let request = 0;
let polling = false;
let projectRead;
let taskRead;
let currentViewKey;
let currentPeekKey;
let mutationError = "";

const project = (id) => data?.projects.find((row) => row.id === id);
const task = (id) => data?.projects.flatMap((row) => row.tasks || []).find((row) => row.id === id);
const bot = (id) => data?.bots.find((row) => row.id === id);
const projectRoute = () => route?.kind === "project" || route?.kind === "board";

// The persistent notice carries two lifetimes. A poll failure is wiped by the
// next successful poll; a mutation refusal (reported here by the views) stays
// until the user navigates, closes the peek, or starts another mutation —
// a successful poll must never wipe it.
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

function navigate(kind, id) {
  if (route?.kind !== kind || route.id !== id) {
    drawer.close();
    peekId = null;
    clearMutationNotice();
  }
  route = { kind, id };
  form = null;
  render(true);
  return refresh(true).then(() => { if (kind === "project") focusComposer(); });
}

function focusComposer() {
  const input = view.querySelector("textarea[name='project_message']");
  if (input && !peekId && !form) input.focus();
}

function openTask(id) {
  const parent = task(id)?.projectId;
  if (!parent) return;
  if (route?.id !== parent || !projectRoute()) {
    drawer.close();
    form = null;
    route = { kind: "project", id: parent };
    clearMutationNotice();
  }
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
  queueMicrotask(() => {
    const trigger = id && (view.querySelector(`[data-task-id="${id}"]`) || document.querySelector(`#rail-projects [data-task-id="${id}"]`));
    trigger?.focus();
  });
}

function openCreate(kind, projectId) {
  form = kind;
  drawer.close();
  peekId = null;
  render(true);
  const dismiss = () => { form = null; render(true); };
  if (kind === "bot") {
    renderBotOnboarding(view, {
      cancelable: true, onCancel: dismiss,
      onCreated: async () => { form = null; await refresh(true); },
    });
  } else if (kind === "project") {
    renderProjectComposer(view, data, {
      onCancel: dismiss,
      onCreated: (id) => { form = null; return navigate("project", id); },
    });
  } else {
    const ownProject = project(projectId);
    renderTaskComposer(view, data.projects, {
      projectId: ownProject?.id,
      onCancel: dismiss,
      onCreated: (owner, created) => {
        form = null;
        if (route?.id !== owner || !projectRoute()) route = { kind: "project", id: owner };
        peekId = created.id;
        render(true);
        return refresh(true);
      },
    });
  }
}

function rail() {
  renderRail(data, route, peekId, {
    query: byId("rail-search").value,
    onNavigate: navigate,
    onOpenTask: openTask,
    onOpenBoard: (id) => navigate("board", id),
    rerender: () => render(true),
  });
}

function inspector(id, insidePeek) {
  const saved = taskRead?.id === id ? taskRead : null;
  return renderTaskInspector(saved?.detail || task(id), {
    peek: insidePeek, records: saved?.records, workers: saved?.workers,
    onExpand: (target) => navigate("task", target),
    onClose: closeTask, onProject: (target) => navigate("project", target),
    onTerminal: (worker, name) => drawer.show({ worker }, name),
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
  if (!form) {
    const { kind, id } = route;
    const selected = projectRoute() ? project(id) : kind === "task" ? task(id) : bot(id);
    const read = projectRoute() ? projectRead : kind === "task" ? taskRead : null;
    const relevant = read?.id === id ? read : null;
    const members = kind === "bot" ? data.projects.filter((item) => item.bots.includes(id)) : data.bots;
    const key = JSON.stringify([route, selected, relevant, members]);
    if ((key !== currentViewKey || force) && (force || !interactive(view))) {
      currentViewKey = key;
      const content = kind === "bot"
        ? selected && renderBotPage(selected, members, {
          onRefresh: () => refresh(true), onProject: (target) => navigate("project", target),
        })
        : kind === "task" ? inspector(id, false)
          : selected && renderProjectWorkspace(relevant?.detail || selected, {
            bots: members, view: kind === "board" ? "board" : "thread",
            tasks: selected.tasks || [], records: relevant?.records || [],
            onTask: openTask, onThread: () => navigate("project", id),
            onCreateTask: () => openCreate("task", id), onRefresh: () => refresh(true),
            onTerminal: (targetProject, member, name) => drawer.show({ project: targetProject, bot: member }, name),
            onWakeTerminal: (targetProject, seq, occurrence) => drawer.show({ project: targetProject, wake: { seq, occurrence } }, `Wake e${seq}`),
            onDelete: () => refresh(true), onError: reportMutation,
          });
      const scroll = view.scrollTop;
      view.replaceChildren(...(content ? [content] : []));
      view.scrollTop = scroll;
      view.hidden = false;
    }
  }
  peek.hidden = !peekId || !projectRoute() || Boolean(form);
  if (peek.hidden) {
    currentPeekKey = null;
    peek.replaceChildren();
  } else {
    const relevant = taskRead?.id === peekId ? taskRead : task(peekId);
    const key = JSON.stringify([peekId, relevant]);
    if ((key !== currentPeekKey || force) && (force || !interactive(peek))) {
      currentPeekKey = key;
      const scroll = peek.firstElementChild?.scrollTop || 0;
      peek.replaceChildren(inspector(peekId, true));
      if (peek.firstElementChild) peek.firstElementChild.scrollTop = scroll;
    }
  }
}

function selectSurvivingRoute() {
  const match = projectRoute() ? project(route.id) : route?.kind === "task" ? task(route.id) : bot(route?.id);
  if (match) return;
  const nextProject = data.projects[0];
  route = nextProject ? { kind: "project", id: nextProject.id } : { kind: "bot", id: data.bots[0].id };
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
    const readProject = projectId && Promise.all([
      transport.projectDetail({ project: projectId }),
      transport.projectRecords({ project: projectId, after: 0 }),
    ]);
    const readTask = taskId && Promise.all([
      transport.taskDetail({ task: taskId }),
      transport.taskRecords({ task: taskId, after: 0 }),
      transport.workerList({ task: taskId }),
    ]);
    const [projectResult, taskResult] = await Promise.all([readProject, readTask]);
    if (token !== request) return;
    if (projectResult) projectRead = { id: projectId, detail: projectResult[0], records: projectResult[1].records };
    if (taskResult) taskRead = { id: taskId, detail: taskResult[0], records: taskResult[1].records, workers: taskResult[2].workers };
    if (!mutationError) byId("workspace-notice").hidden = true;
    render(force);
  } catch (error) {
    if (token === request) showError(error);
  }
}

byId("rail-search").addEventListener("input", () => renderRailOnly());
function renderRailOnly() { if (data?.bots.length) rail(); }
byId("add-bot-btn").addEventListener("click", () => openCreate("bot"));
byId("add-project-btn").addEventListener("click", () => openCreate("project"));
const newTask = () => openCreate("task", projectRoute() ? route.id : task(route?.id)?.projectId);
window.addEventListener("keydown", (event) => {
  if (event.defaultPrevented) return;
  if (event.metaKey || event.ctrlKey) {
    if (event.key.toLowerCase() === "k") {
      event.preventDefault();
      byId("rail-search").focus();
    } else if (event.key.toLowerCase() === "n" && data?.projects.length) {
      event.preventDefault();
      newTask();
    }
  } else if (event.key === "Escape") {
    if (drawer.open) drawer.close();
    else if (peekId) closeTask();
    else if (form) { form = null; render(true); }
    else if (route?.kind === "board") navigate("project", route.id);
  }
});
refresh();
setInterval(async () => {
  if (document.hidden || polling) return;
  polling = true;
  try { await refresh(); } finally { polling = false; }
}, 3000);
