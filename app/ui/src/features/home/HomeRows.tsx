// Row renderers for the global Home overview (Needs-you, Running, and Delivered items).
// Uses non-nested interactive controls so terminal triggers sit beside row triggers cleanly.
import { Icon } from "../../components/Icon";
import { LiveTime } from "../../components/LiveTime";
import { copyText, useContextMenu, type ContextMenuItem } from "../../components/ContextMenu";
import { needsYouLabel, taskStatusLabels } from "../../presentation";
import type { HomeDeliveredItem, HomeNeedItem, HomeRunningItem } from "../../state/homeSummary";
import type { BotSummary, TaskSummary } from "../../ipc/types";

function taskMenuItems(task: TaskSummary, onTask: (id: string) => void): ContextMenuItem[] {
  return [
    { label: "Open Task", action: () => onTask(task.id) },
    ...(task.number ? [{ label: `Copy #${task.number}`, action: () => copyText(`#${task.number}`) }] : []),
    { label: "Copy title", action: () => copyText(task.title) },
  ];
}

function taskSummaryLine(task: TaskSummary): string {
  const activity = task.latestActivity;
  return (
    (activity?.kind === "worker_active" && activity.text)
    || (activity?.kind !== "worker_active" && activity?.kind !== "task_created" && activity?.text)
    || task.statusNote
    || String(task.description || "").split("\n")[0]
    || ""
  );
}

function needTaskSignal(item: Extract<HomeNeedItem, { kind: "task" }>, bots: BotSummary[]) {
  if (item.ask) {
    const author = item.ask.author && item.ask.author !== "owner"
      ? ` · @${bots.find((bot) => bot.id === item.ask!.author)?.name || item.ask.author}`
      : "";
    return `Decision${author}`;
  }
  return item.reasons.map(needsYouLabel).join(" · ");
}

export function NeedRow({ item, bots, activeTaskId, onTask, onSelectBot, onBotTerminal }: {
  item: HomeNeedItem;
  bots: BotSummary[];
  activeTaskId: string | null;
  onTask: (id: string) => void;
  onSelectBot: (id: string) => void;
  onBotTerminal: (project: string, bot: string, name: string) => void;
}) {
  const openMenu = useContextMenu();
  if (item.kind === "task") {
    const note = item.ask?.text || taskSummaryLine(item.task);
    return (
      <button type="button" className="task-row" data-task-id={item.task.id}
        aria-current={item.task.id === activeTaskId ? "true" : undefined}
        onClick={() => onTask(item.task.id)}
        onContextMenu={(event) => openMenu(event, taskMenuItems(item.task, onTask))}>
        <span className="task-row-glyph"><span className="live-dot is-needs" role="img" aria-label="Needs attention" /></span>
        <span className="task-row-main">
          <span className="task-row-line">
            <span className="task-row-num">#{item.task.number || ""}</span>
            <span className="task-row-title">{item.task.title}</span>
            <span className="home-row-scope">{item.projectTitle}</span>
          </span>
          {note && <span className="task-row-note">{note}</span>}
        </span>
        <span className="task-row-side">
          <span className="task-row-state">{taskStatusLabels[item.task.status] || item.task.status}</span>
          <span className="needs-you-badge">{needTaskSignal(item, bots)}</span>
        </span>
      </button>
    );
  }
  return (
    <div className="task-row home-action-row" data-home-bot-id={item.bot.id}
      onContextMenu={(event) => openMenu(event, [
        { label: "Open direct chat", action: () => onSelectBot(item.bot.id) },
        ...(item.bot.directProjectId ? [{ label: "Open terminal", action: () => onBotTerminal(item.bot.directProjectId, item.bot.id, item.bot.name) }] : []),
      ])}>
      <button type="button" className="home-row-trigger" onClick={() => onSelectBot(item.bot.id)}>
        <span className="task-row-glyph"><span className="live-dot is-needs" role="img" aria-label="Needs attention" /></span>
        <span className="task-row-main">
          <span className="task-row-line">
            <span className="task-row-title">@{item.bot.name}</span>
            <span className="home-row-scope">Direct chat</span>
          </span>
          {item.detail && <span className="task-row-note">{item.detail}</span>}
        </span>
      </button>
      <span className="task-row-side home-row-side-actions">
        <span className="needs-you-badge">{item.reasonLabel}</span>
        {item.isTerminalBlocked && item.bot.directProjectId && (
          <button type="button" className="terminal-trigger" aria-label={`Open ${item.bot.name} terminal`}
            onClick={() => onBotTerminal(item.bot.directProjectId, item.bot.id, item.bot.name)}>
            <Icon name="terminal" size={14} />
          </button>
        )}
      </span>
    </div>
  );
}

export function RunningRow({ item, activeTaskId, onTask, onSelectProject, onSelectBot, onWakeTerminal }: {
  item: HomeRunningItem;
  activeTaskId: string | null;
  onTask: (id: string) => void;
  onSelectProject: (id: string) => void;
  onSelectBot: (id: string) => void;
  onWakeTerminal: (project: string, seq: number, occurrence: number) => void;
}) {
  const openMenu = useContextMenu();
  if (item.kind === "task") {
    const note = taskSummaryLine(item.task);
    return (
      <button type="button" className="task-row is-live" data-task-id={item.task.id}
        aria-current={item.task.id === activeTaskId ? "true" : undefined}
        onClick={() => onTask(item.task.id)}
        onContextMenu={(event) => openMenu(event, taskMenuItems(item.task, onTask))}>
        <span className="task-row-glyph"><span className={`live-dot is-${item.progress.tone}`} role="img" aria-label={item.progress.label} /></span>
        <span className="task-row-main">
          <span className="task-row-line">
            <span className="task-row-num">#{item.task.number || ""}</span>
            <span className="task-row-title">{item.task.title}</span>
            <span className="home-row-scope">{item.projectTitle}</span>
          </span>
          {note && <span className="task-row-note">{note}</span>}
        </span>
        <span className="task-row-side">
          <span className="task-live-text">
            <span>{item.progress.label}</span>
            {item.startedMs != null && <LiveTime since={item.startedMs} />}
          </span>
        </span>
      </button>
    );
  }
  if (item.kind === "bot") {
    return (
      <button type="button" className="task-row is-live" data-home-bot-id={item.bot.id}
        onClick={() => onSelectBot(item.bot.id)}
        onContextMenu={(event) => openMenu(event, [
          { label: "Open direct chat", action: () => onSelectBot(item.bot.id) },
        ])}>
        <span className="task-row-glyph"><span className={`live-dot is-${item.tone}`} role="img" aria-label={item.label} /></span>
        <span className="task-row-main">
          <span className="task-row-line">
            <span className="task-row-title">@{item.bot.name}</span>
            <span className="home-row-scope">Direct chat</span>
          </span>
          {item.detail && <span className="task-row-note">{item.detail}</span>}
        </span>
        <span className="task-row-side">
          <span className="task-live-text">
            <span>{item.label}</span>
          </span>
        </span>
      </button>
    );
  }
  const { wake } = item;
  const openTarget = () => {
    if (wake.taskId) onTask(wake.taskId);
    else if (wake.botId) onSelectBot(wake.botId);
    else onSelectProject(wake.projectId);
  };
  return (
    <div className="task-row is-live home-wake-row" data-home-wake={`${wake.projectId}:${wake.seq}`}>
      <button type="button" className="home-row-trigger" onClick={openTarget}>
        <span className="task-row-glyph"><span className="live-dot is-working" role="img" aria-label="Wake running" /></span>
        <span className="task-row-main">
          <span className="task-row-line">
            <span className="task-row-num">e{wake.seq}</span>
            <span className="task-row-title">{wake.text}</span>
            <span className="home-row-scope">{wake.projectTitle}</span>
          </span>
        </span>
      </button>
      <span className="task-row-side home-row-side-actions">
        <span className="task-live-text">
          <span>{wake.kind === "worker" ? "Wake worker" : "Wake"}</span>
          <LiveTime since={wake.startedMs} />
        </span>
        <button type="button" className="terminal-trigger" aria-label="Open Wake terminal"
          onClick={() => onWakeTerminal(wake.projectId, wake.seq, wake.occurrence)}>
          <Icon name="terminal" size={14} />
        </button>
      </span>
    </div>
  );
}

export function DeliveredRow({ item, bots, activeTaskId, onTask }: {
  item: HomeDeliveredItem;
  bots: BotSummary[];
  activeTaskId: string | null;
  onTask: (id: string) => void;
}) {
  const openMenu = useContextMenu();
  const assignees = (item.task.assignees || []).slice(0, 2)
    .map((id) => `@${bots.find((bot) => bot.id === id)?.name || id}`).join(" ");
  const note = taskSummaryLine(item.task);
  return (
    <button type="button" className="task-row" data-task-id={item.task.id}
      aria-current={item.task.id === activeTaskId ? "true" : undefined}
      onClick={() => onTask(item.task.id)}
      onContextMenu={(event) => openMenu(event, taskMenuItems(item.task, onTask))}>
      <span className="task-row-glyph delivered" aria-hidden="true"><Icon name="done" size={14} /></span>
      <span className="task-row-main">
        <span className="task-row-line">
          <span className="task-row-num">#{item.task.number || ""}</span>
          <span className="task-row-title">{item.task.title}</span>
          <span className="home-row-scope">{item.projectTitle}</span>
        </span>
        {note && <span className="task-row-note">{note}</span>}
      </span>
      <span className="task-row-side">
        <span className="task-row-time">
          {assignees && `${assignees} · `}
          <LiveTime at={item.at} className="task-row-relative" />
        </span>
      </span>
    </button>
  );
}
