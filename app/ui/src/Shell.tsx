// React desktop workspace in the Outside UI layer.
// Owns multi-host navigation, modal selection, and focus transfers between views.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { transport } from "./ipc/transport";
import { LOCAL_HOST_KEY, LOCAL_HOST_LABEL, scopedKey, type HostKey } from "./ipc/hosts";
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
import { combineHosts, hostStatusLabel, type CombinedNeed } from "./state/hostDirectory";
import { DRAWER_KEEP_SELECTOR, OPEN_POPOVER_SELECTOR, resolveOutsidePointerDismiss, type OverlayDismissTarget } from "./state/overlayDismiss";
import { useWorkspace, type Route } from "./state/useWorkspace";
import { resolveBotThread } from "./state/workspace-reads";

export { DRAWER_KEEP_SELECTOR, OPEN_POPOVER_SELECTOR, resolveOutsidePointerDismiss, type OverlayDismissTarget };

type Modal =
  | { kind: CreateKind; projectId?: string; hostKey?: HostKey }
  | { kind: "bot-settings"; bot: BotSummary; hostKey: HostKey }
  | { kind: "bot-schedules"; bot: BotSummary; hostKey: HostKey };

function focus(selector: string) {
  document.querySelector<HTMLElement>(selector)?.focus({ preventScroll: true });
}

export function Shell({ terminalAccess = true }: { terminalAccess?: boolean }) {
  const {
    hostKey, hosts, activeHostEntry, localSnapshot, snapshot, agents, route, taskId,
    botThreads, projectRead, taskRead, readError, select, selectBotThread, refresh, retryConnection,
  } = useWorkspace();
  const [modal, setModal] = useState<Modal | null>(null);
  const [actionError, setActionError] = useState("");
  const [recoveryRequest, setRecoveryRequest] = useState(0);
  const [previewFile, setPreviewFile] = useState<PreviewTarget | null>(null);
  const [previewFull, setPreviewFull] = useState(false);
  const [railCollapsed, setRailCollapsed] = useState(() => {
    try { return localStorage.getItem("tearoom.workspace-rail.collapsed") === "1"; } catch { return false; }
  });
  const updateRailCollapsed = (next: boolean) => {
    setRailCollapsed(next);
    try { localStorage.setItem("tearoom.workspace-rail.collapsed", next ? "1" : "0"); } catch { /* Preference only. */ }
  };
  const modalFocus = useRef<HTMLElement | null>(null);
  const drawer = useRef<TerminalDrawerHandle>(null);
  const taskOrigin = useRef<HTMLElement | null>(null);
  const priorView = useRef({ hostKey, kind: route.kind, id: route.id });

  const isMultiHost = hosts.length > 1;
  const activeHostLabel = isMultiHost ? activeHostEntry?.label : undefined;
  const projects = snapshot?.projects ?? [];
  const bots = snapshot?.bots ?? [];
  const tasks = projects.flatMap((project) => project.tasks);
  const activeBot = route.kind === "bot" ? bots.find((bot) => bot.id === route.id) : undefined;
  const activeProject = route.kind === "project" ? projects.find((project) => project.id === route.id) : undefined;
  const activeBotThreadId = activeBot ? resolveBotThread(activeBot, botThreads[scopedKey(hostKey, activeBot.id)]) : undefined;
  const readProjectId = activeBotThreadId ?? activeProject?.id;
  const currentProjectRead = projectRead?.hostKey === hostKey && projectRead?.id === readProjectId ? projectRead : null;
  const currentTaskRead = taskRead?.hostKey === hostKey && taskRead?.id === taskId ? taskRead : null;
  const activeTask = currentTaskRead?.detail ?? tasks.find((task) => task.id === taskId);
  const taskProjectId = activeTask && ("project_id" in activeTask ? activeTask.project_id : activeTask.projectId);

  function reportError(error: unknown) { setActionError(error instanceof Error ? error.message : error ? String(error) : ""); }
  function closePreview() { setPreviewFile(null); setPreviewFull(false); }
  function openFile(target: PreviewTarget) {
    if (previewFile && previewFile.scope === target.scope && previewFile.id === target.id && previewFile.file === target.file) return closePreview();
    drawer.current?.close(); setPreviewFull(false); setPreviewFile(target);
  }
  function navigate(kind: Route["kind"], id: string | null, nextHostKey?: HostKey) {
    const targetHost = nextHostKey ?? hostKey;
    const changed = hostKey !== targetHost || route.kind !== kind || route.id !== id;
    if (changed) { drawer.current?.close(); closePreview(); setActionError(""); if (kind !== "settings") setRecoveryRequest(0); }
    setModal(null);
    select({ kind, id }, changed ? null : taskId, targetHost);
    if (kind !== "settings") void refresh().then(() => {
      if (kind === "bot") requestAnimationFrame(() => {
        if (!document.querySelector("#modal-host, #side-peek:not([hidden])")) focus('[name="project_message"]');
      });
    });
  }
  function switchBotThread(botId: string, threadId: string) {
    if (activeBot?.id === botId && activeBotThreadId !== threadId) {
      drawer.current?.close(); if (previewFile?.scope === "project") closePreview(); setActionError("");
    }
    selectBotThread(botId, threadId, hostKey);
  }
  function openModal(next: Modal) {
    const origin = document.activeElement;
    modalFocus.current = origin instanceof HTMLElement ? origin : null;
    setModal(next);
  }
  function openCreate(kind: CreateKind, projectId?: string | null, pinnedHostKey?: HostKey) {
    openModal({ kind, projectId: projectId ?? undefined, hostKey: pinnedHostKey });
  }
  function openTask(id: string) {
    const origin = document.activeElement;
    if (!(origin instanceof HTMLElement && origin.closest("#side-peek"))) {
      if (origin instanceof HTMLElement) taskOrigin.current = origin;
      drawer.current?.close();
    }
    setModal(null); closePreview(); setActionError(""); select(route, id, hostKey); void refresh();
  }
  function openTaskOnHost(projectId: string, id: string, nextHostKey?: HostKey) {
    const targetHost = nextHostKey ?? hostKey;
    if (targetHost === hostKey && route.kind === "project" && route.id === projectId) return openTask(id);
    const origin = document.activeElement;
    if (origin instanceof HTMLElement && !origin.closest("#side-peek")) taskOrigin.current = origin;
    drawer.current?.close(); closePreview(); setModal(null); setActionError("");
    select({ kind: "project", id: projectId }, id, targetHost); void refresh();
  }
  function openNeed(need: CombinedNeed) {
    if (need.kind === "bot") { navigate("bot", need.id, need.hostKey); if (need.threadId) selectBotThread(need.id, need.threadId, need.hostKey); }
    else if (need.kind === "task" && need.projectId) openTaskOnHost(need.projectId, need.id, need.hostKey);
    else navigate("project", need.id, need.hostKey);
  }
  function closeTask() {
    if (previewFile?.scope === "task") closePreview();
    select(route, null, hostKey); setActionError("");
    queueMicrotask(() => { if (taskOrigin.current?.isConnected) taskOrigin.current.focus({ preventScroll: true }); });
  }

  const visibleTaskId = activeTask?.id;
  useLayoutEffect(() => {
    if (visibleTaskId && !drawer.current?.open && !previewFile) focus('#side-peek [aria-label="Close Task"]');
  }, [visibleTaskId]);

  useLayoutEffect(() => {
    if (priorView.current.hostKey === hostKey && priorView.current.kind === route.kind && priorView.current.id === route.id) return;
    priorView.current = { hostKey, kind: route.kind, id: route.id };
    if (route.kind === "settings") focus("#workspace-view h1");
    const view = document.getElementById("workspace-view");
    if (view) view.scrollTop = 0;
  }, [hostKey, route]);

  const onKeyRef = useRef<(event: KeyboardEvent) => void>(() => {});
  onKeyRef.current = (event: KeyboardEvent) => {
    if ((event.defaultPrevented && !(event.key === "Escape" && event.target instanceof Element && event.target.closest("[data-composer]"))) || modal || (!snapshot && !localSnapshot)) return;
    if ((event.metaKey || event.ctrlKey) && event.key === ",") {
      event.preventDefault();
      navigate("settings", null);
    } else if ((event.metaKey || event.ctrlKey) && event.key === "\\" && window.innerWidth > 768) {
      event.preventDefault();
      updateRailCollapsed(!railCollapsed);
    } else if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "n" && hosts.some((entry) => (entry.snapshot?.projects.length ?? 0) > 0)) {
      event.preventDefault();
      if (route.kind === "project" && route.id) openCreate("task", route.id, hostKey);
      else openCreate("task");
    } else if (event.key === "Escape") {
      if (document.querySelector(OPEN_POPOVER_SELECTOR)) return;
      if (previewFile) { closePreview(); }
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
        button: event.button, modalOpen: Boolean(modal),
        popoverOpen: Boolean(document.querySelector(OPEN_POPOVER_SELECTOR)),
        previewOpen: Boolean(previewFile), previewFull,
        drawerOpen: Boolean(drawer.current?.open), taskOpen: Boolean(taskId),
        matchesTarget: (selector) => Boolean(target.closest(selector)),
      });
      if (dismiss === "preview") closePreview();
      else if (dismiss === "drawer") drawer.current?.close();
      else if (dismiss === "task") closeTask();
    };
    window.addEventListener("pointerdown", onPointerDown);
    return () => window.removeEventListener("pointerdown", onPointerDown);
  }, [modal, previewFile, previewFull, taskId, route, hostKey]);

  if (!snapshot && !localSnapshot) return readError ? <div id="boot-error" className="gate">
    <div className="gate-card">
      <h1>Tearoom could not start</h1>
      <p id="boot-error-text" className="error" role="alert">{readError}</p>
    </div>
  </div> : <div className="gate boot-loading">
    <span className="inline-loading"><Icon name="spinner" size={16} className="spin-icon" />Opening Tearoom…</span>
  </div>;

  const openBotTerminal = terminalAccess ? (project: string, bot: string, name: string, targetHost?: HostKey) => {
    closePreview(); drawer.current?.show({ project, bot }, name, targetHost ?? hostKey);
  } : undefined;
  const openWakeTerminal = terminalAccess ? (project: string, seq: number, occurrence: number) => {
    closePreview(); drawer.current?.show({ project, wake: { seq, occurrence } }, `Wake e${seq}`, hostKey);
  } : undefined;
  const settingsSnapshot = snapshot ?? localSnapshot;
  const notice = actionError || readError || snapshot?.serviceError;
  const hasNeeds = combineHosts(
    hosts.length ? hosts : [{ key: LOCAL_HOST_KEY, kind: "local", label: LOCAL_HOST_LABEL, status: "online", snapshot: settingsSnapshot }],
  ).needs.length > 0;
  return <>
    <WorkspacePanes drawerRef={drawer} taskId={taskId}
      railCollapsed={railCollapsed} onExpandRail={() => updateRailCollapsed(false)} hasNeeds={hasNeeds}
      sidePreview={<FilePreviewDrawer target={previewFile} full={previewFull}
        onToggleFull={() => setPreviewFull((value) => !value)} onClose={closePreview} />}
      sidePreviewOpen={Boolean(previewFile)} sidePreviewFull={previewFull}
      rail={<WorkspaceRail snapshot={snapshot ?? localSnapshot} hosts={hosts} selectedHostKey={hostKey} selected={route}
        activeTaskId={taskId} agents={agents} onNavigate={navigate} onOpenTask={openTaskOnHost} onOpenNeed={openNeed}
        onCreate={openCreate} onBotTerminal={openBotTerminal}
        onOpenBotSchedules={(bot, targetHost) => { navigate("bot", bot.id, targetHost); selectBotThread(bot.id, bot.directProjectId, targetHost); openModal({ kind: "bot-schedules", bot, hostKey: targetHost ?? hostKey }); }}
        onOpenBotSettings={(bot, targetHost) => { if (targetHost && targetHost !== hostKey) navigate("bot", bot.id, targetHost); openModal({ kind: "bot-settings", bot, hostKey: targetHost ?? hostKey }); }}
        onCollapse={() => updateRailCollapsed(true)}
        onRefresh={() => refresh({ forceAll: true })} onError={reportError} />}
      notice={<p id="workspace-notice" className="error workspace-notice" role="alert" hidden={!notice}>
        {notice}
        {!actionError && readError && <button type="button" className="workspace-notice-action"
          data-action="retry-connection" onClick={() => void retryConnection()}>Retry</button>}
        {!actionError && !readError && snapshot?.serviceError && <button type="button" className="workspace-notice-action"
          data-action="open-runtime-recovery" onClick={() => { navigate("settings", null); setRecoveryRequest((n) => n + 1); }}>Runtime &amp; recovery</button>}
      </p>}
      peek={activeTask && <TaskInspector key={scopedKey(hostKey, activeTask.id)} hostKey={hostKey} hostLabel={activeHostLabel}
        task={activeTask} loading={Boolean(taskId && !currentTaskRead)} projectId={taskProjectId}
        projectTitle={projects.find((project) => project.id === taskProjectId)?.title}
        bots={bots} records={currentTaskRead?.records ?? []} workers={currentTaskRead?.workers ?? []}
        waitingWake={("waitingWake" in activeTask ? activeTask.waitingWake : undefined) ?? currentProjectRead?.detail?.openWakes?.find((w) => w.task === activeTask.id || ("waiting_wake_seq" in activeTask && w.seq === activeTask.waiting_wake_seq)) ?? null}
        activeFile={previewFile?.scope === "task" && previewFile.id === activeTask.id ? previewFile.file : null}
        onOpenFile={openFile} tasks={tasks} onTask={openTask} onClose={closeTask}
        onTerminal={terminalAccess ? (worker, name) => { closePreview(); drawer.current?.show({ worker }, name, hostKey); } : undefined}
        onBotTerminal={openBotTerminal} onWakeTerminal={openWakeTerminal}
        onDelete={async () => { closeTask(); await refresh(); }} onRefresh={refresh} onError={reportError} />}>
      {route.kind === "settings" ? <section className="f6-canvas workspace-settings">
        <WorkspaceSettings key={hostKey} path={settingsSnapshot?.home ?? ""} hostLabel={activeHostLabel}
          agents={agents} policy={settingsSnapshot?.workerPolicy} recoveryRequest={recoveryRequest}
          onRecovered={() => refresh({ forceAll: true })} />
      </section> : !snapshot ? <section className="f6-canvas workspace-empty">
        <h1 className="room-title">{activeHostEntry?.label || "Server"} · {hostStatusLabel(activeHostEntry?.status || "offline")}</h1>
        {readError && <p className="muted">{readError}</p>}
        <div className="inline-form">
          <button type="button" className="primary" onClick={() => void refresh({ forceAll: true })}>Retry</button>
          <button type="button" className="secondary" onClick={() => navigate("settings", null, LOCAL_HOST_KEY)}>Paired servers</button>
        </div>
      </section> : route.kind === "bot" ? <BotDirectPage key={scopedKey(hostKey, activeBot?.id || "empty")} hostKey={hostKey} hostLabel={activeHostLabel}
        bot={activeBot ?? null} activeThreadId={activeBotThreadId}
        onSelectThread={(threadId) => { if (activeBot) switchBotThread(activeBot.id, threadId); }}
        directProject={currentProjectRead?.detail} records={currentProjectRead?.records ?? []}
        loading={Boolean(readProjectId && !currentProjectRead)} tasks={tasks} agents={agents}
        onTask={openTask} onOpenFile={openFile} onTerminal={openBotTerminal} onWakeTerminal={openWakeTerminal}
        onOpenSchedules={(bot) => {
          if (activeBotThreadId && activeBotThreadId !== bot.directProjectId) switchBotThread(bot.id, bot.directProjectId);
          openModal({ kind: "bot-schedules", bot, hostKey });
        }}
        onOpenSettings={(bot) => openModal({ kind: "bot-settings", bot, hostKey })}
        onAddBot={() => openCreate("bot")} onRefresh={refresh} onError={reportError} />
      : activeProject ? <ProjectWorkspace key={scopedKey(hostKey, activeProject.id)} hostKey={hostKey} hostLabel={activeHostLabel}
        project={activeProject} detail={currentProjectRead?.detail} bots={bots} activeTaskId={taskId}
        onTask={openTask} onCreateTask={() => openCreate("task", activeProject.id, hostKey)}
        onWakeTerminal={openWakeTerminal} onRefresh={refresh} onDelete={refresh} onError={reportError} />
      : <section className="f6-canvas workspace-empty">
        <h1 className="room-title">Start your workspace</h1>
        <div className="inline-form">
          <button type="button" className="primary" onClick={() => openCreate("project")}>New Project</button>
          {transport.supports("bot_create") && <button type="button" className="secondary" onClick={() => openCreate("bot")}>New Bot</button>}
        </div>
      </section>}
    </WorkspacePanes>
    {modal && <WorkspaceDialog label={modal.kind === "bot-settings" ? `${modal.bot.name} Settings` : modal.kind === "bot-schedules" ? `${modal.bot.name} Schedules` : `New ${modal.kind}`}
      returnFocus={modalFocus} onClose={() => setModal(null)}>
      {modal.kind === "bot-settings" ? <BotSettingsModal bot={modal.bot} hostKey={modal.hostKey}
        onCancel={() => setModal(null)} onSaved={async () => { setModal(null); await refresh(); }}
        onDeleted={async () => { navigate("empty", null); await refresh(); }} />
      : modal.kind === "bot-schedules" ? <BotSchedulesModal bot={modal.bot} hostKey={modal.hostKey}
        wakes={currentProjectRead?.id === modal.bot.directProjectId ? (currentProjectRead.detail.openWakes ?? []) : []}
        agents={agents} workerPolicy={settingsSnapshot?.workerPolicy} onCancel={() => setModal(null)}
        onWakeTerminal={terminalAccess ? ((project, seq, occurrence) => {
          closePreview(); drawer.current?.show({ project, wake: { seq, occurrence } }, `Wake e${seq}`, modal.hostKey);
        }) : undefined} onChanged={refresh} />
      : <CreateModal kind={modal.kind} snapshot={snapshot ?? localSnapshot} hosts={hosts} activeHostKey={hostKey}
        routeKind={route.kind} pinnedHostKey={modal.hostKey} projectId={modal.projectId} onCancel={() => setModal(null)}
        onBot={async (created, targetHost) => { navigate("bot", created.id, targetHost); }}
        onProject={async (id, targetHost) => { navigate("project", id, targetHost); }}
        onTask={async (projectId, created: Pick<TaskSummary, "id">, targetHost) => {
          setModal(null);
          select({ kind: "project", id: projectId }, created.id, targetHost);
          await refresh();
        }} />}
    </WorkspaceDialog>}
  </>;
}
