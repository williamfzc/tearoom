// Global Workspace Home overview over Bots, Projects, Tasks, Workers, and Wakes.
// Surfaces Needs-you triage, active execution pulse, and recently delivered work.
import { useState } from "react";
import { Icon } from "../../components/Icon";
import { buildHomeSummary } from "../../state/homeSummary";
import { DeliveredRow, NeedRow, RunningRow } from "./HomeRows";
import type { WorkspaceSnapshot } from "../../ipc/types";

interface Props {
  snapshot: WorkspaceSnapshot;
  activeTaskId: string | null;
  onTask: (id: string) => void;
  onSelectProject: (id: string) => void;
  onSelectBot: (id: string) => void;
  onCreate: (kind: "project" | "bot" | "task", projectId?: string) => void;
  onBotTerminal: (project: string, bot: string, name: string) => void;
  onWakeTerminal: (project: string, seq: number, occurrence: number) => void;
}

export function HomeWorkspace({
  snapshot, activeTaskId, onTask, onSelectProject, onSelectBot, onCreate, onBotTerminal, onWakeTerminal,
}: Props) {
  const [deliveredOverride, setDeliveredOverride] = useState<boolean | null>(null);
  const [shownDelivered, setShownDelivered] = useState(5);

  if (snapshot.projects.length === 0 && snapshot.bots.length === 0) {
    return (
      <section className="f6-canvas home-empty">
        <h1 className="room-title">Start your workspace</h1>
        <div className="inline-form">
          <button type="button" className="primary" onClick={() => onCreate("project")}>New Project</button>
          <button type="button" className="secondary" onClick={() => onCreate("bot")}>New Bot</button>
        </div>
      </section>
    );
  }

  const { needsYou, running, recentlyDelivered, allClear } = buildHomeSummary(snapshot);
  const deliveredOpen = deliveredOverride ?? allClear;

  return (
    <section className="f6-canvas project-workspace home-workspace">
      <header className="f6-head" data-tauri-drag-region="deep">
        <div className="f6-head-left">
          <h1 className="room-title">Home</h1>
          {needsYou.length > 0 && (
            <span className="home-summary-needs">
              <span className="live-dot is-needs" aria-hidden="true" />
              {needsYou.length} need you
            </span>
          )}
          {running.length > 0 && (
            <span className="state-pill is-working is-compact">
              <span className="live-dot is-working" aria-hidden="true" />
              {running.length} running
            </span>
          )}
          {allClear && <span className="project-progress">All clear</span>}
        </div>
        <div className="head-actions">
          {snapshot.projects.length > 0
            ? <button type="button" className="primary" onClick={() => onCreate("task", snapshot.projects[0]!.id)}>+ New task</button>
            : <button type="button" className="primary" onClick={() => onCreate("project")}>+ New project</button>}
        </div>
      </header>
      <div className="task-board home-board">
        {needsYou.length > 0 && (
          <details className="task-group home-group-needs" open>
            <summary className="group-title">
              <span>Needs you {needsYou.length}</span>
              <Icon name="chevron" size={14} className="disclosure-chevron" />
            </summary>
            <div className="task-group-body">
              {needsYou.map((item) => (
                <NeedRow key={item.key} item={item} bots={snapshot.bots} activeTaskId={activeTaskId}
                  onTask={onTask} onSelectBot={onSelectBot} onBotTerminal={onBotTerminal} />
              ))}
            </div>
          </details>
        )}
        {running.length > 0 && (
          <details className="task-group home-group-running" open>
            <summary className="group-title">
              <span>Running {running.length}</span>
              <Icon name="chevron" size={14} className="disclosure-chevron" />
            </summary>
            <div className="task-group-body">
              {running.map((item) => (
                <RunningRow key={item.key} item={item} activeTaskId={activeTaskId}
                  onTask={onTask} onSelectProject={onSelectProject} onSelectBot={onSelectBot}
                  onWakeTerminal={onWakeTerminal} />
              ))}
            </div>
          </details>
        )}
        {allClear && (
          <div className="empty-panel">
            <p className="muted">All clear — nothing needs your attention or is running right now.</p>
          </div>
        )}
        {recentlyDelivered.length > 0 && (
          <details className="task-group home-group-delivered" open={deliveredOpen}
            onToggle={(event) => {
              const next = event.currentTarget.open;
              if (next !== deliveredOpen) setDeliveredOverride(next);
            }}>
            <summary className="group-title">
              <span>Recently delivered {recentlyDelivered.length}</span>
              <Icon name="chevron" size={14} className="disclosure-chevron" />
            </summary>
            <div className="task-group-body">
              {recentlyDelivered.slice(0, shownDelivered).map((item) => (
                <DeliveredRow key={item.key} item={item} bots={snapshot.bots}
                  activeTaskId={activeTaskId} onTask={onTask} />
              ))}
              {recentlyDelivered.length > shownDelivered && (
                <button type="button" className="group-more"
                  onClick={() => setShownDelivered(recentlyDelivered.length)}>
                  Show {recentlyDelivered.length - shownDelivered} more
                </button>
              )}
            </div>
          </details>
        )}
      </div>
    </section>
  );
}
