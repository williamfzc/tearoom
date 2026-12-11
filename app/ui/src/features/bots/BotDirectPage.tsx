/**
 * Bot Direct Chat header, session tab bar, and actions.
 * Owns the Bot header, its menu, session tabs (Main + Side), and the active thread.
 */
import { useLayoutEffect, useRef, useState } from "react";
import * as DropdownMenu from "@radix-ui/react-dropdown-menu";
import { Icon } from "../../components/Icon";
import { botLiveState } from "../../state/liveState";
import { summarizeBot } from "./botCommands";
import { transport } from "../../ipc/transport";
import type { AgentDto, BotSummary, BotThreadSummary, ProjectDetail, RecordDto, TaskSummary } from "../../ipc/types";
import type { PreviewTarget } from "../../components/MediaPreview";
import { BotTabBar } from "./BotTabBar";
import { ProjectThread } from "./ProjectThread";

interface Props {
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

function Status({ bot, thread, project }: { bot: BotSummary; thread?: BotThreadSummary; project?: ProjectDetail | null }) {
  const live = botLiveState(thread ?? bot, project?.botSessions?.[0]);
  if (!live.live) return null;
  return <span className={`state-pill is-compact is-${live.tone}`} title={live.detail || live.label}>
    <span className={`live-dot is-${live.tone}`} aria-hidden="true" />
    <span className="state-pill-text">{live.label}</span>
  </span>;
}

function BotMenu({ bot, project, showSchedules, feedback, onOpenSchedules, onOpenSettings, onTerminal }: {
  bot: BotSummary;
  project: string;
  showSchedules?: boolean;
  feedback: string;
  onOpenSchedules?: (bot: BotSummary) => void;
  onOpenSettings?: (bot: BotSummary) => void;
  onTerminal?: (project: string, bot: string, name: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const item = (label: string, icon: string, action: () => void, name: string) =>
    <DropdownMenu.Item className="menu-item" data-action={name} onSelect={action}><Icon name={icon} size={14} className="menu-item-icon" /><span>{label}</span></DropdownMenu.Item>;
  return <>
    <DropdownMenu.Root modal={false} open={open} onOpenChange={setOpen}>
      <DropdownMenu.Trigger asChild><button type="button" className="icon-button" title="Bot menu" aria-label="Bot menu">
        <Icon name="more" />
      </button></DropdownMenu.Trigger>
      <DropdownMenu.Portal><DropdownMenu.Content className="menu-panel floating-menu" align="end" sideOffset={5}>
        {item("Open terminal", "terminal", () => { setOpen(false); onTerminal?.(project, bot.id, bot.name); }, "open-terminal")}
        {showSchedules && item("Schedules", "clock", () => { setOpen(false); onOpenSchedules?.(bot); }, "schedules")}
        {onOpenSettings && <DropdownMenu.Separator className="menu-separator" />}
        {onOpenSettings && item("Settings", "settings", () => { setOpen(false); onOpenSettings(bot); }, "settings")}
      </DropdownMenu.Content></DropdownMenu.Portal>
    </DropdownMenu.Root>
    {feedback && <span className="bot-recovery-feedback" data-bot-feedback={bot.id} role="status">{feedback}</span>}
  </>;
}

export function BotDirectPage(props: Props) {
  const { bot, activeThreadId, onSelectThread, directProject, loading, agents, records, tasks, onTerminal, onWakeTerminal, onTask, onOpenFile, onOpenSchedules, onOpenSettings, onAddBot, onRefresh, onError } = props;
  const [feedback, setFeedback] = useState("");
  const [resetting, setResetting] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const threadId = activeThreadId || bot?.directProjectId || "";
  useLayoutEffect(() => {
    setFeedback("");
    if (timer.current) { clearTimeout(timer.current); timer.current = null; }
  }, [threadId]);
  useLayoutEffect(() => () => { if (timer.current) clearTimeout(timer.current); }, []);

  if (!bot) return <section className="f6-canvas project-workspace is-thread bot-direct-page">
    <header className="f6-head" data-tauri-drag-region="deep"><div className="f6-head-left" /><div className="head-actions" /></header>
    <div className="empty-panel"><p className="muted">No bots yet. Create a Bot to connect an Agent CLI.</p>
      <button type="button" className="primary" onClick={onAddBot}>+ New Bot</button></div>
  </section>;

  const activeThread = bot.threads?.find((t) => t.id === threadId);
  const project: ProjectDetail = directProject || {
    id: threadId, number: 0, title: activeThread?.title || bot.name, bots: [bot.id], created: "", filesDir: "", needsYou: [], joinRecipe: "",
    counts: { needsYou: 0, activeWorkers: 0, todo: 0, inProgress: 0, waiting: 0, delivered: 0, canceled: 0 }, tasks: [], botSessions: [],
  };
  const scheduleCount = threadId === bot.directProjectId ? (directProject?.openWakes?.length ?? 0) : 0;

  const startNewSession = async () => {
    if (!threadId || resetting) return;
    setResetting(true);
    onError?.(null);
    try {
      await transport.projectNewSession({ project: threadId, bot: bot.id, confirm: true });
      setFeedback("New session started");
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(() => setFeedback(""), 5000);
      await onRefresh?.();
    } catch (error) {
      onError?.(error);
    } finally {
      setResetting(false);
    }
  };

  const summary = summarizeBot(bot, agents);

  return <section className="f6-canvas project-workspace is-thread bot-direct-page">
    <header className="f6-head" data-tauri-drag-region="deep">
      <div className="f6-head-left">
        <h1 className="room-title">{bot.name}</h1>
        <Status bot={bot} thread={activeThread} project={directProject} />
        {summary && <span className="bot-model-badge" title={summary}>{summary}</span>}
      </div>
      <div className="head-actions">
        {scheduleCount > 0 && (
          <button type="button" className="secondary" onClick={() => onOpenSchedules?.(bot)}>
            {`Schedules ${scheduleCount}`}
          </button>
        )}
        {threadId && <BotMenu bot={bot} project={threadId} showSchedules={scheduleCount === 0} feedback={feedback} onOpenSchedules={onOpenSchedules} onOpenSettings={onOpenSettings} onTerminal={onTerminal} />}
      </div>
    </header>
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
    <div className="bot-thread-host" data-bot-thread={bot.id} data-active-thread={threadId} style={{ display: "flex", flex: 1, minHeight: 0, minWidth: 0, flexDirection: "column" }}>
      <ProjectThread key={threadId} project={project} loading={loading} records={records} bots={[bot]} tasks={tasks} onTask={onTask} onOpenFile={onOpenFile} onTerminal={onTerminal} onWakeTerminal={onWakeTerminal} onRefresh={onRefresh} onError={onError} />
    </div>
  </section>;
}
