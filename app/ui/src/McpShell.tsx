// Dedicated MCP Apps (SEP-1865) workspace shell in the Outside UI layer.
// Adapts between compact side-pane navigation (<= 768px) and full rail layout (> 768px).
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { LOCAL_HOST_KEY, LOCAL_HOST_LABEL, scopedKey, type HostKey } from "./ipc/hosts";
import { getLastMcpTarget, subscribeMcpTarget, type McpTarget } from "./ipc/mcpTransport";
import { resolveMcpTarget } from "./ipc/mcpTarget";
import { Icon } from "./components/Icon";
import { McpTopbar } from "./components/McpTopbar";
import { FilePreviewDrawer, type PreviewTarget } from "./components/MediaPreview";
import { ShellModals, type ShellModal } from "./components/ShellModals";
import { WorkspaceRail } from "./features/rail/WorkspaceRail";
import type { CreateKind } from "./features/createModal";
import { BotDirectPage } from "./features/bots/BotDirectPage";
import { ProjectWorkspace } from "./features/projects/ProjectWorkspace";
import { TaskInspector } from "./features/tasks/TaskInspector";
import { WorkspaceSettings } from "./features/settings/WorkspaceSettings";
import { combineHosts, type CombinedNeed } from "./state/hostDirectory";
import { useWorkspace, type Route } from "./state/useWorkspace";
import { resolveBotThread } from "./state/workspace-reads";

const WIDE_BREAKPOINT = 768;
function subscribeWidth(listener: () => void) {
  window.addEventListener("resize", listener);
  return () => window.removeEventListener("resize", listener);
}

export function McpShell() {
  const {
    hostKey, hosts, localSnapshot, snapshot, agents, route, taskId,
    botThreads, projectRead, taskRead, readError, select, selectBotThread, refresh, retryConnection,
  } = useWorkspace();
  const width = useSyncExternalStore(subscribeWidth, () => window.innerWidth);
  const isWide = width > WIDE_BREAKPOINT;

  const [modal, setModal] = useState<ShellModal | null>(null);
  const [actionError, setActionError] = useState("");
  const [recoveryRequest, setRecoveryRequest] = useState(0);
  const [previewFile, setPreviewFile] = useState<PreviewTarget | null>(null);
  const [previewFull, setPreviewFull] = useState(false);
  const [railOpen, setRailOpen] = useState(true);
  const [pendingTarget, setPendingTarget] = useState<McpTarget | null>(() => getLastMcpTarget());
  const modalFocus = useRef<HTMLElement | null>(null);
  const taskOrigin = useRef<HTMLElement | null>(null);

  useEffect(() => subscribeMcpTarget((next) => setPendingTarget(next)), []);

  const projects = snapshot?.projects ?? [];
  const bots = snapshot?.bots ?? [];
  const tasks = projects.flatMap((project) => project.tasks);

  useEffect(() => {
    if (!pendingTarget || !snapshot) return;
    const resolved = resolveMcpTarget(pendingTarget, projects);
    if (resolved.projectId) {
      select({ kind: "project", id: resolved.projectId }, resolved.taskId, LOCAL_HOST_KEY);
    }
    setPendingTarget(null);
  }, [pendingTarget, snapshot, projects, select]);

  const activeBot = route.kind === "bot" ? bots.find((bot) => bot.id === route.id) : undefined;
  const activeProject = route.kind === "project" ? projects.find((project) => project.id === route.id) : undefined;
  const activeBotThreadId = activeBot ? resolveBotThread(activeBot, botThreads[scopedKey(hostKey, activeBot.id)]) : undefined;
  const readProjectId = activeBotThreadId ?? activeProject?.id;
  const currentProjectRead = projectRead?.hostKey === hostKey && projectRead?.id === readProjectId ? projectRead : null;
  const currentTaskRead = taskRead?.hostKey === hostKey && taskRead?.id === taskId ? taskRead : null;
  const activeTask = currentTaskRead?.detail ?? tasks.find((task) => task.id === taskId);
  const taskProjectId = activeTask && ("project_id" in activeTask ? activeTask.project_id : activeTask.projectId);
  const settingsSnapshot = snapshot ?? localSnapshot;
  const needs = combineHosts(
    hosts.length ? hosts : [{ key: LOCAL_HOST_KEY, kind: "local", label: LOCAL_HOST_LABEL, status: "online", snapshot: settingsSnapshot }],
  ).needs;

  function reportError(error: unknown) { setActionError(error instanceof Error ? error.message : error ? String(error) : ""); }
  function closePreview() { setPreviewFile(null); setPreviewFull(false); }
  function openFile(target: PreviewTarget) {
    if (previewFile && previewFile.scope === target.scope && previewFile.id === target.id && previewFile.file === target.file) return closePreview();
    setPreviewFull(false); setPreviewFile(target);
  }
  function navigate(kind: Route["kind"], id: string | null, nextHostKey?: HostKey) {
    const targetHost = nextHostKey ?? hostKey;
    const changed = hostKey !== targetHost || route.kind !== kind || route.id !== id;
    if (changed) { closePreview(); setActionError(""); if (kind !== "settings") setRecoveryRequest(0); }
    setModal(null);
    select({ kind, id }, changed ? null : taskId, targetHost);
    if (kind !== "settings") void refresh();
  }
  function openCreate(kind: CreateKind, projectId?: string | null, pinnedHostKey?: HostKey) {
    modalFocus.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    setModal({ kind, projectId: projectId ?? undefined, hostKey: pinnedHostKey });
  }
  function openModal(next: ShellModal) {
    modalFocus.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    setModal(next);
  }
  function openTask(id: string) {
    const origin = document.activeElement;
    if (origin instanceof HTMLElement && !origin.closest("#side-peek")) taskOrigin.current = origin;
    setModal(null); closePreview(); setActionError(""); select(route, id, hostKey); void refresh();
  }
  function openTaskOnHost(projectId: string, id: string, nextHostKey?: HostKey) {
    const targetHost = nextHostKey ?? hostKey;
    if (targetHost === hostKey && route.kind === "project" && route.id === projectId) return openTask(id);
    closePreview(); setModal(null); setActionError("");
    select({ kind: "project", id: projectId }, id, targetHost); void refresh();
  }
  function openNeed(need: CombinedNeed) {
    if (need.kind === "bot") {
      navigate("bot", need.id, need.hostKey);
      if (need.threadId) selectBotThread(need.id, need.threadId, need.hostKey);
    } else if (need.kind === "task" && need.projectId) {
      openTaskOnHost(need.projectId, need.id, need.hostKey);
    } else {
      navigate("project", need.id, need.hostKey);
    }
  }
  function closeTask() {
    if (previewFile?.scope === "task") closePreview();
    select(route, null, hostKey); setActionError("");
    queueMicrotask(() => { if (taskOrigin.current?.isConnected) taskOrigin.current.focus({ preventScroll: true }); });
  }

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || modal) return;
      if (previewFile) closePreview();
      else if (taskId) closeTask();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [modal, previewFile, taskId]);

  if (!snapshot && !localSnapshot) {
    return readError ? (
      <div id="boot-error" className="gate">
        <div className="gate-card">
          <h1>Tearoom could not start</h1>
          <p className="error" role="alert">{readError}</p>
          <div className="modal-actions">
            <button type="button" className="primary" onClick={() => void retryConnection()}>Retry</button>
          </div>
        </div>
      </div>
    ) : (
      <div className="gate boot-loading">
        <span className="inline-loading"><Icon name="spinner" size={16} className="spin-icon" />Opening Tearoom…</span>
      </div>
    );
  }

  const notice = actionError || readError || snapshot?.serviceError;
  const switcherTitle = route.kind === "settings" ? "Settings" : activeProject ? activeProject.title : activeBot ? `@${activeBot.name}` : "Workspace";

  return (
    <div className={`mcp-app${isWide ? " is-wide" : " is-narrow"}`}>
      {!isWide && (
        <McpTopbar
          title={switcherTitle} projects={projects} bots={bots} needs={needs}
          canCreateTask={projects.length > 0}
          onSelectProject={(id) => navigate("project", id)}
          onSelectBot={(id) => navigate("bot", id)}
          onCreateProject={() => openCreate("project")}
          onCreateBot={() => openCreate("bot")}
          onCreateTask={() => openCreate("task", activeProject?.id, hostKey)}
          onOpenNeed={openNeed}
          onRefresh={() => void refresh({ forceAll: true })}
          onOpenSettings={() => navigate("settings", null)}
        />
      )}
      <div className="mcp-body">
        {isWide && railOpen && (
          <aside className="mcp-rail" aria-label="Workspace navigation">
            <WorkspaceRail snapshot={settingsSnapshot} hosts={hosts} selectedHostKey={hostKey} selected={route}
              activeTaskId={taskId} agents={agents} onNavigate={navigate} onOpenTask={openTaskOnHost} onOpenNeed={openNeed}
              onCreate={openCreate}
              onOpenBotSchedules={(bot, targetHost) => { navigate("bot", bot.id, targetHost); selectBotThread(bot.id, bot.directProjectId, targetHost); openModal({ kind: "bot-schedules", bot, hostKey: targetHost ?? hostKey }); }}
              onOpenBotSettings={(bot, targetHost) => openModal({ kind: "bot-settings", bot, hostKey: targetHost ?? hostKey })}
              onCollapse={() => setRailOpen(false)}
              onRefresh={() => refresh({ forceAll: true })} onError={reportError} />
          </aside>
        )}
        <main className="mcp-main">
          {isWide && !railOpen && (
            <button type="button" className="rail-expand-btn" aria-label="Expand sidebar" onClick={() => setRailOpen(true)}>
              <Icon name="panel-left" size={14} />
            </button>
          )}
          <p id="workspace-notice" className="error workspace-notice" role="alert" hidden={!notice}>
            {notice}
            {!actionError && readError && <button type="button" className="workspace-notice-action" onClick={() => void retryConnection()}>Retry</button>}
            {!actionError && !readError && snapshot?.serviceError && (
              <button type="button" className="workspace-notice-action" onClick={() => { navigate("settings", null); setRecoveryRequest((n) => n + 1); }}>
                Runtime &amp; recovery
              </button>
            )}
          </p>
          {route.kind === "settings" ? (
            <section className="f6-canvas workspace-settings">
              <WorkspaceSettings key={hostKey} path={settingsSnapshot?.home ?? ""} agents={agents}
                policy={settingsSnapshot?.workerPolicy} recoveryRequest={recoveryRequest}
                onRecovered={() => refresh({ forceAll: true })} />
            </section>
          ) : route.kind === "bot" ? (
            <BotDirectPage key={scopedKey(hostKey, activeBot?.id || "empty")} hostKey={hostKey}
              bot={activeBot ?? null} activeThreadId={activeBotThreadId}
              onSelectThread={(threadId) => { if (activeBot) selectBotThread(activeBot.id, threadId, hostKey); }}
              directProject={currentProjectRead?.detail} records={currentProjectRead?.records ?? []}
              loading={Boolean(readProjectId && !currentProjectRead)} tasks={tasks} agents={agents}
              onTask={openTask} onOpenFile={openFile}
              onOpenSchedules={(bot) => openModal({ kind: "bot-schedules", bot, hostKey })}
              onOpenSettings={(bot) => openModal({ kind: "bot-settings", bot, hostKey })}
              onAddBot={() => openCreate("bot")} onRefresh={refresh} onError={reportError} />
          ) : activeProject ? (
            <ProjectWorkspace key={scopedKey(hostKey, activeProject.id)} hostKey={hostKey}
              project={activeProject} detail={currentProjectRead?.detail} bots={bots} activeTaskId={taskId}
              onTask={openTask} onCreateTask={() => openCreate("task", activeProject.id, hostKey)}
              onRefresh={refresh} onDelete={refresh} onError={reportError} />
          ) : (
            <section className="f6-canvas workspace-empty">
              <h1 className="room-title">Start your workspace</h1>
              <div className="inline-form">
                <button type="button" className="primary" onClick={() => openCreate("project")}>New Project</button>
                <button type="button" className="secondary" onClick={() => openCreate("bot")}>New Bot</button>
              </div>
            </section>
          )}
          {activeTask && (
            <div className="mcp-peek-overlay">
              <TaskInspector key={scopedKey(hostKey, activeTask.id)} hostKey={hostKey}
                task={activeTask} loading={Boolean(taskId && !currentTaskRead)} projectId={taskProjectId}
                projectTitle={projects.find((project) => project.id === taskProjectId)?.title}
                bots={bots} records={currentTaskRead?.records ?? []} workers={currentTaskRead?.workers ?? []}
                waitingWake={("waitingWake" in activeTask ? activeTask.waitingWake : undefined) ?? currentProjectRead?.detail?.openWakes?.find((w) => w.task === activeTask.id || ("waiting_wake_seq" in activeTask && w.seq === activeTask.waiting_wake_seq)) ?? null}
                activeFile={previewFile?.scope === "task" && previewFile.id === activeTask.id ? previewFile.file : null}
                onOpenFile={openFile} tasks={tasks} onTask={openTask} onClose={closeTask}
                onDelete={async () => { closeTask(); await refresh(); }} onRefresh={refresh} onError={reportError} />
            </div>
          )}
          {previewFile && (
            <div className={`mcp-preview-overlay${previewFull ? " is-full" : ""}`}>
              <FilePreviewDrawer target={previewFile} full={previewFull}
                onToggleFull={() => setPreviewFull((value) => !value)} onClose={closePreview} />
            </div>
          )}
        </main>
      </div>
      <ShellModals modal={modal} modalFocus={modalFocus} snapshot={snapshot} settingsSnapshot={settingsSnapshot}
        hosts={hosts} hostKey={hostKey} routeKind={route.kind} currentProjectRead={currentProjectRead} agents={agents}
        onClose={() => setModal(null)} onNavigate={navigate} onRefresh={refresh}
        onSelectTask={async (projectId, createdId, targetHost) => { select({ kind: "project", id: projectId }, createdId, targetHost); await refresh(); }} />
    </div>
  );
}
