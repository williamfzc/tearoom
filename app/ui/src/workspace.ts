// Desktop workspace coordinator in the Outside UI layer.
// Owns navigation, polling, focus handoffs, and the remaining legacy feature hosts.
import { transport } from "./ipc/transport.ts";
import { drawer as terminal } from "./Shell.tsx";
import { renderEmptyHome } from "../onboarding.js";
import { renderBotPage, renderBotSettingsModal } from "../bot-page.js";
import { renderProjectWorkspace } from "../project-workspace.js";
import { renderTaskInspector } from "../task-inspector.js";
import { createElement } from "react";
import { createRoot } from "react-dom/client";
import { WorkspaceRail } from "./features/rail/WorkspaceRail.tsx";
import { startLiveClock } from "../live-state.js";
import { copyText } from "../ui.js";
import { renderWorkspaceSettings } from "../workspace-settings.js";
import { bindWorkspaceNotice } from "../workspace-notice.js";
import { renderCreateModal, type CreateKind } from "./features/createModal";
import type { AgentDto, BotSummary, TaskSummary, WorkspaceSnapshot } from "./ipc/types";
import { readWorkspaceSelection, type ProjectRead, type TaskRead } from "./state/workspace-reads";

type RouteKind = "home" | "settings" | "project" | "bot";
function byId(id: string): HTMLElement {
  const node = document.getElementById(id);
  if (!node) throw new Error(`Tearoom shell is missing #${id}`);
  return node;
}
const showNotice = bindWorkspaceNotice(() => navigate("settings", null));
const app = byId("app");
const view = byId("workspace-view");
const peek = byId("side-peek");
const modalHost = byId("modal-host");
if (!terminal.current) throw new Error("Tearoom terminal host is missing");
const drawer = terminal.current;
const rail = createRoot(byId("workspace-rail"));

let data: WorkspaceSnapshot | undefined;
let route: { kind: RouteKind; id: string | null } = { kind: "home", id: null };
let peekId: string | null = null;
let modal: CreateKind | "bot-settings" | null = null;
let modalFocus: HTMLElement | null = null;
let projectRead: ProjectRead | null = null, taskRead: TaskRead | null = null;
let currentViewKey: string | null = null, currentPeekKey: string | null = null;
let request = 0, polling = false, mutationError = "", lastScrollKey = "";
let agents: AgentDto[] = [];

const project = (id?: string | null) => data?.projects.find((row) => row.id === id);
const allTasks = () => data?.projects.flatMap((row) => row.tasks || []) || [];
const task = (id: string | null) => allTasks().find((row) => row.id === id);
const bot = (id: string | null) => data?.bots.find((row) => row.id === id);

function reportMutation(error: unknown) {
  mutationError = error ? error instanceof Error ? error.message : String(error) : "";
  showNotice(mutationError);
}

function showError(error: unknown) {
  byId("boot-error-text").textContent = error instanceof Error ? error.message : String(error);
  byId("boot-error").hidden = Boolean(data);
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

function navigate(kind: RouteKind, id: string | null) {
  if (route?.kind !== kind || route.id !== id) { drawer.close(); peekId = null; reportMutation(null); }
  closeModal();
  route = { kind, id };
  render(true);
  if (kind === "settings") { view.querySelector("h1")?.focus(); return; }
  return refresh(true).then(() => { if (kind === "bot") focusComposer(); });
}

function focusComposer() {
  const input = view.querySelector<HTMLElement>("[name='project_message']");
  if (input && !peekId && !modal) input.focus();
}

function openTask(id: string) {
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
  if (id) queueMicrotask(() => view.querySelector<HTMLElement>(`[data-task-id="${CSS.escape(id)}"]`)?.focus());
}

function showModal(kind: Exclude<typeof modal, null>, label: string) {
  modal = kind;
  modalFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  app.inert = true;
  modalHost.setAttribute("aria-label", label);
  modalHost.hidden = false;
  modalHost.focus();
}

function openCreate(kind: CreateKind, projectId?: string | null) {
  if (!data) return;
  showModal(kind, `New ${kind}`);
  renderCreateModal(modalHost, kind, data, project(projectId)?.id, {
    onCancel: closeModal,
    onBot: async (created) => { closeModal(); await refresh(true); if (created?.id) void navigate("bot", created.id); },
    onProject: (id) => { closeModal(); return navigate("project", id); },
    onTask: (owner, created) => {
      closeModal();
      if (route.kind !== "project" || route.id !== owner) route = { kind: "project", id: owner };
      peekId = created.id;
      render(true);
      return refresh(true);
    },
  });
}

function openBotSettings(target: BotSummary) {
  showModal("bot-settings", `${target.name} Settings`);
  renderBotSettingsModal(modalHost, target, {
    onCancel: closeModal,
    onSaved: async () => { closeModal(); await refresh(true); },
    onDeleted: async () => { closeModal(); route = { kind: "home", id: null }; await refresh(true); },
  });
}

function inspector(id: string) {
  const saved = taskRead?.id === id ? taskRead : null;
  const item = saved?.detail || task(id);
  return renderTaskInspector(item, {
    projectTitle: project(item && ("project_id" in item ? item.project_id : item.projectId))?.title,
    bots: data?.bots || [],
    records: saved?.records,
    workers: saved?.workers,
    onClose: closeTask,
    onTerminal: (worker: string, name: string) => drawer.show({ worker }, name),
    onDelete: (deletedId: string) => { if (deletedId) peekId = null; return refresh(true); },
    onCopyCli: async (target: TaskSummary) => copyText(target?.joinRecipe || (await transport.taskDetail({ task: target.id }))?.joinRecipe),
    onRefresh: () => refresh(true),
    onError: reportMutation,
  });
}

function interactive(node: HTMLElement) {
  const selected = document.activeElement;
  if (!(selected instanceof HTMLElement)) return false;
  if (selected.matches("[data-composer][data-empty='true']") && selected.dataset.sending !== "true") return false;
  return node.contains(selected) && selected.matches("input, select, textarea, [contenteditable]");
}
function render(force = false) {
  if (!data) return;
  rail.render(createElement(WorkspaceRail, { snapshot: data, selected: route, agents, onNavigate: navigate, onCreate: openCreate }));
  const { kind, id } = route;
  const selectedBot = kind === "bot" ? bot(id) : undefined;
  const selectedProject = kind === "project" ? project(id) : undefined;
  const targetProjectId = kind === "project" ? id : selectedBot?.directProjectId;
  const relevant = projectRead?.id === targetProjectId ? projectRead : null;
  const projectView = selectedProject && relevant?.detail
    ? { ...selectedProject, ...relevant.detail, tasks: selectedProject.tasks }
    : selectedProject;
  const key = kind === "settings" ? `settings:${data.home}` :
    JSON.stringify([route, selectedBot ?? selectedProject, relevant, peekId, data.bots, data.projects.length]);
  if ((key !== currentViewKey || force) && (force || !interactive(view))) {
    currentViewKey = key;
    const prevScroller = view.querySelector("[data-thread-scroll]");
    const prevScrollTop = prevScroller?.scrollTop || 0;
    const restoreComposer = view.querySelector('[name="project_message"]:focus');
    const nearBottom = prevScroller ? prevScroller.scrollHeight - prevScroller.scrollTop - prevScroller.clientHeight < 120 : true;
    const content = kind === "settings" ? renderWorkspaceSettings(data.home, { agents, policy: data.workerPolicy, onRecovered: () => refresh(true) }) : kind === "bot"
      ? renderBotPage(selectedBot, relevant?.detail, {
        records: relevant?.records || [], tasks: allTasks(), agents,
        onTask: openTask,
        onTerminal: (targetProject: string, member: string, name: string) => drawer.show({ project: targetProject, bot: member }, name),
        onWakeTerminal: (targetProject: string, seq: number, occurrence: number) => drawer.show({ project: targetProject, wake: { seq, occurrence } }, `Wake e${seq}`),
        onOpenSettings: openBotSettings,
        onAddBot: () => openCreate("bot"),
        onRefresh: () => refresh(true),
        onError: reportMutation,
      })
      : !projectView
        ? renderEmptyHome(openCreate)
        : renderProjectWorkspace(projectView, {
          bots: data.bots || [], activeTaskId: peekId, tasks: projectView.tasks,
          onTask: openTask, onCreateTask: () => openCreate("task", id),
          onRefresh: () => refresh(true), onDelete: () => refresh(true), onError: reportMutation,
          onCopyCli: async (pid: string) => (await transport.projectDetail({ project: pid }))?.joinRecipe,
        });
    const scroll = view.scrollTop;
    view.replaceChildren(...(content ? [content] : []));
    view.scrollTop = scroll;
    view.hidden = false;
    if (restoreComposer && !modal) view.querySelector<HTMLElement>('[name="project_message"]')?.focus({ preventScroll: true });
    const scroller = view.querySelector("[data-thread-scroll]");
    if (scroller) syncThreadScroll(scroller, targetProjectId || "", relevant?.records?.length || 0, prevScrollTop, nearBottom);
  }
  renderPeek(force);
}
function syncThreadScroll(scroller: Element, id: string, count: number, prevScrollTop: number, nearBottom: boolean) {
  const scrollKey = `${id}:${count}`;
  const changed = scrollKey !== lastScrollKey;
  const switched = lastScrollKey.split(":")[0] !== id;
  lastScrollKey = scrollKey;
  scroller.scrollTop = switched || (changed && nearBottom) ? scroller.scrollHeight : prevScrollTop;
}

function renderPeek(force: boolean) {
  peek.hidden = !peekId;
  if (!peekId) { currentPeekKey = null; delete peek.dataset.taskId; peek.replaceChildren(); return; }
  const relevantPeek = taskRead?.id === peekId ? taskRead : task(peekId);
  const keyPeek = JSON.stringify([peekId, relevantPeek, data?.bots]);
  if ((keyPeek !== currentPeekKey || force) && (force || !interactive(peek))) {
    currentPeekKey = keyPeek;
    const body = peek.querySelector(".peek-scroll") || peek.firstElementChild;
    const scroll = peek.dataset.taskId === peekId ? body?.scrollTop || 0 : 0;
    const close = '[aria-label="Close Task"]', active = document.activeElement;
    const nextControl: Record<string, string> = { task_comment: '[name="task_comment"]', status_reason: '[name="status"]', task_activity: '[name="task_activity"]', task_files: '[name="task_files"]' };
    const focus = peek.dataset.taskId !== peekId || !peek.querySelector(close) || peek.querySelector(close) === active
      ? close : (peek.contains(active) ? nextControl[active?.getAttribute("name") || ""] : null);
    peek.replaceChildren(inspector(peekId));
    peek.dataset.taskId = peekId;
    const nextBody = peek.querySelector(".peek-scroll") || peek.firstElementChild;
    if (nextBody) nextBody.scrollTop = scroll;
    if (focus && !modal && !drawer.open) peek.querySelector<HTMLElement>(focus)?.focus({ preventScroll: true });
  }
}

function selectSurvivingRoute(data: WorkspaceSnapshot) {
  if (route.kind === "settings") return;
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
    if (agentsRes.agents.length) agents = agentsRes.agents;
    data = snapshot;
    byId("boot-error").hidden = true;
    app.hidden = false;
    selectSurvivingRoute(snapshot);
    if (peekId && !task(peekId)) peekId = null;
    const activeProjectId = route.kind === "project" ? route.id : route.kind === "bot" ? bot(route.id)?.directProjectId : null;
    const [projectResult, taskResult] = await readWorkspaceSelection(activeProjectId, peekId);
    if (token !== request) return;
    if (projectResult) projectRead = projectResult;
    if (taskResult) taskRead = taskResult;
    if (!mutationError) showNotice(data.serviceError || "", { recovery: Boolean(data.serviceError) });
    render(force);
  } catch (error) {
    if (token === request) showError(error);
  }
}

modalHost.addEventListener("click", (e) => { if (e.target === modalHost) closeModal(); });
window.addEventListener("keydown", (event) => {
  if (event.defaultPrevented && !(event.key === "Escape" && event.target instanceof Element && event.target.matches("[data-composer]"))) return;
  if (!modal && (event.metaKey || event.ctrlKey) && event.key === "," && data) {
    event.preventDefault();
    navigate("settings", null);
  } else if (!modal && (event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "n" && data?.projects.length) {
    event.preventDefault();
    openCreate("task", route?.kind === "project" ? route.id : data.projects[0]?.id);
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
