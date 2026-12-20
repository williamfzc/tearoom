/**
 * Bot Direct Chat header and active thread.
 * Owns the Bot header (with inline Main/Side session tabs and `+` menu) and the active thread.
 */
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import * as DropdownMenu from "@radix-ui/react-dropdown-menu";
import { Icon } from "../../components/Icon";
import { botLiveState, botSessionStoppable } from "../../state/liveState";
import { summarizeBot } from "./botCommands";
import { availableSlashCommands, executeSlashCommand } from "./slashCommands";
import { transport } from "../../ipc/transport";
import type { AgentDto, BotSummary, BotThreadSummary, ProjectDetail, RecordDto, TaskSummary } from "../../ipc/types";
import type { PreviewTarget } from "../../components/MediaPreview";
import { BotTabBar } from "./BotTabBar";
import { ProjectThread } from "./ProjectThread";

interface Props {
  hostKey?: string;
  hostLabel?: string;
  bot: BotSummary | null;
  activeThreadId?: string;
  onSelectThread?: (threadId: string) => void;
  directProject?: ProjectDetail | null;
  loading?: boolean;
  agents: AgentDto[];
  records: RecordDto[];
  tasks?: TaskSummary[];
  onTerminal?: (project: string, bot: string, name: string) => void;
  onWakeTerminal?: (project: string, seq: number, occurrence: number) => void;
  onTask?: (id: string) => void;
  onOpenFile?: (target: PreviewTarget) => void;
  onOpenSchedules?: (bot: BotSummary) => void;
  onOpenSettings?: (bot: BotSummary) => void;
  onAddBot?: () => void;
  onRefresh?: () => Promise<unknown> | unknown;
  onError?: (error: unknown) => void;
}

export function BotStatus({ bot, thread, project, onTerminal }: { bot: BotSummary; thread?: BotThreadSummary; project?: ProjectDetail | null; onTerminal?: () => void }) {
  const live = botLiveState(thread ?? bot, project?.botSessions?.find((session) => session.bot === bot.id));
  if (!live.live || live.tone === "working") return null;
  const inner = <>
    <span className={`live-dot is-${live.tone}`} aria-hidden="true" />
    <span className="state-pill-text">{live.label}</span>
  </>;
  if (onTerminal) {
    return <button type="button" data-drawer-trigger className={`state-pill is-compact is-clickable is-${live.tone}`}
      title={`${live.detail || live.label} — click to open terminal`} aria-label={`Open @${bot.name} terminal`} onClick={onTerminal}>
      {inner}
    </button>;
  }
  return <span className={`state-pill is-compact is-${live.tone}`} title={live.detail || live.label}>{inner}</span>;
}

function BotMenu({ bot, showSchedules, feedback, onOpenSchedules, onOpenSettings }: {
  bot: BotSummary;
  showSchedules?: boolean;
  feedback: string;
  onOpenSchedules?: (bot: BotSummary) => void;
  onOpenSettings?: (bot: BotSummary) => void;
}) {
  const [open, setOpen] = useState(false);
  if (!showSchedules && !onOpenSettings) {
    return feedback ? <span className="bot-recovery-feedback" data-bot-feedback={bot.id} role="status">{feedback}</span> : null;
  }
  const item = (label: string, icon: string, action: () => void, name: string) =>
    <DropdownMenu.Item className="menu-item" data-action={name} onSelect={action}><Icon name={icon} size={14} className="menu-item-icon" /><span>{label}</span></DropdownMenu.Item>;
  return <>
    <DropdownMenu.Root modal={false} open={open} onOpenChange={setOpen}>
      <DropdownMenu.Trigger asChild><button type="button" className="icon-button" title="Bot menu" aria-label="Bot menu">
        <Icon name="more" />
      </button></DropdownMenu.Trigger>
      <DropdownMenu.Portal><DropdownMenu.Content className="menu-panel floating-menu" align="end" sideOffset={5}>
        {showSchedules && item("Schedules", "clock", () => { setOpen(false); onOpenSchedules?.(bot); }, "schedules")}
        {showSchedules && onOpenSettings && <DropdownMenu.Separator className="menu-separator" />}
        {onOpenSettings && item("Settings", "settings", () => { setOpen(false); onOpenSettings(bot); }, "settings")}
      </DropdownMenu.Content></DropdownMenu.Portal>
    </DropdownMenu.Root>
    {feedback && <span className="bot-recovery-feedback" data-bot-feedback={bot.id} role="status">{feedback}</span>}
  </>;
}

export function BotDirectPage(props: Props) {
  const { hostKey = "local", hostLabel, bot, activeThreadId, onSelectThread, directProject, loading, agents, records, tasks, onTerminal, onWakeTerminal, onTask, onOpenFile, onOpenSchedules, onOpenSettings, onAddBot, onRefresh, onError } = props;
  const [feedback, setFeedback] = useState("");
  const [resetting, setResetting] = useState(false);
  const [stopping, setStopping] = useState<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const openTerminalRef = useRef<(() => void) | undefined>(undefined);
  const threadId = activeThreadId || bot?.directProjectId || "";
  openTerminalRef.current = bot && threadId && onTerminal ? () => onTerminal(threadId, bot.id, bot.name) : undefined;
  useLayoutEffect(() => {
    setFeedback("");
    if (timer.current) { clearTimeout(timer.current); timer.current = null; }
  }, [threadId]);
  useLayoutEffect(() => () => { if (timer.current) clearTimeout(timer.current); }, []);
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.repeat || event.altKey || event.shiftKey) return;
      if (!(event.metaKey || event.ctrlKey) || event.key.toLowerCase() !== "j") return;
      if (!openTerminalRef.current || document.querySelector("#modal-host")) return;
      event.preventDefault();
      openTerminalRef.current();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  if (!bot) return <section className="f6-canvas project-workspace is-thread bot-direct-page">
    <header className="f6-head" data-tauri-drag-region="deep"><div className="f6-head-left" /><div className="head-actions" /></header>
    <div className="empty-panel"><p className="muted">No bots yet. Create a Bot to connect an Agent CLI.</p>
      {transport.supports("bot_create") && <button type="button" className="primary" onClick={onAddBot}>+ New Bot</button>}</div>
  </section>;

  const activeThread = bot.threads?.find((t) => t.id === threadId);
  const project: ProjectDetail = directProject || {
    id: threadId, number: 0, title: activeThread?.title || bot.name, bots: [bot.id], created: "", projectDir: "", filesDir: "", needsYou: [], joinRecipe: "",
    counts: { needsYou: 0, activeWorkers: 0, todo: 0, inProgress: 0, waiting: 0, delivered: 0, canceled: 0 }, tasks: [], botSessions: [],
  };
  const scheduleCount = threadId === bot.directProjectId ? (directProject?.openWakes?.length ?? 0) : 0;

  const showFeedback = (message: string) => {
    setFeedback(message);
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => setFeedback(""), 5000);
  };

  const startNewSession = async () => {
    if (!threadId || resetting) return;
    setResetting(true);
    onError?.(null);
    try {
      await transport.projectNewSession({ project: threadId, bot: bot.id, confirm: true });
      showFeedback("New session started");
      await onRefresh?.();
    } catch (error) {
      onError?.(error);
    } finally {
      setResetting(false);
    }
  };

  const session = directProject?.id === threadId ? directProject.botSessions?.find((item) => item.bot === bot.id) : undefined;
  const stopBot = async () => {
    if (!threadId || stopping) return;
    setStopping(threadId);
    onError?.(null);
    try {
      await transport.projectRestart({ project: threadId, bot: bot.id, confirm: true, stop: true });
      showFeedback("Bot stopped");
      await onRefresh?.();
    } catch (error) {
      onError?.(error);
    } finally {
      setStopping(null);
    }
  };
  const summary = summarizeBot(bot, agents);
  const slashCommands = availableSlashCommands({ bot, agents, session });
  const handleSlashCommand = (text: string) => executeSlashCommand({
    text, bot, threadId, agents, session, onNewSession: startNewSession, onFeedback: showFeedback, onRefresh,
  });

  const openTerminal = threadId && onTerminal ? () => onTerminal(threadId, bot.id, bot.name) : undefined;
  return <section className="f6-canvas project-workspace is-thread bot-direct-page">
    <header className="f6-head" data-tauri-drag-region="deep">
      <div className="f6-head-left">
        <h1 className="room-title">{bot.name}</h1>
        {hostLabel && <span className="host-context-label">{hostLabel}</span>}
        <BotStatus bot={bot} thread={activeThread} project={directProject} onTerminal={openTerminal} />
        {summary && <span className="bot-model-badge" title={summary}>{summary}</span>}
        {threadId && (
          <BotTabBar
            bot={bot}
            activeThreadId={threadId}
            activeRecordCount={records.length}
            busy={resetting}
            onSelect={(id) => onSelectThread?.(id)}
            onNewSession={() => void startNewSession()}
            onRefresh={onRefresh}
            onError={onError}
          />
        )}
      </div>
      <div className="head-actions">
        {scheduleCount > 0 && (
          <button type="button" className="secondary" onClick={() => onOpenSchedules?.(bot)}>
            {`Schedules ${scheduleCount}`}
          </button>
        )}
        {openTerminal && (
          <button
            type="button"
            className="icon-button"
            data-drawer-trigger
            title="Open terminal (⌘J)"
            aria-label="Open terminal"
            onClick={openTerminal}
          >
            <Icon name="terminal" />
          </button>
        )}
        {threadId && <BotMenu bot={bot} showSchedules={scheduleCount === 0} feedback={feedback} onOpenSchedules={onOpenSchedules} onOpenSettings={transport.supports("bot_update") ? onOpenSettings : undefined} />}
      </div>
    </header>
    <div className="bot-thread-host" data-bot-thread={bot.id} data-active-thread={threadId} style={{ display: "flex", flex: 1, minHeight: 0, minWidth: 0, flexDirection: "column" }}>
      <ProjectThread key={`${hostKey}:${threadId}`} hostKey={hostKey} project={project} loading={loading} records={records} bots={[bot]} tasks={tasks} onTask={onTask} onOpenFile={onOpenFile} onTerminal={onTerminal} onWakeTerminal={onWakeTerminal} onRefresh={onRefresh} onError={onError} slashCommands={slashCommands} onSlashCommand={handleSlashCommand} stopAction={threadId && (botSessionStoppable(session) || stopping === threadId) ? { onStop: () => void stopBot(), pending: Boolean(stopping) } : undefined} />
    </div>
  </section>;
}
