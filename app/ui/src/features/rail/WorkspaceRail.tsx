// Workspace navigation in the Outside UI layer.
// Owns keyed Bot, Project, and multi-host Needs-you rows that route to each item's home.
import { useState } from "react";
import { Icon } from "../../components/Icon";
import { useConfirm } from "../../components/WorkspaceDialog";
import { LOCAL_HOST_KEY, LOCAL_HOST_LABEL, type HostKey } from "../../ipc/hosts";
import { transport } from "../../ipc/transport";
import { combineHosts, type CombinedNeed, type HostDirectoryEntry } from "../../state/hostDirectory";
import type { AgentDto, BotSummary, ProjectSummary, TaskSummary, WorkspaceSnapshot } from "../../ipc/types";
import { RailNeedsSection, RailUnavailableHosts } from "./RailMultiHost";
import { BotRow, ProjectRow } from "./RailRows";
import { RailTaskViewMenu, readRailTaskView, saveRailTaskView, type RailTaskView } from "./RailTaskTree";
import { applyRailOrder, useRailOrdering } from "./railOrder";

export { ProjectRow } from "./RailRows";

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
  const deleteTask = async (hostKey: HostKey, hostLabel: string, task: TaskSummary) => {
    const scope = combined.isMultiHost ? `On ${hostLabel}: ` : "";
    if (!await confirm({ title: `Delete Task #${task.number}?`, message: `${scope}“${task.title}” and its records will be permanently removed.`, confirmLabel: "Delete Task", danger: true })) return;
    onError?.(null);
    try { await transport.forHost(hostKey).taskDelete({ task: task.id, confirm: true }); await onRefresh?.(); } catch (error) { onError?.(error); }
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
              onDelete={() => deleteProject(hostKey, hostLabel, project)}
              onDeleteTask={(task) => deleteTask(hostKey, hostLabel, task)} /></li>)}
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
