// React desktop workspace in the Outside UI layer.
// Owns navigation, modal selection, and focus transfers between views.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { BotSummary, TaskSummary } from "./ipc/types";
import { WorkspacePanes } from "./components/WorkspacePanes";
import { Icon } from "./components/Icon";
import { WorkspaceDialog } from "./components/WorkspaceDialog";
import { FilePreviewDrawer, type PreviewTarget } from "./components/MediaPreview";
import type { TerminalDrawerHandle } from "./components/TerminalDrawer";
import { WorkspaceRail } from "./features/rail/WorkspaceRail";
import { CreateModal, type CreateKind } from "./features/createModal";
import { BotSchedulesModal } from "./features/bots/BotSchedulesModal";
import { BotSettingsModal } from "./features/bots/BotSettingsModal";
import { BotDirectPage } from "./features/bots/BotDirectPage";
import { ProjectWorkspace } from "./features/projects/ProjectWorkspace";
import { TaskInspector } from "./features/tasks/TaskInspector";
import { WorkspaceSettings } from "./features/settings/WorkspaceSettings";
import { resolveBotThread, useWorkspace, type Route } from "./state/useWorkspace";

type Modal = { kind: CreateKind; projectId?: string } | { kind: "bot-settings"; bot: BotSummary } | { kind: "bot-schedules"; bot: BotSummary };

export const OPEN_POPOVER_SELECTOR = "[data-radix-popper-content-wrapper], .context-menu, .select-menu, .confirm-host, .preview-lightbox";
const OVERLAY_GUARD_SELECTOR = '.floating-menu, .select-menu, .context-menu, .modal-host, .modal-overlay, .confirm-overlay, .preview-lightbox, [role="menu"], [role="listbox"], [data-radix-popper-content-wrapper], .pane-resize';
export const DRAWER_KEEP_SELECTOR = "#terminal-pane, [data-drawer-trigger], .attachment-thumb-btn, .task-link";
const PEEK_KEEP_SELECTOR = "#side-peek, .task-row, .task-link, .rail-item";

export type OverlayDismissTarget = "none" | "preview" | "drawer" | "task";

export function resolveOutsidePointerDismiss(input: {
  button: number; modalOpen: boolean; popoverOpen: boolean;
  previewOpen: boolean; previewFull: boolean; drawerOpen: boolean; taskOpen: boolean;
  matchesTarget(selector: string): boolean;
}): OverlayDismissTarget {
  if (input.button !== 0 || input.modalOpen || input.popoverOpen || input.matchesTarget(OVERLAY_GUARD_SELECTOR)) return "none";
  if ((input.previewOpen || input.drawerOpen) && !input.previewFull) {
    if (input.matchesTarget(DRAWER_KEEP_SELECTOR)) return "none";
    return input.previewOpen ? "preview" : "drawer";
  }
  if (input.taskOpen && !input.matchesTarget(PEEK_KEEP_SELECTOR)) return "task";
  return "none";
}

function focus(selector: string) {
  document.querySelector<HTMLElement>(selector)?.focus({ preventScroll: true });
}

export function Shell() {
  const { snapshot, agents, route, taskId, botThreads, projectRead, taskRead, readError, select, selectBotThread, refresh } = useWorkspace();
  const [modal, setModal] = useState<Modal | null>(null);
  const [actionError, setActionError] = useState("");
  const [previewFile, setPreviewFile] = useState<PreviewTarget | null>(null);
  const [previewFull, setPreviewFull] = useState(false);
  const modalFocus = useRef<HTMLElement | null>(null);
  const drawer = useRef<TerminalDrawerHandle>(null);
  const taskOrigin = useRef<HTMLElement | null>(null);
  const priorRoute = useRef(route);

  const projects = snapshot?.projects ?? [];
  const bots = snapshot?.bots ?? [];
  const tasks = projects.flatMap((project) => project.tasks);
  const activeBot = route.kind === "bot" ? bots.find((bot) => bot.id === route.id) : undefined;
  const activeProject = route.kind === "project" ? projects.find((project) => project.id === route.id) : undefined;
  const activeBotThreadId = activeBot ? resolveBotThread(activeBot, botThreads[activeBot.id]) : undefined;
  const readProjectId = activeBotThreadId ?? activeProject?.id;
  const currentProjectRead = projectRead?.id === readProjectId ? projectRead : null;
  const currentTaskRead = taskRead?.id === taskId ? taskRead : null;
  const activeTask = currentTaskRead?.detail ?? tasks.find((task) => task.id === taskId);
  const taskProjectId = activeTask && ("project_id" in activeTask ? activeTask.project_id : activeTask.projectId);

  function reportError(error: unknown) {
    setActionError(error instanceof Error ? error.message : error ? String(error) : "");
  }

  function openFile(target: PreviewTarget) {
    // Read the current preview directly: state updaters must stay pure (React
    // may invoke them twice in StrictMode), and the drawer side effect belongs
    // outside the updater.
    if (previewFile && previewFile.scope === target.scope && previewFile.id === target.id && previewFile.file === target.file) {
      setPreviewFull(false);
      setPreviewFile(null);
      return;
    }
    drawer.current?.close();
    setPreviewFull(false);
    setPreviewFile(target);
  }

  function navigate(kind: Route["kind"], id: string | null) {
    const changed = route.kind !== kind || route.id !== id;
    if (changed) { drawer.current?.close(); setPreviewFile(null); setPreviewFull(false); setActionError(""); }
    setModal(null);
    select({ kind, id }, changed ? null : taskId);
    if (kind !== "settings") void refresh().then(() => {
      if (kind === "bot") requestAnimationFrame(() => {
        if (!document.querySelector("#modal-host, #side-peek:not([hidden])")) focus('[name="project_message"]');
      });
    });
  }

  function switchBotThread(botId: string, threadId: string) {
    if (activeBot?.id === botId && activeBotThreadId !== threadId) {
      drawer.current?.close();
      if (previewFile?.scope === "project") { setPreviewFile(null); setPreviewFull(false); }
      setActionError("");
    }
    selectBotThread(botId, threadId);
  }

  function openModal(next: Modal) {
    const origin = document.activeElement;
    modalFocus.current = origin instanceof HTMLElement ? origin : null;
    setModal(next);
  }

  function openCreate(kind: CreateKind, projectId?: string | null) {
    openModal({ kind, projectId: projectId ?? undefined });
  }

  function openTask(id: string) {
    const origin = document.activeElement;
    const fromPeek = origin instanceof HTMLElement && Boolean(origin.closest("#side-peek"));
    if (!fromPeek) {
      if (origin instanceof HTMLElement) taskOrigin.current = origin;
      drawer.current?.close();
    }
    setModal(null);
    setPreviewFile(null);
    setPreviewFull(false);
    setActionError("");
    select(route, id);
    void refresh();
  }

  function closeTask() {
    if (previewFile?.scope === "task") { setPreviewFile(null); setPreviewFull(false); }
    select(route, null);
    setActionError("");
    queueMicrotask(() => {
      if (taskOrigin.current?.isConnected) taskOrigin.current.focus({ preventScroll: true });
    });
  }

  const visibleTaskId = activeTask?.id;
  useLayoutEffect(() => {
    if (visibleTaskId && !drawer.current?.open && !previewFile) focus('#side-peek [aria-label="Close Task"]');
  }, [visibleTaskId]);

  useLayoutEffect(() => {
    if (priorRoute.current.kind === route.kind && priorRoute.current.id === route.id) return;
    priorRoute.current = route;
    if (route.kind === "settings") focus("#workspace-view h1");
    const view = document.getElementById("workspace-view");
    if (view) view.scrollTop = 0;
  }, [route]);

  const onKeyRef = useRef<(event: KeyboardEvent) => void>(() => {});
  onKeyRef.current = (event: KeyboardEvent) => {
    // TipTap consumes Escape inside the editor; the workspace still owns dismissal.
    if ((event.defaultPrevented && !(event.key === "Escape" && event.target instanceof Element && event.target.closest("[data-composer]"))) || modal || !snapshot) return;
    if ((event.metaKey || event.ctrlKey) && event.key === ",") {
      event.preventDefault();
      navigate("settings", null);
    } else if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "n" && snapshot.projects.length) {
      event.preventDefault();
      openCreate("task", route.kind === "project" ? route.id : snapshot.projects[0]?.id);
    } else if (event.key === "Escape") {
      if (document.querySelector(OPEN_POPOVER_SELECTOR)) return;
      if (previewFile) { setPreviewFile(null); setPreviewFull(false); }
      else if (drawer.current?.open) drawer.current.close();
      else if (taskId) closeTask();
    }
  };
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => onKeyRef.current(event);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  useEffect(() => {
    const onPointerDown = (event: PointerEvent) => {
      if (!(event.target instanceof Element)) return;
      const target = event.target;
      const dismiss = resolveOutsidePointerDismiss({
        button: event.button,
        modalOpen: Boolean(modal),
        popoverOpen: Boolean(document.querySelector(OPEN_POPOVER_SELECTOR)),
        previewOpen: Boolean(previewFile),
        previewFull,
        drawerOpen: Boolean(drawer.current?.open),
        taskOpen: Boolean(taskId),
        matchesTarget: (selector) => Boolean(target.closest(selector)),
      });
      if (dismiss === "preview") { setPreviewFile(null); setPreviewFull(false); }
      else if (dismiss === "drawer") drawer.current?.close();
      else if (dismiss === "task") closeTask();
    };
    window.addEventListener("pointerdown", onPointerDown);
    return () => window.removeEventListener("pointerdown", onPointerDown);
  }, [modal, previewFile, previewFull, taskId, route]);

  if (!snapshot) return readError ? <div id="boot-error" className="gate">
    <div className="gate-card">
      <h1>Tearoom could not start</h1>
      <p id="boot-error-text" className="error" role="alert">{readError}</p>
    </div>
  </div> : <div className="gate boot-loading">
    <span className="inline-loading"><Icon name="spinner" size={16} className="spin-icon" />Opening Tearoom…</span>
  </div>;

  const notice = actionError || readError || snapshot.serviceError;
  return <>
    <WorkspacePanes drawerRef={drawer} taskId={taskId}
      sidePreview={<FilePreviewDrawer target={previewFile} full={previewFull}
        onToggleFull={() => setPreviewFull((value) => !value)}
        onClose={() => { setPreviewFile(null); setPreviewFull(false); }} />}
      sidePreviewOpen={Boolean(previewFile)}
      sidePreviewFull={previewFull}
      rail={<WorkspaceRail snapshot={snapshot} selected={route} activeTaskId={taskId} agents={agents} onNavigate={navigate} onOpenTask={(projectId, id) => { if (route.kind !== "project" || route.id !== projectId) navigate("project", projectId); openTask(id); }} onCreate={openCreate}
        onBotTerminal={(project, bot, name) => { setPreviewFile(null); setPreviewFull(false); drawer.current?.show({ project, bot }, name); }}
        onOpenBotSchedules={(bot) => { navigate("bot", bot.id); selectBotThread(bot.id, bot.directProjectId); openModal({ kind: "bot-schedules", bot }); }}
        onOpenBotSettings={(bot) => openModal({ kind: "bot-settings", bot })}
        onRefresh={refresh} onError={reportError} />}
      notice={<p id="workspace-notice" className="error workspace-notice" role="alert" hidden={!notice}>
        {notice}
        {!actionError && !readError && snapshot.serviceError && <button type="button" className="workspace-notice-action"
          data-action="open-runtime-recovery" onClick={() => navigate("settings", null)}>Runtime &amp; recovery</button>}
      </p>}
      peek={activeTask && <TaskInspector key={activeTask.id} task={activeTask}
        loading={Boolean(taskId && !currentTaskRead)}
        projectId={taskProjectId}
        projectTitle={projects.find((project) => project.id === taskProjectId)?.title}
        bots={bots} records={currentTaskRead?.records ?? []} workers={currentTaskRead?.workers ?? []}
        waitingWake={("waitingWake" in activeTask ? activeTask.waitingWake : undefined) ?? currentProjectRead?.detail?.openWakes?.find((w) => w.task === activeTask.id || ("waiting_wake_seq" in activeTask && w.seq === activeTask.waiting_wake_seq)) ?? null}
        activeFile={previewFile?.scope === "task" && previewFile.id === activeTask.id ? previewFile.file : null}
        onOpenFile={openFile} tasks={tasks} onTask={openTask}
        onClose={closeTask} onTerminal={(worker, name) => { setPreviewFile(null); setPreviewFull(false); drawer.current?.show({ worker }, name); }}
        onBotTerminal={(project, bot, name) => { setPreviewFile(null); setPreviewFull(false); drawer.current?.show({ project, bot }, name); }}
        onWakeTerminal={(project, seq, occurrence) => { setPreviewFile(null); setPreviewFull(false); drawer.current?.show({ project, wake: { seq, occurrence } }, `Wake e${seq}`); }}
        onDelete={async () => { closeTask(); await refresh(); }}
        onRefresh={refresh} onError={reportError} />}>
      {route.kind === "settings" ? <section className="f6-canvas workspace-settings">
        <WorkspaceSettings path={snapshot.home} agents={agents} policy={snapshot.workerPolicy} onRecovered={refresh} />
      </section> : route.kind === "bot" ? <BotDirectPage key={activeBot?.id} bot={activeBot ?? null}
        activeThreadId={activeBotThreadId}
        onSelectThread={(threadId) => { if (activeBot) switchBotThread(activeBot.id, threadId); }}
        directProject={currentProjectRead?.detail} records={currentProjectRead?.records ?? []}
        loading={Boolean(readProjectId && !currentProjectRead)}
        tasks={tasks} agents={agents} onTask={openTask} onOpenFile={openFile}
        onTerminal={(project, bot, name) => { setPreviewFile(null); setPreviewFull(false); drawer.current?.show({ project, bot }, name); }}
        onWakeTerminal={(project, seq, occurrence) => { setPreviewFile(null); setPreviewFull(false); drawer.current?.show({ project, wake: { seq, occurrence } }, `Wake e${seq}`); }}
        onOpenSchedules={(bot) => {
          if (activeBotThreadId && activeBotThreadId !== bot.directProjectId) switchBotThread(bot.id, bot.directProjectId);
          openModal({ kind: "bot-schedules", bot });
        }}
        onOpenSettings={(bot) => openModal({ kind: "bot-settings", bot })}
        onAddBot={() => openCreate("bot")} onRefresh={refresh} onError={reportError} />
      : activeProject ? <ProjectWorkspace key={activeProject.id} project={activeProject}
        detail={currentProjectRead?.detail} bots={bots} activeTaskId={taskId}
        onTask={openTask} onCreateTask={() => openCreate("task", activeProject.id)}
        onWakeTerminal={(project, seq, occurrence) => { setPreviewFile(null); setPreviewFull(false); drawer.current?.show({ project, wake: { seq, occurrence } }, `Wake e${seq}`); }}
        onRefresh={refresh} onDelete={refresh} onError={reportError} />
      : <section className="f6-canvas workspace-empty">
        <h1 className="room-title">Start your workspace</h1>
        <div className="inline-form">
          <button type="button" className="primary" onClick={() => openCreate("project")}>New Project</button>
          <button type="button" className="secondary" onClick={() => openCreate("bot")}>New Bot</button>
        </div>
      </section>}
    </WorkspacePanes>
    {modal && <WorkspaceDialog label={modal.kind === "bot-settings" ? `${modal.bot.name} Settings` : modal.kind === "bot-schedules" ? `${modal.bot.name} Schedules` : `New ${modal.kind}`}
      returnFocus={modalFocus} onClose={() => setModal(null)}>
      {modal.kind === "bot-settings" ? <BotSettingsModal bot={modal.bot} agents={agents}
        onCancel={() => setModal(null)} onSaved={async () => { setModal(null); await refresh(); }}
        onDeleted={async () => { navigate("empty", null); await refresh(); }} />
      : modal.kind === "bot-schedules" ? <BotSchedulesModal bot={modal.bot}
        wakes={currentProjectRead?.id === modal.bot.directProjectId ? (currentProjectRead.detail.openWakes ?? []) : []}
        agents={agents} workerPolicy={snapshot.workerPolicy} onCancel={() => setModal(null)}
        onWakeTerminal={(project, seq, occurrence) => { setPreviewFile(null); setPreviewFull(false); drawer.current?.show({ project, wake: { seq, occurrence } }, `Wake e${seq}`); }}
        onChanged={refresh} />
      : <CreateModal kind={modal.kind} snapshot={snapshot} projectId={modal.projectId} onCancel={() => setModal(null)}
        onBot={async (created) => { navigate("bot", created.id); }}
        onProject={async (id) => { navigate("project", id); }}
        onTask={async (projectId, created: Pick<TaskSummary, "id">) => {
          setModal(null);
          select({ kind: "project", id: projectId }, created.id);
          await refresh();
        }} />}
    </WorkspaceDialog>}
  </>;
}
