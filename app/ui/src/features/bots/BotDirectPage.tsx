/**
 * Bot Direct Chat header and recovery controls.
 * Keeps React-owned status and actions above the legacy Project thread host.
 */
import { useLayoutEffect, useRef, useState } from "react";
import { botLiveState } from "../../../live-state.js";
import { summarizeBot } from "../../../bot-form.js";
import { transport } from "../../ipc/transport";
import type { AgentDto, BotSession, BotSummary, ProjectDetail } from "../../ipc/types";

interface Props {
  bot: BotSummary | null;
  directProject?: ProjectDetail | null;
  agents: AgentDto[];
  thread: HTMLElement | null;
  onTerminal?: (project: string, bot: string, name: string) => void;
  onOpenSettings?: (bot: BotSummary) => void;
  onAddBot?: () => void;
  onRefresh?: () => Promise<unknown> | unknown;
  onError?: (error: unknown) => void;
}

function Status({ bot, project }: { bot: BotSummary; project?: ProjectDetail | null }) {
  const live = (botLiveState as (bot: BotSummary, session?: BotSession | null) => ReturnType<typeof botLiveState>)(bot, project?.botSessions?.[0]);
  return <span className={`state-pill is-compact is-${live.tone}`} title={live.detail || live.label}>
    <span className={`live-dot is-${live.tone}`} aria-hidden="true" />
    <span className="state-pill-text">{live.label}</span>
  </span>;
}

function RecoveryMenu({ bot, project, onRefresh, onError }: Pick<Props, "bot" | "onRefresh" | "onError"> & { project: string }) {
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
    <button type="button" className="menu-item" data-action={name} onClick={action}>{label}</button>;
  return <>
    <details className="menu" open={open} onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary className="icon-button" title="Bot recovery" aria-label="Bot recovery menu">
        <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"><circle cx="3" cy="8" r="1"/><circle cx="8" cy="8" r="1"/><circle cx="13" cy="8" r="1"/></svg>
      </summary>
      <div className="menu-panel">
        {item("New session", () => void run(() => transport.projectNewSession({ project, bot: bot.id, confirm: true }), "New session started"), "new-session")}
        {item("Restart Bot session", () => void run(() => transport.projectRestart({ project, bot: bot.id, confirm: true }), "Bot session restarted"), "restart-bot")}
        {item("Retry / reset delivery", () => void run(() => transport.resetKnock({ project, bot: bot.id }), "Delivery retry reset"), "reset-delivery")}
      </div>
    </details>
    {feedback && <span className="bot-recovery-feedback" data-bot-feedback={bot.id} role="status">{feedback}</span>}
  </>;
}

export function BotDirectPage(props: Props) {
  const { bot, directProject, agents, thread, onTerminal, onOpenSettings, onAddBot, onRefresh, onError } = props;
  const host = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (host.current && thread && thread.parentElement !== host.current) host.current.replaceChildren(thread);
  }, [thread]);
  if (!bot) return <section className="f6-canvas project-workspace is-thread bot-direct-page">
    <header className="f6-head" data-tauri-drag-region="deep"><div className="f6-head-left" /><div className="head-actions" /></header>
    <div className="empty-panel"><p className="muted">No bots yet. Create a Bot to connect an Agent CLI.</p>
      <button type="button" className="primary" onClick={onAddBot}>+ New Bot</button></div>
  </section>;
  return <section className="f6-canvas project-workspace is-thread bot-direct-page">
    <header className="f6-head" data-tauri-drag-region="deep">
      <div className="f6-head-left">
        <h1 className="room-title">{bot.name}</h1>
        <Status bot={bot} project={directProject} />
        <span className="bot-model-badge">{summarizeBot(bot, agents)}</span>
      </div>
      <div className="head-actions">
        {bot.directProjectId && <button type="button" className="secondary" onClick={() => onTerminal?.(bot.directProjectId, bot.id, bot.name)}>&gt;_ Terminal</button>}
        <button type="button" className="secondary" onClick={() => onOpenSettings?.(bot)}>Settings</button>
        {bot.directProjectId && <RecoveryMenu bot={bot} project={bot.directProjectId} onRefresh={onRefresh} onError={onError} />}
      </div>
    </header>
    <div className="bot-thread-host" ref={host} data-bot-thread={bot.id}
      style={{ display: "flex", flex: 1, minHeight: 0, minWidth: 0, flexDirection: "column" }} />
  </section>;
}
