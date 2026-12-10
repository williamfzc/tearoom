// Workspace navigation in the Outside UI layer.
// Owns keyed Project and Bot rows and the controls that change the active view.
import { Icon } from "../../components/Icon";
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
  onCreate: (kind: "project" | "bot") => void;
}

function ProjectRow({ project, current, onSelect }: {
  project: ProjectSummary;
  current: boolean;
  onSelect: () => void;
}) {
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
      aria-label={badge.count > 0 ? `${project.title}, ${badge.label}` : undefined}>
      <span className="rail-item-title">{project.title}</span>
      {badge.dot && <span className={`live-dot is-${badge.dot}`} aria-hidden="true" />}
      {badge.count > 0 && <span className={`rail-count-${badge.tone}`}>{badge.count}</span>}
    </button>
  );
}

function BotRow({ bot, agents, current, onSelect }: {
  bot: BotSummary;
  agents: AgentDto[];
  current: boolean;
  onSelect: () => void;
}) {
  const live = botLiveState(bot);
  return (
    <button type="button" className="rail-item rail-bot-item" data-bot-id={bot.id}
      title={`${summarizeBot(bot, agents)} · ${live.label}`} aria-current={current ? "page" : undefined} onClick={onSelect}>
      <span className={`live-dot is-${live.tone}`} role="img" aria-label={live.label} title={live.label} />
      <span className="rail-bot-meta">
        <span className="rail-bot-name">{bot.name}</span>
        {bot.openAskCount > 0
          ? <span className="rail-bot-ask">{needsYouLabel("ask")} ({bot.openAskCount})</span>
          : live.live && <span className={`rail-bot-status is-${live.tone}`}>
            {live.detail ? `${live.label} · ${live.detail}` : live.label}
          </span>}
      </span>
    </button>
  );
}

export function WorkspaceRail({ snapshot, selected, agents, onNavigate, onCreate }: RailProps) {
  const { needs, running } = homeCounts(snapshot);
  const homeBadge = needs > 0
    ? { count: needs, tone: "warn", dot: "needs", label: `Home, ${needs} need your attention` }
    : running > 0
      ? { count: running, tone: "live", dot: "working", label: `Home, ${running} running` }
      : { count: 0, tone: "muted", dot: "", label: undefined };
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
              onSelect={() => onNavigate("project", project.id)} />)}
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
              onSelect={() => onNavigate("bot", bot.id)} />)}
          </div>
        </section>
      </div>
      <footer className="rail-footer">
        <button id="workspace-settings-button" className="rail-item" type="button"
          aria-current={selected.kind === "settings" ? "page" : undefined} onClick={() => onNavigate("settings", null)}>
          <Icon name="settings" size={15} />Settings
        </button>
      </footer>
    </>
  );
}
