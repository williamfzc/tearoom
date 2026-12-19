// Filtered Task rows for the Project Board.
// Finished groups stay collapsed, an idle panel covers a board with no active
// work, and live filters force matching finished groups open.
import { useEffect, useState } from "react";
import { Icon } from "../../components/Icon";
import { BotAvatarStack, taskActorNames } from "../../components/BotAvatar";
import { LiveTime } from "../../components/LiveTime";
import { Select } from "../../components/Select";
import { copyText, useContextMenu } from "../../components/ContextMenu";
import { useConfirm } from "../../components/WorkspaceDialog";
import { transport } from "../../ipc/transport";
import { needsYouLabel, taskStatusLabels } from "../../presentation";
import { taskNeedReasons, taskNeedsYou, taskProgress, type TaskProgress } from "../../state/taskProgress";
import type { BotSummary, LatestActivity, ProjectSummary, TaskSummary } from "../../ipc/types";
import { ProjectTrackStrip } from "./ProjectTrackStrip";

interface BoardTask extends Omit<TaskSummary, "latestActivity"> {
  status_note?: string;
  progress?: string;
  latestActivity?: (Omit<LatestActivity, "state"> & { state?: string }) | null;
}
interface Props {
  hostKey?: string; hostLabel?: string; project: ProjectSummary & { openWakes?: unknown[] };
  tasks: BoardTask[]; bots: BotSummary[]; activeTaskId: string | null;
  filtersOpen?: boolean;
  onFiltersOpenChange?: (open: boolean) => void;
  onFilterStateChange?: (activeCount: number) => void;
  onTask?: (id: string) => void; onCreateTask?: (id: string) => void;
  onRefresh?: () => Promise<unknown> | void; onError?: (error: unknown) => void;
}
interface Filters { query: string; status: string; tag: string; needs: boolean }
const emptyFilters: Filters = { query: "", status: "all", tag: "all", needs: false };
const countActiveFilters = (f: Filters) =>
  Number(Boolean(f.query.trim())) + Number(f.status !== "all") + Number(f.tag !== "all") + Number(f.needs);
const groupShown = new Map<string, number>();
const groupCollapsed = new Set<string>();
const groupOpen = new Set<string>();
const boardFilters = new Map<string, Filters>();

const status = (task: BoardTask) => task.status || task.progress || "todo";

function matchesFilter(task: BoardTask, filter: Filters) {
  const query = filter.query.trim().toLowerCase();
  if (query && ![task.title, task.description, task.statusNote, task.status_note, ...(task.tags || [])]
    .filter(Boolean).some((value) => String(value).toLowerCase().includes(query))) return false;
  if (filter.status !== "all" && status(task) !== filter.status) return false;
  if (filter.tag !== "all" && !(task.tags || []).includes(filter.tag)) return false;
  return !filter.needs || taskNeedsYou(task);
}

function TaskGlyph({ task, reasons, progress }: { task: BoardTask; reasons: string[]; progress: TaskProgress }) {
  if (reasons.length) return <span className="task-row-glyph"><span className="live-dot is-needs" role="img" aria-label="Needs attention" /></span>;
  if (progress.advancing) return <span className="task-row-glyph"><span className={`live-dot is-${progress.tone}`} role="img" aria-label={progress.label} /></span>;
  const state = status(task);
  const iconName: Record<string, string> = {
    in_progress: "progress", waiting: "waiting", delivered: "done", todo: "todo", canceled: "canceled",
  };
  const glyph = iconName[state] || "todo";
  return <span className={`task-row-glyph ${state.replace("_", "-")}`} aria-hidden="true">
    <Icon name={glyph} size={14} />
  </span>;
}

function TaskSignal({ task, bots, reasons, progress }: {
  task: BoardTask; bots: BotSummary[]; reasons: string[]; progress: TaskProgress;
}) {
  const asks = task.openAsks || [];
  const ask = asks[0];
  if (ask) {
    const author = ask.author && ask.author !== "owner" ? ` · @${bots.find((bot) => bot.id === ask.author)?.name || ask.author}` : "";
    return <span className="task-signal-row"><BotAvatarStack names={taskActorNames(task, bots, "needs")} size={18} max={2} state="needs" /><span className="needs-you-badge">Decision{author}</span></span>;
  }
  if (reasons.length) {
    return <span className="task-signal-row"><BotAvatarStack names={taskActorNames(task, bots, "needs")} size={18} max={2} state="needs" /><span className="needs-you-badge">{reasons.map(needsYouLabel).join(" · ")}</span></span>;
  }
  if (progress.advancing) {
    const activity = task.latestActivity?.kind === "worker_active" ? task.latestActivity : null;
    const actors = taskActorNames(task, bots, "working");
    const compactLabel = progress.phase === "running"
      ? (progress.queued ? `running · ${progress.queued}q` : "running")
      : progress.phase;
    return <span className="task-signal-row" title={[actors.map((n) => `@${n}`).join(" "), progress.label, activity?.agent].filter(Boolean).join(" · ")}>
      <BotAvatarStack names={actors} size={18} max={3} state="working" />
      <span className="task-live-text">
        <span>{compactLabel}</span>
        {activity?.startedMs != null && <LiveTime since={activity.startedMs} />}
      </span>
    </span>;
  }
  const actors = taskActorNames(task, bots, "idle");
  const updated = task.latestActivity?.at || task.updated || task.created;
  return <span className="task-signal-row">
    <BotAvatarStack names={actors} size={16} max={2} state="idle" />
    <span className="task-row-time"><LiveTime at={updated} className="task-row-relative" /></span>
  </span>;
}

function TaskRow({ task, bots, activeTaskId, activeTag, onTask, onTagClick, onDeleteTask }: {
  task: BoardTask; bots: BotSummary[]; activeTaskId: string | null; activeTag?: string;
  onTask?: (id: string) => void;
  onTagClick?: (tag: string) => void;
  onDeleteTask?: (task: BoardTask) => Promise<void>;
}) {
  const openMenu = useContextMenu();
  const reasons = taskNeedReasons(task);
  const progress = taskProgress(task);
  const activity = task.latestActivity;
  const showNote = reasons.length > 0 || progress.advancing;
  const summary = showNote
    ? ((activity?.kind === "worker_active" && activity.text)
      || (activity?.kind !== "worker_active" && activity?.kind !== "task_created" && activity?.text)
      || task.statusNote || task.status_note || "")
    : "";
  const showState = reasons.length > 0;
  const tags = task.tags || [];
  const visibleTags = tags.slice(0, 3);
  const extraTags = tags.length - visibleTags.length;
  return <div className={`task-row${!reasons.length && progress.advancing ? " is-live" : ""}`}
    data-task-id={task.id} aria-current={task.id === activeTaskId ? "true" : undefined}
    onContextMenu={(event) => openMenu(event, [
      { label: "Open Task", action: () => onTask?.(task.id) },
      ...(task.number ? [{ label: `Copy #${task.number}`, action: () => copyText(`#${task.number}`) }] : []),
      { label: "Copy title", action: () => copyText(task.title) },
      ...(onDeleteTask ? [{ kind: "separator" as const }, { label: "Delete Task", danger: true, action: () => onDeleteTask(task) }] : []),
    ])}>
    <button type="button" className="task-row-hit"
      aria-label={`Open Task ${task.number ? `#${task.number} ` : ""}${task.title}`}
      onClick={() => onTask?.(task.id)} />
    <TaskGlyph task={task} reasons={reasons} progress={progress} />
    <span className="task-row-main">
      <span className="task-row-line"><span className="task-row-num">#{task.number || ""}</span>
        <span className="task-row-title">{task.title}</span>
        {visibleTags.length > 0 && <span className="task-row-tags">
          {visibleTags.map((tag) => <button key={tag} type="button"
            className={`task-tag-pill${activeTag === tag ? " is-active" : ""}`}
            aria-pressed={activeTag === tag}
            title={activeTag === tag ? `Clear #${tag} filter` : `Filter by #${tag}`}
            onClick={() => onTagClick?.(tag)}>
            #{tag}
          </button>)}
          {extraTags > 0 && <span className="task-tag-pill is-more" title={tags.slice(3).map((t) => `#${t}`).join(", ")}>+{extraTags}</span>}
        </span>}
      </span>
      {summary && <span className="task-row-note">{summary}</span>}
    </span>
    <span className="task-row-side">
      {showState && <span className="task-row-state">{taskStatusLabels[status(task)] || status(task)}</span>}
      <TaskSignal task={task} bots={bots} reasons={reasons} progress={progress} />
    </span>
  </div>;
}

function TaskGroup({ groupKey, label, rows, bots, activeTaskId, activeTag, onTask, onTagClick, onDeleteTask, defaultOpen, forceOpen, defaultLimit = 8 }: {
  groupKey: string; label: string; rows: BoardTask[]; bots: BotSummary[]; activeTaskId: string | null; activeTag?: string;
  onTask?: (id: string) => void; onTagClick?: (tag: string) => void; onDeleteTask?: (task: BoardTask) => Promise<void>; defaultOpen: boolean; forceOpen: boolean; defaultLimit?: number;
}) {
  const [shown, setShown] = useState(groupShown.get(groupKey) || defaultLimit);
  const [open, setOpen] = useState(forceOpen || (defaultOpen ? !groupCollapsed.has(groupKey) : groupOpen.has(groupKey)));
  return <details className="task-group" open={open} onToggle={(event) => {
    const next = event.currentTarget.open;
    setOpen(next);
    // Filter-forced disclosure is ephemeral: clearing the filter falls back to
    // the remembered normal-view state instead of persisting the expansion.
    if (forceOpen) return;
    if (defaultOpen) { if (next) groupCollapsed.delete(groupKey); else groupCollapsed.add(groupKey); }
    else { if (next) groupOpen.add(groupKey); else groupOpen.delete(groupKey); }
  }}>
    <summary className="group-title"><span>{label} {rows.length}</span><Icon name="chevron" size={14} className="disclosure-chevron" /></summary>
    <div className="task-group-body">
      {rows.slice(0, shown).map((task) => <TaskRow key={task.id} task={task} bots={bots}
        activeTaskId={activeTaskId} activeTag={activeTag} onTask={onTask} onTagClick={onTagClick} onDeleteTask={onDeleteTask} />)}
      {rows.length > shown && <button type="button" className="group-more" onClick={() => {
        setShown(rows.length); groupShown.set(groupKey, rows.length);
      }}>Show {rows.length - shown} more</button>}
    </div>
  </details>;
}

function TaskFilters({ tasks, value, activeCount, update, onClear, onClose }: {
  tasks: BoardTask[]; value: Filters; activeCount: number;
  update: (filters: Filters) => void; onClear: () => void; onClose?: () => void;
}) {
  const tags = [...new Set(tasks.flatMap((task) => task.tags || []))].sort();
  const hasNeeds = tasks.some(taskNeedsYou);
  return <form id="task-filters-bar" className="task-filters" aria-label="Filter Tasks" onSubmit={(event) => event.preventDefault()}>
    <input autoFocus className="text-input" type="search" value={value.query} placeholder="Filter Tasks"
      aria-label="Filter Tasks" onChange={(event) => update({ ...value, query: event.currentTarget.value })}
      onKeyDown={(event) => {
        if (event.key === "Escape" && !value.query && onClose) { event.stopPropagation(); onClose(); }
      }} />
    <Select className="text-input" aria-label="Status filter" value={value.status}
      onChange={(status) => update({ ...value, status })}
      options={[{ value: "all", label: "All statuses" }, ...Object.entries(taskStatusLabels).filter(([k]) => k !== "reopened").map(([value, label]) => ({ value, label }))]} />
    {(tags.length > 0 || value.tag !== "all") && (
      <Select className="text-input" aria-label="Tag filter" value={value.tag}
        onChange={(tag) => update({ ...value, tag })}
        options={[{ value: "all", label: "All tags" }, ...tags.map((tag) => ({ value: tag, label: `#${tag}` }))]} />
    )}
    {value.tag !== "all" && (
      <button type="button" className="task-tag-pill is-active" aria-label={`Clear #${value.tag} filter`}
        onClick={() => update({ ...value, tag: "all" })}><span>#{value.tag}</span><Icon name="close" size={10} /></button>
    )}
    {(hasNeeds || value.needs) && (
      <label className="task-filter-check">
        <input type="checkbox" checked={value.needs} aria-label="Needs your attention"
          onChange={(event) => update({ ...value, needs: event.currentTarget.checked })} />
        Needs your attention
      </label>
    )}
    {activeCount > 0 && <button type="button" className="task-filter-clear" onClick={onClear}>Clear</button>}
  </form>;
}

interface TaskGroupPlan {
  key: string; label: string; rows: BoardTask[]; defaultOpen: boolean; forceOpen: boolean; defaultLimit?: number;
}

// Pure disclosure plan for the Board. Done shows the recent 5 Tasks by default;
// Canceled stays collapsed unless a Status, search, or tag filter matches inside it.
// `idle` marks a board whose only Tasks are finished.
export function boardGroupPlan(tasks: BoardTask[], filters: Filters) {
  const visible = tasks.filter((task) => matchesFilter(task, filters));
  const rowsFor = (state: string) => visible.filter((task) => !taskNeedsYou(task) && status(task) === state);
  const attention = visible.filter(taskNeedsYou);
  const active = rowsFor("in_progress"); const waiting = rowsFor("waiting"); const todo = rowsFor("todo");
  const done = rowsFor("delivered"); const canceled = rowsFor("canceled");
  const hasOpen = Boolean(attention.length || active.length || waiting.length || todo.length);
  const narrowed = Boolean(filters.query.trim() || filters.tag !== "all");
  const forced = (state: string, rows: BoardTask[]) => filters.status === state || (narrowed && rows.length > 0);
  const groups: TaskGroupPlan[] = [
    { key: "needs", label: "Needs you", rows: attention, defaultOpen: true, forceOpen: false },
    { key: "in_progress", label: taskStatusLabels.in_progress || "In progress", rows: active, defaultOpen: true, forceOpen: false },
    { key: "waiting", label: taskStatusLabels.waiting || "Waiting", rows: waiting, defaultOpen: true, forceOpen: false },
    { key: "todo", label: taskStatusLabels.todo || "To do", rows: todo, defaultOpen: true, forceOpen: false },
    { key: "delivered", label: "Done", rows: done, defaultOpen: true, forceOpen: forced("delivered", done), defaultLimit: 5 },
    { key: "canceled", label: taskStatusLabels.canceled || "Canceled", rows: canceled, defaultOpen: false, forceOpen: forced("canceled", canceled) },
  ];
  const idle = !hasOpen && visible.length > 0 && filters.status !== "delivered" && filters.status !== "canceled";
  return { visible, idle, groups };
}

function TaskGroups({ hostKey = "local", hostLabel, project, tasks, bots, activeTaskId, filters, onTask, onTagClick, onRefresh, onError, onClear }: Props & {
  filters: Filters; onTagClick: (tag: string) => void; onClear: () => void;
}) {
  const confirm = useConfirm();
  const { visible, idle, groups } = boardGroupPlan(tasks, filters);
  const deleteTask = async (task: BoardTask) => {
    const scope = hostLabel ? `On ${hostLabel}: ` : "";
    if (!await confirm({ title: `Delete Task #${task.number}?`, message: `${scope}“${task.title}” and its records will be permanently removed.`, confirmLabel: "Delete Task", danger: true })) return;
    onError?.(null);
    try { await transport.taskDelete({ task: task.id, confirm: true }); await onRefresh?.(); }
    catch (error) { onError?.(error); }
  };
  if (!visible.length && tasks.length) return <div className="empty-panel task-filter-empty">
    <p className="muted">No Tasks match these filters.</p>
    <button type="button" className="secondary" onClick={onClear}>Clear filters</button>
  </div>;
  // Changing the filter remounts the groups so the forced or remembered
  // disclosure state is re-applied; `groupKey` stays stable to keep memory.
  const filterKey = `${filters.query}|${filters.status}|${filters.tag}|${filters.needs}`;
  const boardKey = `${hostKey}:${project.id}`;
  return <>
    {idle && <div className="empty-panel"><p className="muted">All clear — no active Tasks.</p></div>}
    {groups.filter((group) => group.rows.length).map((group) => (
      <TaskGroup key={`${boardKey}:${group.key}:${filterKey}`} groupKey={`${boardKey}:${group.key}`}
        label={group.label} rows={group.rows} bots={bots} activeTaskId={activeTaskId} activeTag={filters.tag}
        onTask={onTask} onTagClick={onTagClick} onDeleteTask={onRefresh ? deleteTask : undefined}
        defaultOpen={group.defaultOpen} forceOpen={group.forceOpen} defaultLimit={group.defaultLimit} />
    ))}
  </>;
}

export function ProjectBoard(props: Props) {
  const { hostKey = "local", project, tasks, bots, filtersOpen = false, onFiltersOpenChange, onFilterStateChange } = props;
  const boardKey = `${hostKey}:${project.id}`;
  const [filters, setFilters] = useState(boardFilters.get(boardKey) || emptyFilters);
  const activeFilterCount = countActiveFilters(filters);
  useEffect(() => { onFilterStateChange?.(activeFilterCount); }, [activeFilterCount, onFilterStateChange]);
  const update = (next: Filters) => { boardFilters.set(boardKey, next); setFilters(next); };
  const toggleTag = (tag: string) => { const next = filters.tag === tag ? "all" : tag; update({ ...filters, tag: next }); if (next !== "all") onFiltersOpenChange?.(true); };
  const toggleTrack = (tag: string) => update({ ...filters, tag: filters.tag === tag ? "all" : tag });
  const clear = () => { boardFilters.delete(boardKey); setFilters(emptyFilters); };
  return <section className="task-board">
    {filtersOpen && <TaskFilters tasks={tasks} value={filters} activeCount={activeFilterCount} update={update} onClear={clear} onClose={() => onFiltersOpenChange?.(false)} />}
    {tasks.length > 0 && <ProjectTrackStrip tasks={tasks} activeTag={filters.tag} onSelectTag={toggleTrack} />}
    {tasks.length === 0
      ? !(project.openWakes || []).length && <div className="empty-panel"><p className="muted">
        {bots.length ? "No Tasks yet. Create a Task above or instruct a Bot from the left rail."
          : "No Tasks yet. Create a Task above, or add a Bot from the left rail."}
      </p></div>
      : <TaskGroups {...props} filters={filters} onTagClick={toggleTag} onClear={clear} />}
  </section>;
}
