/**
 * Bot Direct Chat header and actions.
 * Owns the Bot header, its menu, and its Project-backed direct thread.
 */
import { useLayoutEffect, useRef, useState } from "react";
import * as DropdownMenu from "@radix-ui/react-dropdown-menu";
import { Icon } from "../../components/Icon";
import { botLiveState } from "../../state/liveState";
import { summarizeBot } from "./botCommands";
import { transport } from "../../ipc/transport";
import type { AgentDto, BotSummary, ProjectDetail, RecordDto, TaskSummary } from "../../ipc/types";
import type { PreviewTarget } from "../../components/MediaPreview";
import { ProjectThread } from "./ProjectThread";

interface Props {
  bot: BotSummary | null;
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

function Status({ bot, project }: { bot: BotSummary; project?: ProjectDetail | null }) {
  const live = botLiveState(bot, project?.botSessions?.[0]);
  if (!live.live) return null;
  return <span className={`state-pill is-compact is-${live.tone}`} title={live.detail || live.label}>
    <span className={`live-dot is-${live.tone}`} aria-hidden="true" />
    <span className="state-pill-text">{live.label}</span>
  </span>;
}

function BotMenu({ bot, project, showSchedules, onOpenSchedules, onTerminal, onRefresh, onError }: Pick<Props, "bot" | "onOpenSchedules" | "onTerminal" | "onRefresh" | "onError"> & { project: string; showSchedules?: boolean }) {
  const [open, setOpen] = useState(false);
  const [feedback, setFeedback] = useState("");
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useLayoutEffect(() => () => { if (timer.current) clearTimeout(timer.current); }, []);
  if (!bot) return null;
  const run = async (operation: () => Promise<unknown>, message: string) => {
    setOpen(false);
    onError?.(null);
    try {
      await operation();
      setFeedback(message);
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(() => setFeedback(""), 5000);
      await onRefresh?.();
    } catch (error) { onError?.(error); }
  };
  const item = (label: string, action: () => void, name: string) =>
    <DropdownMenu.Item className="menu-item" data-action={name} onSelect={action}>{label}</DropdownMenu.Item>;
  return <>
    <DropdownMenu.Root open={open} onOpenChange={setOpen}>
      <DropdownMenu.Trigger asChild><button type="button" className="icon-button" title="Bot menu" aria-label="Bot menu">
        <Icon name="more" />
      </button></DropdownMenu.Trigger>
      <DropdownMenu.Portal><DropdownMenu.Content className="menu-panel floating-menu" align="end" sideOffset={5}>
        {showSchedules && item("Schedules", () => { setOpen(false); onOpenSchedules?.(bot); }, "schedules")}
        {item("Open terminal", () => { setOpen(false); onTerminal?.(project, bot.id, bot.name); }, "open-terminal")}
        {item("New session", () => void run(() => transport.projectNewSession({ project, bot: bot.id, confirm: true }), "New session started"), "new-session")}
      </DropdownMenu.Content></DropdownMenu.Portal>
    </DropdownMenu.Root>
    {feedback && <span className="bot-recovery-feedback" data-bot-feedback={bot.id} role="status">{feedback}</span>}
  </>;
}

export function BotDirectPage(props: Props) {
  const { bot, directProject, loading, agents, records, tasks, onTerminal, onWakeTerminal, onTask, onOpenFile, onOpenSchedules, onOpenSettings, onAddBot, onRefresh, onError } = props;
  if (!bot) return <section className="f6-canvas project-workspace is-thread bot-direct-page">
    <header className="f6-head" data-tauri-drag-region="deep"><div className="f6-head-left" /><div className="head-actions" /></header>
    <div className="empty-panel"><p className="muted">No bots yet. Create a Bot to connect an Agent CLI.</p>
      <button type="button" className="primary" onClick={onAddBot}>+ New Bot</button></div>
  </section>;
  const project: ProjectDetail = directProject || {
    id: bot.directProjectId, number: 0, title: bot.name, bots: [bot.id], created: "", filesDir: "", needsYou: [], joinRecipe: "",
    counts: { needsYou: 0, activeWorkers: 0, todo: 0, inProgress: 0, waiting: 0, delivered: 0, canceled: 0 }, tasks: [], botSessions: [],
  };
  const scheduleCount = directProject?.openWakes?.length ?? 0;
  return <section className="f6-canvas project-workspace is-thread bot-direct-page">
    <header className="f6-head" data-tauri-drag-region="deep">
      <div className="f6-head-left">
        <h1 className="room-title">{bot.name}</h1>
        <Status bot={bot} project={directProject} />
        <span className="bot-model-badge">{summarizeBot(bot, agents)}</span>
      </div>
      <div className="head-actions">
        {scheduleCount > 0 && (
          <button type="button" className="secondary" onClick={() => onOpenSchedules?.(bot)}>
            {`Schedules ${scheduleCount}`}
          </button>
        )}
        <button type="button" className="secondary" onClick={() => onOpenSettings?.(bot)}>Settings</button>
        {bot.directProjectId && <BotMenu bot={bot} project={bot.directProjectId} showSchedules={scheduleCount === 0} onOpenSchedules={onOpenSchedules} onTerminal={onTerminal} onRefresh={onRefresh} onError={onError} />}
      </div>
    </header>
    <div className="bot-thread-host" data-bot-thread={bot.id} style={{ display: "flex", flex: 1, minHeight: 0, minWidth: 0, flexDirection: "column" }}>
      <ProjectThread project={project} loading={loading} records={records} bots={[bot]} tasks={tasks} onTask={onTask} onOpenFile={onOpenFile} onTerminal={onTerminal} onWakeTerminal={onWakeTerminal} onRefresh={onRefresh} onError={onError} />
    </div>
  </section>;
}
