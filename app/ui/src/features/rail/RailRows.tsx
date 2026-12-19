// Keyed Bot and Project rows for the workspace navigation rail.
// Renders calm single-line rows with trailing status or relative time and hover-revealed actions.
import { Icon } from "../../components/Icon";
import { BotAvatar } from "../../components/BotAvatar";
import { LiveTime } from "../../components/LiveTime";
import { useContextMenu, type ContextMenuItem } from "../../components/ContextMenu";
import type { HostKey } from "../../ipc/hosts";
import { summarizeBot } from "../bots/botCommands";
import { botLiveState } from "../../state/liveState";
import { taskNeedsYou, taskProgress } from "../../state/taskProgress";
import { needsYouLabel } from "../../presentation";
import type { AgentDto, BotSummary, ProjectSummary, TaskSummary } from "../../ipc/types";
import { RailRowMenu } from "./RailRowMenu";
import { projectRailTasks, RailTaskTree, type RailTaskView } from "./RailTaskTree";
import type { RowDragHandlers } from "./railOrder";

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
  return { needs, working };
}

function projectLatestActivityAt(project: ProjectSummary): string | null {
  let latestAt: string | null = null;
  let latestMs = -1;
  for (const task of project.tasks || []) {
    const candidate = task.latestActivity?.at || task.updated || task.created;
    if (!candidate) continue;
    const ms = Date.parse(candidate);
    if (!Number.isNaN(ms) && ms > latestMs) {
      latestMs = ms;
      latestAt = candidate;
    }
  }
  return latestAt || project.created || null;
}

export function ProjectRow({ project, bots = [], hostKey, hostLabel, current, activeTaskId, expanded, taskView = { groupBy: "time", showDone: true }, drag, onToggle, onSelect, onOpenTask, onNewTask, onDelete, onDeleteTask }: {
  project: ProjectSummary; bots?: BotSummary[]; hostKey?: HostKey; hostLabel?: string; current: boolean; activeTaskId?: string | null; expanded: boolean;
  taskView?: RailTaskView; drag?: RowDragHandlers;
  onToggle: () => void; onSelect: () => void; onOpenTask?: (taskId: string) => void; onNewTask: () => void; onDelete: () => Promise<void>;
  onDeleteTask?: (task: TaskSummary) => Promise<void>;
}) {
  const openMenu = useContextMenu();
  const openTasks = openProjectTasks(project);
  const railTasks = projectRailTasks(project, taskView.showDone);
  const { needs, working } = projectRailCounts(project, openTasks);
  const hasTasks = railTasks.length > 0;
  const latestAt = projectLatestActivityAt(project);
  const showWorkingSpinner = needs === 0 && working > 0 && !expanded;
  const showTime = needs === 0 && working === 0 && Boolean(latestAt);
  const hasTrailingSignal = needs > 0 || showWorkingSpinner || showTime;
  const signalLabel = needs > 0
    ? `${needs} need your attention`
    : working > 0
      ? `${working} task${working > 1 ? "s" : ""} working`
      : "";
  const projectMenuItems: ContextMenuItem[] = [
    ...(!current ? [{ label: "Open Project", action: onSelect }] : []),
    ...(hasTasks ? [{ label: expanded ? "Collapse tasks" : "Expand tasks", action: onToggle }] : []),
    { label: "New Task", action: onNewTask },
    { kind: "separator" },
    { label: "Delete Project", danger: true, action: onDelete },
  ];

  const dragClass = `${drag?.isDragging ? " is-dragging" : ""}${drag?.dropPos ? ` is-drop-${drag.dropPos}` : ""}`;
  return (
    <div className="rail-project-group" data-project-group={project.id} data-host-key={hostKey}>
      <div className={`rail-row rail-project-row${current ? " is-current" : ""}${dragClass}`}
        data-rail-order-kind={drag?.orderKind} data-rail-order-key={drag?.orderKey}
        onPointerDown={drag?.onPointerDown} onClickCapture={drag?.onClickCapture}>
        <button type="button" className="rail-item rail-project-item" data-project-id={project.id} data-host-key={hostKey}
          aria-current={current ? "page" : undefined} onClick={onSelect}
          onContextMenu={(event) => openMenu(event, projectMenuItems)}
          aria-label={signalLabel || hostLabel ? [project.title, hostLabel, signalLabel].filter(Boolean).join(", ") : undefined}>
          <span className="rail-item-icon" aria-hidden="true"><Icon name="project" size={14} /></span>
          <span className="rail-item-title">{project.title}</span>
          {hostLabel && <span className="rail-host-tag">{hostLabel}</span>}
          {hostLabel && hasTrailingSignal && <span className="rail-host-sep" aria-hidden="true">·</span>}
          {needs > 0 && <><span className="live-dot is-needs" aria-hidden="true" /><span className="rail-count-warn">{needs}</span></>}
          {showWorkingSpinner && <Icon name="spinner" size={11} className="spin-icon rail-project-spinner" />}
          {showTime && <LiveTime at={latestAt} compact className="rail-row-time" />}
        </button>
        <span className="rail-row-actions">
          {hasTasks && (
            <button type="button" className="rail-row-btn rail-folder-toggle" aria-expanded={expanded}
              aria-label={`${expanded ? "Collapse" : "Expand"} ${project.title} tasks`}
              title={expanded ? "Collapse tasks" : "Expand tasks"} onClick={onToggle}>
              <Icon name="chevron" size={12} className="disclosure-chevron" />
            </button>
          )}
          <RailRowMenu label={`Actions for ${project.title}`} items={projectMenuItems} />
        </span>
      </div>
      {hasTasks && expanded && (
        <RailTaskTree project={project} tasks={railTasks} bots={bots} hostKey={hostKey}
          activeTaskId={activeTaskId} view={taskView} onOpenTask={onOpenTask} onSelect={onSelect} onDeleteTask={onDeleteTask} />
      )}
    </div>
  );
}

export function BotRow({ bot, hostKey, hostLabel, agents, current, drag, onSelect, onTerminal, onSchedules, onSettings, onNewSession }: {
  bot: BotSummary; hostKey?: HostKey; hostLabel?: string; agents: AgentDto[]; current: boolean; drag?: RowDragHandlers;
  onSelect: () => void; onTerminal?: () => void; onSchedules?: () => void; onSettings?: () => void; onNewSession?: () => Promise<void>;
}) {
  const openMenu = useContextMenu();
  const live = botLiveState(bot);
  const isNeeds = bot.openAskCount > 0 || live.tone === "needs";
  const isWorking = !isNeeds && live.tone === "working";
  const showTime = !isNeeds && !isWorking && Boolean(bot.lastActivityAt);
  const workerTag = isWorking && bot.activeCount > 0 && !live.label.includes("worker")
    ? `${bot.activeCount} worker${bot.activeCount > 1 ? "s" : ""}`
    : "";
  const statusText = [bot.openAskCount > 0 ? `${needsYouLabel("ask")} (${bot.openAskCount})` : "", live.label, workerTag, live.detail].filter(Boolean).join(" · ");
  const stateClass = `${isNeeds ? " is-needs" : isWorking ? " is-working" : ""}`;
  const dragClass = `${drag?.isDragging ? " is-dragging" : ""}${drag?.dropPos ? ` is-drop-${drag.dropPos}` : ""}`;
  const botMenuItems: ContextMenuItem[] = [
    ...(!current ? [{ label: "Open direct chat", action: onSelect }] : []),
    ...(onTerminal ? [{ label: "Open terminal", action: onTerminal }] : []),
    ...(onSchedules ? [{ label: "Schedules", action: onSchedules }] : []),
    ...(onSettings ? [{ label: "Settings", action: onSettings }] : []),
    ...(onNewSession ? [{ kind: "separator" as const }, { label: "New session", action: onNewSession }] : []),
  ];
  return (
    <div className={`rail-row rail-bot-row${current ? " is-current" : ""}${dragClass}`}
      data-rail-order-kind={drag?.orderKind} data-rail-order-key={drag?.orderKey}
      onPointerDown={drag?.onPointerDown} onClickCapture={drag?.onClickCapture}>
      <button type="button" className={`rail-item rail-bot-item${stateClass}`} data-bot-id={bot.id} data-host-key={hostKey}
        title={`${summarizeBot(bot, agents)} · ${statusText || live.label}${hostLabel ? ` · ${hostLabel}` : ""}`}
        aria-label={isNeeds || isWorking || hostLabel ? [bot.name, hostLabel, isNeeds ? (bot.openAskCount > 0 ? `${needsYouLabel("ask")} (${bot.openAskCount})` : live.label) : isWorking ? live.label : ""].filter(Boolean).join(", ") : undefined}
        aria-current={current ? "page" : undefined} onClick={onSelect}
        onContextMenu={(event) => openMenu(event, botMenuItems)}>
        <BotAvatar name={bot.name} size={18} state="idle" className="rail-bot-avatar" />
        <span className="rail-bot-name">{bot.name}</span>
        {hostLabel && <span className="rail-host-tag">{hostLabel}</span>}
        {hostLabel && (isNeeds || isWorking || showTime) && <span className="rail-host-sep" aria-hidden="true">·</span>}
        {isNeeds ? (
          <span className="rail-bot-indicators">
            <span className="live-dot is-needs" role="img" aria-label={bot.openAskCount > 0 ? needsYouLabel("ask") : live.label} title={statusText || live.label} />
          </span>
        ) : isWorking ? (
          <span className="rail-bot-indicators">
            <span className="rail-bot-working" role="img" aria-label={live.label} title={statusText || live.label}><Icon name="spinner" size={12} className="spin-icon" /></span>
          </span>
        ) : showTime ? (
          <LiveTime at={bot.lastActivityAt} compact className="rail-row-time" />
        ) : null}
      </button>
      <span className="rail-row-actions">
        <RailRowMenu label={`Actions for ${bot.name}`} items={botMenuItems} />
      </span>
    </div>
  );
}
