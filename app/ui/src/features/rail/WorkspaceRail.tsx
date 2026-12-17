// Workspace navigation in the Outside UI layer.
// Owns keyed Bot, Project, and multi-host Needs-you rows that route to each item's home.
import { useState } from "react";
import { Icon } from "../../components/Icon";
import { BotAvatar } from "../../components/BotAvatar";
import { useContextMenu } from "../../components/ContextMenu";
import { useConfirm } from "../../components/WorkspaceDialog";
import { LOCAL_HOST_KEY, LOCAL_HOST_LABEL, type HostKey } from "../../ipc/hosts";
import { transport } from "../../ipc/transport";
import { summarizeBot } from "../bots/botCommands";
import { combineHosts, type CombinedNeed, type HostDirectoryEntry } from "../../state/hostDirectory";
import { botLiveState } from "../../state/liveState";
import { taskNeedsYou, taskProgress } from "../../state/taskProgress";
import { needsYouLabel } from "../../presentation";
import type { AgentDto, BotSummary, ProjectSummary, TaskSummary, WorkspaceSnapshot } from "../../ipc/types";
import { RailNeedsSection, RailUnavailableHosts } from "./RailMultiHost";
import {
  projectRailTasks, RailTaskTree, RailTaskViewMenu, readRailTaskView, saveRailTaskView,
  type RailTaskView,
} from "./RailTaskTree";
import { applyRailOrder, useRailOrdering, type RowDragHandlers } from "./railOrder";

interface RailProps {
  snapshot?: WorkspaceSnapshot; hosts?: HostDirectoryEntry[]; selectedHostKey?: HostKey;
  selected: { kind: string; id: string | null }; activeTaskId?: string | null; agents: AgentDto[];
  onNavigate: (kind: "project" | "bot" | "settings", id: string | null, hostKey?: HostKey) => void;
  onOpenTask?: (projectId: string, taskId: string, hostKey?: HostKey) => void;
  onOpenNeed?: (need: CombinedNeed) => void;
  onCreate: (kind: "project" | "bot" | "task", projectId?: string, hostKey?: HostKey) => void;
  onBotTerminal?: (project: string, bot: string, name: string, hostKey?: HostKey) => void;
  onOpenBotSchedules?: (bot: BotSummary, hostKey?: HostKey) => void;
  onOpenBotSettings?: (bot: BotSummary, hostKey?: HostKey) => void;
  onCollapse?: () => void;
  onRefresh?: () => Promise<unknown> | void; onError?: (error: unknown) => void;
}

function openProjectTasks(project: ProjectSummary): TaskSummary[] {
  return (project.tasks || [])
    .filter((task) => (task.status !== "delivered" && task.status !== "canceled") || taskNeedsYou(task));
}

function projectRailCounts(project: ProjectSummary, openTasks: TaskSummary[]) {
  const counts = project.counts;
  const needsTaskCount = openTasks.filter(taskNeedsYou).length;
  const taskAskTotal = (project.tasks || []).reduce((sum, task) => sum + (task.openAsks?.length ?? 0), 0);
  const nonTaskNeeds = project.needsYou
    ? Math.max(0, project.needsYou.filter((r) => r.reason === "ask").length - taskAskTotal)
      + project.needsYou.filter((r) => Boolean(r.bot) && !r.task).length
    : (needsTaskCount === 0 ? (counts?.needsYou ?? 0) : 0);
  const needs = needsTaskCount + nonTaskNeeds;
  const working = openTasks.filter((task) => !taskNeedsYou(task) && taskProgress(task).advancing).length;
  const open = openTasks.length || ((counts?.todo ?? 0) + (counts?.inProgress ?? 0) + (counts?.waiting ?? 0));
  return { needs, working, open };
}

export function ProjectRow({ project, bots = [], hostKey, hostLabel, current, activeTaskId, expanded, taskView = { groupBy: "time", showDone: true }, drag, onToggle, onSelect, onOpenTask, onNewTask, onDelete }: {
  project: ProjectSummary; bots?: BotSummary[]; hostKey?: HostKey; hostLabel?: string; current: boolean; activeTaskId?: string | null; expanded: boolean;
  taskView?: RailTaskView; drag?: RowDragHandlers;
  onToggle: () => void; onSelect: () => void; onOpenTask?: (taskId: string) => void; onNewTask: () => void; onDelete: () => Promise<void>;
}) {
  const openMenu = useContextMenu();
  const openTasks = openProjectTasks(project);
  const railTasks = projectRailTasks(project, taskView.showDone);
  const { needs, working, open } = projectRailCounts(project, openTasks);
  const hasTasks = railTasks.length > 0;
  const badge = needs > 0
    ? { count: needs, tone: "warn", kind: "needs", label: `${needs} need your attention` }
    : working > 0
      ? { count: working, tone: "live", kind: "working", label: `${working} task${working > 1 ? "s" : ""} working` }
      : { count: open, tone: "muted", kind: "open", label: `${open} open tasks` };

  const dragClass = `${drag?.isDragging ? " is-dragging" : ""}${drag?.dropPos ? ` is-drop-${drag.dropPos}` : ""}`;
  return (
    <div className="rail-project-group" data-project-group={project.id} data-host-key={hostKey}>
      <div className={`rail-project-row${current ? " is-current" : ""}${dragClass}`}
        data-rail-order-kind={drag?.orderKind} data-rail-order-key={drag?.orderKey}
        onPointerDown={drag?.onPointerDown} onClickCapture={drag?.onClickCapture}>
        <button type="button" className="rail-item rail-project-item" data-project-id={project.id} data-host-key={hostKey}
          aria-current={current ? "page" : undefined} onClick={onSelect}
          onContextMenu={(event) => openMenu(event, [
            ...(!current ? [{ label: "Open Project", action: onSelect }] : []),
            ...(hasTasks ? [{ label: expanded ? "Collapse tasks" : "Expand tasks", action: onToggle }] : []),
            { label: "New Task", action: onNewTask },
            { kind: "separator" },
            { label: "Delete Project", danger: true, action: onDelete },
          ])}
          aria-label={badge.count > 0 || hostLabel ? [project.title, hostLabel, badge.count > 0 ? badge.label : ""].filter(Boolean).join(", ") : undefined}>
          <span className="rail-item-icon" aria-hidden="true"><Icon name="project" size={14} /></span>
          <span className="rail-item-title">{project.title}</span>
          {hostLabel && <span className="rail-host-tag">{hostLabel}</span>}
          {hostLabel && (badge.count > 0 || badge.kind === "needs" || (badge.kind === "working" && !expanded)) && (
            <span className="rail-host-sep" aria-hidden="true">·</span>
          )}
          {badge.kind === "needs" && <span className="live-dot is-needs" aria-hidden="true" />}
          {badge.kind === "working" && !expanded && <Icon name="spinner" size={11} className="spin-icon rail-project-spinner" />}
          {badge.count > 0 && <span className={`rail-count-${badge.tone}`}>{badge.count}</span>}
        </button>
        {hasTasks && (
          <button type="button" className="rail-folder-toggle" aria-expanded={expanded}
            aria-label={`${expanded ? "Collapse" : "Expand"} ${project.title} tasks`}
            title={expanded ? "Collapse tasks" : "Expand tasks"} onClick={onToggle}>
            <Icon name="chevron" size={12} className="disclosure-chevron" />
          </button>
        )}
      </div>
      {hasTasks && expanded && (
        <RailTaskTree project={project} tasks={railTasks} bots={bots} hostKey={hostKey}
          activeTaskId={activeTaskId} view={taskView} onOpenTask={onOpenTask} onSelect={onSelect} />
      )}
    </div>
  );
}

function BotRow({ bot, hostKey, hostLabel, agents, current, drag, onSelect, onTerminal, onSchedules, onSettings, onNewSession }: {
  bot: BotSummary; hostKey?: HostKey; hostLabel?: string; agents: AgentDto[]; current: boolean; drag?: RowDragHandlers;
  onSelect: () => void; onTerminal?: () => void; onSchedules?: () => void; onSettings?: () => void; onNewSession?: () => Promise<void>;
}) {
  const openMenu = useContextMenu();
  const live = botLiveState(bot);
  const isNeeds = bot.openAskCount > 0 || live.tone === "needs";
  const isWorking = !isNeeds && live.tone === "working";
  const workerTag = isWorking && bot.activeCount > 0 && !live.label.includes("worker")
    ? `${bot.activeCount} worker${bot.activeCount > 1 ? "s" : ""}`
    : "";
  const statusText = [bot.openAskCount > 0 ? `${needsYouLabel("ask")} (${bot.openAskCount})` : "", live.label, workerTag, live.detail].filter(Boolean).join(" · ");
  const stateClass = `${isNeeds ? " is-needs" : isWorking ? " is-working" : ""}${drag?.isDragging ? " is-dragging" : ""}${drag?.dropPos ? ` is-drop-${drag.dropPos}` : ""}`;
  return (
    <button type="button" className={`rail-item rail-bot-item${stateClass}`} data-bot-id={bot.id} data-host-key={hostKey}
      data-rail-order-kind={drag?.orderKind} data-rail-order-key={drag?.orderKey}
      onPointerDown={drag?.onPointerDown} onClickCapture={drag?.onClickCapture}
      title={`${summarizeBot(bot, agents)} · ${statusText || live.label}${hostLabel ? ` · ${hostLabel}` : ""}`}
      aria-label={isNeeds || isWorking || hostLabel ? [bot.name, hostLabel, isNeeds ? (bot.openAskCount > 0 ? `${needsYouLabel("ask")} (${bot.openAskCount})` : live.label) : isWorking ? live.label : ""].filter(Boolean).join(", ") : undefined}
      aria-current={current ? "page" : undefined} onClick={onSelect}
      onContextMenu={(event) => openMenu(event, [
        ...(!current ? [{ label: "Open direct chat", action: onSelect }] : []),
        ...(onTerminal ? [{ label: "Open terminal", action: onTerminal }] : []),
        ...(onSchedules ? [{ label: "Schedules", action: onSchedules }] : []),
        ...(onSettings ? [{ label: "Settings", action: onSettings }] : []),
        ...(onNewSession ? [{ kind: "separator" as const }, { label: "New session", action: onNewSession }] : []),
      ])}>
      <BotAvatar name={bot.name} size={18} state="idle" className="rail-bot-avatar" />
      <span className="rail-bot-name">{bot.name}</span>
      {hostLabel && <span className="rail-host-tag">{hostLabel}</span>}
      {hostLabel && (isNeeds || isWorking) && <span className="rail-host-sep" aria-hidden="true">·</span>}
      <span className="rail-bot-indicators">
        {isNeeds
          ? <span className="live-dot is-needs" role="img" aria-label={bot.openAskCount > 0 ? needsYouLabel("ask") : live.label} title={statusText || live.label} />
          : isWorking
            ? <span className="rail-bot-working" role="img" aria-label={live.label} title={statusText || live.label}><Icon name="spinner" size={12} className="spin-icon" /></span>
            : null}
      </span>
    </button>
  );
}

export function WorkspaceRail({
  snapshot, hosts, selectedHostKey = LOCAL_HOST_KEY, selected, activeTaskId, agents,
  onNavigate, onOpenTask, onOpenNeed, onCreate, onBotTerminal, onOpenBotSchedules, onOpenBotSettings, onCollapse, onRefresh, onError,
}: RailProps) {
  const confirm = useConfirm();
  const [expandedProjects, setExpandedProjects] = useState<Record<string, boolean>>({});
  const [taskView, setTaskView] = useState<RailTaskView>(() => readRailTaskView());
  const { botOrder, projectOrder, dragHandlersFor } = useRailOrdering();
  const updateTaskView = (next: RailTaskView) => { setTaskView(next); saveRailTaskView(next); };
  const entries: HostDirectoryEntry[] = hosts?.length
    ? hosts
    : snapshot ? [{ key: LOCAL_HOST_KEY, kind: "local", label: LOCAL_HOST_LABEL, status: "online", snapshot }] : [];
  const combined = combineHosts(entries);
  const orderedBots = applyRailOrder(combined.bots, botOrder);
  const orderedProjects = applyRailOrder(combined.projects, projectOrder);
  const botKeys = orderedBots.map((item) => item.key);
  const projectKeys = orderedProjects.map((item) => item.key);

  const isProjectExpanded = (rowKey: string, hostKey: HostKey, project: ProjectSummary) => {
    const manual = expandedProjects[rowKey];
    if (manual !== undefined) return manual;
    if (selectedHostKey === hostKey && selected.kind === "project" && selected.id === project.id) return true;
    return Boolean(activeTaskId && selectedHostKey === hostKey && (project.tasks || []).some((task) => task.id === activeTaskId));
  };
  const toggleProject = (rowKey: string, hostKey: HostKey, project: ProjectSummary) =>
    setExpandedProjects((prev) => ({ ...prev, [rowKey]: !isProjectExpanded(rowKey, hostKey, project) }));
  const deleteProject = async (hostKey: HostKey, hostLabel: string, project: ProjectSummary) => {
    const scope = combined.isMultiHost ? `On ${hostLabel}: ` : "";
    if (!await confirm({ title: `Delete Project “${project.title}”?`, message: `${scope}All Tasks, records, and the entire Project folder will be permanently removed.`, confirmLabel: "Delete Project", danger: true })) return;
    onError?.(null);
    try { await transport.forHost(hostKey).projectDelete({ project: project.id, confirm: true }); await onRefresh?.(); } catch (error) { onError?.(error); }
  };
  const newBotSession = async (hostKey: HostKey, bot: BotSummary) => {
    if (!bot.directProjectId) return;
    onError?.(null);
    try { await transport.forHost(hostKey).projectNewSession({ project: bot.directProjectId, bot: bot.id, confirm: true }); await onRefresh?.(); } catch (error) { onError?.(error); }
  };
  const jumpNeed = (need: CombinedNeed) => {
    if (onOpenNeed) return onOpenNeed(need);
    if (need.kind === "bot") onNavigate("bot", need.id, need.hostKey);
    else if (need.kind === "task" && need.projectId && onOpenTask) onOpenTask(need.projectId, need.id, need.hostKey);
    else onNavigate("project", need.id, need.hostKey);
  };
  return (
    <>
      <header className="rail-head" data-tauri-drag-region="deep">
        <span className="rail-brand">
          <svg className="rail-brand-mark" viewBox="100 100 824 824" width={18} height={18} aria-hidden="true">
            <rect x="100.5" y="100.5" width="823" height="823" rx="184.5" fill="#161618" stroke="currentColor" strokeOpacity="0.12" strokeWidth="10" />
            <g stroke="#EBEBEB" strokeWidth="42" strokeLinecap="butt" strokeLinejoin="miter" fill="none">
              <polygon points="512,246 742,379 742,645 512,778 282,645 282,379" />
              <line x1="512" y1="246" x2="512" y2="372" />
              <line x1="282" y1="645" x2="390" y2="583" />
              <line x1="742" y1="645" x2="634" y2="583" />
            </g>
            <path d="M 468 580 L 468 594 A 44 12 0 0 0 556 594 L 556 580 Z" fill="#A8A8A6" />
            <path d="M 412 464 C 412 544 446 584 468 588 A 44 11 0 0 0 556 588 C 578 584 612 544 612 464 Z" fill="#EBEBEB" />
            <ellipse cx="512" cy="464" rx="100" ry="34" fill="#F5F5F4" />
            <ellipse cx="512" cy="465" rx="84" ry="24" fill="#222521" />
            <ellipse cx="512" cy="471" rx="76" ry="18" fill="var(--accent, #78A860)" />
          </svg>
          Tearoom
        </span>
        {onCollapse && (
          <button id="rail-collapse-btn" type="button" className="rail-head-btn"
            aria-label="Collapse sidebar" title="Collapse sidebar (⌘\\)" onClick={onCollapse}>
            <Icon name="sidebar" size={15} />
          </button>
        )}
      </header>
      <nav id="rail-scroll" className="rail-scroll" aria-label="Workspace">
        {combined.needs.length > 0 && (
          <RailNeedsSection needs={combined.needs} showHost={combined.isMultiHost} activeHostKey={selectedHostKey}
            activeKind={selected.kind} activeId={selected.id} activeTaskId={activeTaskId} onJump={jumpNeed} />
        )}
        <section className="rail-group" aria-label="Bots">
          <div className="rail-group-head">
            <span className="rail-section">Bots</span>
            <button id="add-bot-btn" className="rail-add" type="button" aria-label="New Bot"
              title="New Bot" onClick={() => onCreate("bot")}><Icon name="plus" size={14} /></button>
          </div>
          <ul id="rail-bots" className="rail-list" role="list">
            {orderedBots.map(({ key, hostKey, hostLabel, bot, ambiguous }) => <li key={key}><BotRow bot={bot}
              hostKey={combined.isMultiHost ? hostKey : undefined}
              hostLabel={combined.isMultiHost && ambiguous ? hostLabel : undefined}
              agents={agents}
              current={selectedHostKey === hostKey && selected.kind === "bot" && selected.id === bot.id}
              drag={dragHandlersFor("bots", key, botKeys)}
              onSelect={() => onNavigate("bot", bot.id, hostKey)}
              onTerminal={onBotTerminal && bot.directProjectId ? () => onBotTerminal(bot.directProjectId, bot.id, bot.name, hostKey) : undefined}
              onSchedules={onOpenBotSchedules ? () => onOpenBotSchedules(bot, hostKey) : undefined}
              onSettings={onOpenBotSettings ? () => onOpenBotSettings(bot, hostKey) : undefined}
              onNewSession={bot.directProjectId ? () => newBotSession(hostKey, bot) : undefined} /></li>)}
          </ul>
        </section>
        <section className="rail-group" aria-label="Projects">
          <div className="rail-group-head">
            <span className="rail-section">Projects</span>
            <span className="rail-group-actions">
              <RailTaskViewMenu view={taskView} onChange={updateTaskView} />
              <button id="add-project-btn" className="rail-add" type="button" aria-label="New Project"
                title="New Project" onClick={() => onCreate("project")}><Icon name="plus" size={14} /></button>
            </span>
          </div>
          <ul id="rail-projects" className="rail-list" role="list">
            {orderedProjects.map(({ key, hostKey, hostLabel, project, ambiguous }) => <li key={key}><ProjectRow project={project}
              bots={entries.find((e) => e.key === hostKey)?.snapshot?.bots || []}
              hostKey={combined.isMultiHost ? hostKey : undefined}
              hostLabel={combined.isMultiHost && ambiguous ? hostLabel : undefined}
              current={selectedHostKey === hostKey && selected.kind === "project" && selected.id === project.id}
              activeTaskId={selectedHostKey === hostKey ? activeTaskId : null}
              expanded={isProjectExpanded(key, hostKey, project)}
              taskView={taskView}
              drag={dragHandlersFor("projects", key, projectKeys)}
              onToggle={() => toggleProject(key, hostKey, project)}
              onSelect={() => onNavigate("project", project.id, hostKey)}
              onOpenTask={onOpenTask ? (taskId) => onOpenTask(project.id, taskId, hostKey) : undefined}
              onNewTask={() => onCreate("task", project.id, hostKey)}
              onDelete={() => deleteProject(hostKey, hostLabel, project)} /></li>)}
          </ul>
        </section>
        {combined.isMultiHost && <RailUnavailableHosts unavailable={combined.unavailable} onOpenSettings={() => onNavigate("settings", null, LOCAL_HOST_KEY)} />}
      </nav>
      <footer className="rail-footer">
        <button id="workspace-settings-button" className="rail-item" type="button"
          aria-current={selected.kind === "settings" ? "page" : undefined} onClick={() => onNavigate("settings", null)}>
          <span className="rail-item-icon" aria-hidden="true"><Icon name="settings" size={14} /></span>
          <span className="rail-item-title">Settings</span>
        </button>
      </footer>
    </>
  );
}
