// Workspace navigation in the Outside UI layer.
// Owns keyed Project and Bot rows and the controls that change the active view.
import { Icon } from "../../components/Icon";
import { useContextMenu } from "../../components/ContextMenu";
import { useConfirm } from "../../components/WorkspaceDialog";
import { transport } from "../../ipc/transport";
import { summarizeBot } from "../bots/botCommands";
import { homeCounts } from "../../state/homeSummary";
import { botLiveState } from "../../state/liveState";
import { needsYouLabel } from "../../presentation";
import type { AgentDto, BotSummary, ProjectSummary, WorkspaceSnapshot } from "../../ipc/types";

interface RailProps {
  snapshot: WorkspaceSnapshot;
  selected: { kind: string; id: string | null };
  agents: AgentDto[];
  onNavigate: (kind: "home" | "project" | "bot" | "settings", id: string | null) => void;
  onCreate: (kind: "project" | "bot" | "task", projectId?: string) => void;
  onBotTerminal?: (project: string, bot: string, name: string) => void;
  onOpenBotSchedules?: (bot: BotSummary) => void;
  onOpenBotSettings?: (bot: BotSummary) => void;
  onRefresh?: () => Promise<unknown> | void;
  onError?: (error: unknown) => void;
}

function ProjectRow({ project, current, onSelect, onNewTask, onDelete }: {
  project: ProjectSummary;
  current: boolean;
  onSelect: () => void;
  onNewTask: () => void;
  onDelete: () => Promise<void>;
}) {
  const openMenu = useContextMenu();
  const counts = project.counts;
  const attention = counts?.needsYou ?? 0;
  const running = counts?.activeWorkers ?? 0;
  const open = (counts?.todo ?? 0) + (counts?.inProgress ?? 0) + (counts?.waiting ?? 0);
  const badge = attention > 0
    ? { count: attention, tone: "warn", dot: "needs", label: `${attention} need your attention` }
    : running > 0
      ? { count: running, tone: "live", dot: "working", label: `${running} worker${running > 1 ? "s" : ""} running` }
      : { count: open, tone: "muted", dot: "", label: `${open} open tasks` };

  return (
    <button type="button" className="rail-item rail-project-item" data-project-id={project.id}
      aria-current={current ? "page" : undefined} onClick={onSelect}
      onContextMenu={(event) => openMenu(event, [
        ...(!current ? [{ label: "Open Project", action: onSelect }] : []),
        { label: "New Task", action: onNewTask },
        { kind: "separator" },
        { label: "Delete Project", danger: true, action: onDelete },
      ])}
      aria-label={badge.count > 0 ? `${project.title}, ${badge.label}` : undefined}>
      <span className="rail-item-title">{project.title}</span>
      {badge.dot && <span className={`live-dot is-${badge.dot}`} aria-hidden="true" />}
      {badge.count > 0 && <span className={`rail-count-${badge.tone}`}>{badge.count}</span>}
    </button>
  );
}

function BotRow({ bot, agents, current, onSelect, onTerminal, onSchedules, onSettings, onNewSession }: {
  bot: BotSummary;
  agents: AgentDto[];
  current: boolean;
  onSelect: () => void;
  onTerminal?: () => void;
  onSchedules?: () => void;
  onSettings?: () => void;
  onNewSession?: () => Promise<void>;
}) {
  const openMenu = useContextMenu();
  const live = botLiveState(bot);
  const showDot = bot.openAskCount > 0 || live.live;
  const dotTone = bot.openAskCount > 0 ? "needs" : live.tone;
  return (
    <button type="button" className="rail-item rail-bot-item" data-bot-id={bot.id}
      title={`${summarizeBot(bot, agents)} · ${live.label}`} aria-current={current ? "page" : undefined} onClick={onSelect}
      onContextMenu={(event) => openMenu(event, [
        ...(!current ? [{ label: "Open direct chat", action: onSelect }] : []),
        ...(onTerminal ? [{ label: "Open terminal", action: onTerminal }] : []),
        ...(onSchedules ? [{ label: "Schedules", action: onSchedules }] : []),
        ...(onSettings ? [{ label: "Settings", action: onSettings }] : []),
        ...(onNewSession ? [{ kind: "separator" as const }, { label: "New session", action: onNewSession }] : []),
      ])}>
      <span className="rail-bot-meta">
        <span className="rail-bot-name">{bot.name}</span>
        {bot.openAskCount > 0
          ? <span className="rail-bot-ask">{needsYouLabel("ask")} ({bot.openAskCount})</span>
          : live.live && <span className={`rail-bot-status is-${live.tone}`}>
            {live.detail ? `${live.label} · ${live.detail}` : live.label}
          </span>}
      </span>
      {showDot && <span className={`live-dot is-${dotTone}`} role="img" aria-label={bot.openAskCount > 0 ? needsYouLabel("ask") : live.label} title={live.label} />}
    </button>
  );
}

export function WorkspaceRail({ snapshot, selected, agents, onNavigate, onCreate, onBotTerminal, onOpenBotSchedules, onOpenBotSettings, onRefresh, onError }: RailProps) {
  const confirm = useConfirm();
  const { needs, running } = homeCounts(snapshot);
  const homeBadge = needs > 0
    ? { count: needs, tone: "warn", dot: "needs", label: `Home, ${needs} need your attention` }
    : running > 0
      ? { count: running, tone: "live", dot: "working", label: `Home, ${running} running` }
      : { count: 0, tone: "muted", dot: "", label: undefined };
  const deleteProject = async (project: ProjectSummary) => {
    if (!await confirm({ title: `Delete Project “${project.title}”?`, message: "All Tasks and records in this Project will be permanently removed.", confirmLabel: "Delete Project", danger: true })) return;
    onError?.(null);
    try { await transport.projectDelete({ project: project.id, confirm: true }); await onRefresh?.(); }
    catch (error) { onError?.(error); }
  };
  const newBotSession = async (bot: BotSummary) => {
    if (!bot.directProjectId) return;
    onError?.(null);
    try { await transport.projectNewSession({ project: bot.directProjectId, bot: bot.id, confirm: true }); await onRefresh?.(); }
    catch (error) { onError?.(error); }
  };
  return (
    <>
      <header className="rail-head" data-tauri-drag-region="deep">
        <span className="rail-brand">
          <svg className="rail-brand-mark" viewBox="0 0 1024 1024" width={18} height={18} fill="none" aria-hidden="true">
            <path d="M472 190 Q484 286 566 298 Q484 310 472 406 Q460 310 378 298 Q460 286 472 190 Z"
              stroke="var(--accent)" strokeWidth="56" strokeLinecap="round" strokeLinejoin="round" />
            <path d="M270 468 H674 Q696 468 696 490 C696 672 602 786 472 786 C442 786 414 780 388 770 L316 822 Q300 832 306 814 L322 738 C272 686 248 598 248 490 Q248 468 270 468 Z"
              stroke="currentColor" strokeWidth="62" strokeLinecap="round" strokeLinejoin="round" />
            <path d="M692 528 C768 520 808 556 802 612 C796 666 740 698 652 690"
              stroke="currentColor" strokeWidth="62" strokeLinecap="round" strokeLinejoin="round" />
          </svg>
          Tearoom
        </span>
      </header>
      <div id="rail-scroll" className="rail-scroll">
        <button id="workspace-home-button" className="rail-item rail-home-item" type="button"
          aria-current={selected.kind === "home" ? "page" : undefined}
          aria-label={homeBadge.label}
          onClick={() => onNavigate("home", null)}>
          <span className="rail-item-title">Home</span>
          {homeBadge.dot && <span className={`live-dot is-${homeBadge.dot}`} aria-hidden="true" />}
          {homeBadge.count > 0 && <span className={`rail-count-${homeBadge.tone}`}>{homeBadge.count}</span>}
        </button>
        <section className="rail-group" aria-label="Projects">
          <div className="rail-group-head">
            <span className="rail-section">Projects</span>
            <button id="add-project-btn" className="rail-add" type="button" aria-label="New Project"
              title="New Project" onClick={() => onCreate("project")}><Icon name="plus" size={14} /></button>
          </div>
          <div id="rail-projects" className="rail-list">
            {snapshot.projects.map((project) => <ProjectRow key={project.id} project={project}
              current={selected.kind === "project" && selected.id === project.id}
              onSelect={() => onNavigate("project", project.id)}
              onNewTask={() => onCreate("task", project.id)}
              onDelete={() => deleteProject(project)} />)}
          </div>
        </section>
        <section className="rail-bots-section" aria-label="Bots">
          <div className="rail-group-head">
            <span className="rail-section">Bots</span>
            <button id="add-bot-btn" className="rail-add" type="button" aria-label="New Bot"
              title="New Bot" onClick={() => onCreate("bot")}><Icon name="plus" size={14} /></button>
          </div>
          <div id="rail-bots" className="rail-list">
            {snapshot.bots.map((bot) => <BotRow key={bot.id} bot={bot} agents={agents}
              current={selected.kind === "bot" && selected.id === bot.id}
              onSelect={() => onNavigate("bot", bot.id)}
              onTerminal={onBotTerminal && bot.directProjectId ? () => onBotTerminal(bot.directProjectId, bot.id, bot.name) : undefined}
              onSchedules={onOpenBotSchedules ? () => onOpenBotSchedules(bot) : undefined}
              onSettings={onOpenBotSettings ? () => onOpenBotSettings(bot) : undefined}
              onNewSession={bot.directProjectId ? () => newBotSession(bot) : undefined} />)}
          </div>
        </section>
      </div>
      <footer className="rail-footer">
        <button id="workspace-settings-button" className="rail-item" type="button"
          aria-current={selected.kind === "settings" ? "page" : undefined} onClick={() => onNavigate("settings", null)}>
          <span className="rail-item-title">Settings</span>
        </button>
      </footer>
    </>
  );
}
