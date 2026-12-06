// Desktop coordinator for Project, Task, Bot, and the detachable terminal layers.
import { transport } from "./transport.js";
import { createTerminalDrawer } from "./terminal.js";
import { renderBotOnboarding } from "./onboarding.js";
import { renderBotPage } from "./bot-page.js";
import { renderProjectComposer } from "./project-composer.js";
import { renderProjectWorkspace } from "./project-workspace.js";
import { renderTaskComposer } from "./task-composer.js";
import { renderTaskInspector } from "./task-inspector.js";
import { element } from "./ui.js";

const byId = (id) => document.getElementById(id);
const app = byId("app");
const gate = byId("onboarding");
const view = byId("workspace-view");
const peek = byId("side-peek");
const drawer = createTerminalDrawer();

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
const tabs = new Map();

const project = (id) => data?.projects.find((row) => row.id === id);
const task = (id) => data?.projects.flatMap((row) => row.tasks || []).find((row) => row.id === id);
const bot = (id) => data?.bots.find((row) => row.id === id);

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
  return refresh(true);
}

function openTask(id) {
  if (task(id)?.projectId !== route?.id || route?.kind !== "project") {
    const parent = task(id)?.projectId;
    if (!parent) return;
    drawer.close();
    form = null;
    route = { kind: "project", id: parent };
    tabs.set(parent, "tasks");
    clearMutationNotice();
  }
  peekId = id;
  clearMutationNotice();
  render(true);
  return refresh(true);
}

function closeTask() {
  peekId = null;
  clearMutationNotice();
  render(true);
}

function openCreate(kind, projectId) {
  form = kind;
  drawer.close();
  peekId = null;
  render(true);
  const dismiss = () => { form = null; render(true); };
  if (kind === "bot") {
    renderBotOnboarding(view, { cancelable: true, onCancel: dismiss, onCreated: (created) => navigate("bot", created.id) });
  } else if (kind === "project") {
    renderProjectComposer(view, data, { onCancel: dismiss, onCreated: (id) => navigate("project", id) });
  } else {
    const ownProject = project(projectId);
    renderTaskComposer(view, data.projects, {
      projectId: ownProject?.id,
      onCancel: dismiss,
      onCreated: (id) => {
        tabs.set(id, "tasks");
        return navigate("project", id);
      },
    });
  }
}

function railItem(key, id, title, count, select) {
  const row = element("button", "rail-item", title);
  row.type = "button";
  row.dataset[key + "Id"] = id;
  if ((key === route?.kind && route.id === id) || (key === "task" && peekId === id)) row.setAttribute("aria-current", "page");
  if (count) row.append(element("span", key === "bot" ? "rail-meta" : "rail-count-warn", String(count)));
  row.addEventListener("click", select);
  return row;
}

function renderRail() {
  const query = byId("rail-search").value.toLowerCase().trim().replace(/^#/, "");
  const match = (...values) => !query || values.some((value) => String(value ?? "").toLowerCase().includes(query));
  const projects = [];
  for (const item of data?.projects || []) {
    const matchingTasks = query ? (item.tasks || []).filter((row) => match(row.title, row.description, row.number, ...(row.tags || []))) : [];
    if (!match(item.title, item.number) && !matchingTasks.length) continue;
    projects.push(railItem("project", item.id, `#${item.number} ${item.title}`, item.counts?.needsYou, () => navigate("project", item.id)));
    for (const row of matchingTasks) {
      projects.push(railItem("task", row.id, `#${row.number} ${row.title}`, row.needsYou?.length, () => openTask(row.id)));
    }
  }
  byId("rail-projects").replaceChildren(...projects);
  byId("rail-bots").replaceChildren(...(data?.bots || []).filter((item) => match(item.name, item.id)).map((item) =>
    railItem("bot", item.id, item.name, item.activeCount, () => navigate("bot", item.id))));
  byId("new-task-btn").disabled = !data?.projects?.length;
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
  renderRail();
  if (!form) {
    const { kind, id } = route;
    const selected = kind === "project" ? project(id) : kind === "task" ? task(id) : bot(id);
    const read = kind === "project" ? projectRead : kind === "task" ? taskRead : null;
    const relevant = read?.id === id ? read : null;
    const members = kind === "bot" ? data.projects.filter((item) => item.bots.includes(id)) : data.bots;
    const tab = tabs.get(id) || "thread";
    const key = JSON.stringify([route, selected, relevant, members, tab]);
    if ((key !== currentViewKey || force) && (force || !interactive(view))) {
      currentViewKey = key;
      const content = kind === "bot" ? selected && renderBotPage(selected, members, {
        onRefresh: () => refresh(true), onProject: (target) => navigate("project", target),
      }) : kind === "task" ? inspector(id, false) : selected && renderProjectWorkspace(
        relevant?.detail || selected, {
          bots: members, tab, tasks: selected.tasks || [], records: relevant?.records || [],
          onTab: (next) => { tabs.set(id, next); render(true); },
          onTask: openTask, onCreateTask: () => openCreate("task", id),
          onRefresh: () => refresh(true),
          onTerminal: (project, bot, name) => drawer.show({ project, bot }, name),
          onWakeTerminal: (project, seq, occurrence) => drawer.show({ project, wake: { seq, occurrence } }, `Wake e${seq}`),
          onDelete: () => refresh(true),
          onError: reportMutation,
        },
      );
      const scroll = view.scrollTop;
      view.replaceChildren(...(content ? [content] : []));
      view.scrollTop = scroll;
      view.hidden = false;
    }
  }
  peek.hidden = !peekId || route.kind !== "project" || Boolean(form);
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
  const match = route?.kind === "project" ? project(route.id) : route?.kind === "task" ? task(route.id) : bot(route?.id);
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
        renderBotOnboarding(gate, { onCreated: (created) => navigate("bot", created.id) });
      }
      return;
    }
    app.hidden = false;
    gate.hidden = true;
    gate.replaceChildren();
    selectSurvivingRoute();
    if (peekId && !task(peekId)) peekId = null;
    const projectId = route.kind === "project" ? route.id : null;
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

byId("rail-search").addEventListener("input", renderRail);
byId("add-bot-btn").addEventListener("click", () => openCreate("bot"));
byId("add-project-btn").addEventListener("click", () => openCreate("project"));
const newTask = () => openCreate("task", route?.kind === "project" ? route.id : task(route?.id)?.projectId);
byId("new-task-btn").addEventListener("click", newTask);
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
  }
});
refresh();
setInterval(async () => {
  if (document.hidden || polling) return;
  polling = true;
  try { await refresh(); } finally { polling = false; }
}, 3000);
