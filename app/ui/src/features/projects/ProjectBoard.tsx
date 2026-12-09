// Filtered Task rows for the Project Board.
// Preserves grouped disclosure, incremental row display, and stable selections.
import { useState } from "react";
import { Icon } from "../../components/Icon";
import { LiveTime } from "../../components/LiveTime";
import { needsYouLabel, taskStatusLabels } from "../../presentation";
import type { BotSummary, LatestActivity, ProjectSummary, TaskSummary } from "../../ipc/types";

interface BoardTask extends Omit<TaskSummary, "latestActivity"> {
  status_note?: string;
  progress?: string;
  latestActivity?: (Omit<LatestActivity, "state"> & { state?: string }) | null;
}
interface Props {
  project: ProjectSummary & { openWakes?: unknown[] };
  tasks: BoardTask[];
  bots: BotSummary[];
  activeTaskId: string | null;
  onTask?: (id: string) => void;
  onCreateTask?: (id: string) => void;
}
interface Filters { query: string; status: string; tag: string; needs: boolean }
const emptyFilters: Filters = { query: "", status: "all", tag: "all", needs: false };
const groupShown = new Map<string, number>();
const groupCollapsed = new Set<string>();
const groupOpen = new Set<string>();
const boardFilters = new Map<string, Filters>();

const needs = (task: BoardTask) => (task.needsYou || [])
  .map((reason) => typeof reason === "string" ? reason : reason.reason).filter(Boolean);
const status = (task: BoardTask) => task.status || task.progress || "todo";

function matchesFilter(task: BoardTask, filter: Filters) {
  const query = filter.query.trim().toLowerCase();
  if (query && ![task.title, task.description, task.statusNote, task.status_note, ...(task.tags || [])]
    .filter(Boolean).some((value) => String(value).toLowerCase().includes(query))) return false;
  if (filter.status !== "all" && status(task) !== filter.status) return false;
  if (filter.tag !== "all" && !(task.tags || []).includes(filter.tag)) return false;
  return !filter.needs || needs(task).length > 0;
}

function TaskGlyph({ task, reasons }: { task: BoardTask; reasons: string[] }) {
  if (reasons.length) return <span className="task-row-glyph"><span className="live-dot is-needs" role="img" aria-label="Needs attention" /></span>;
  if ((task.workers?.active ?? 0) > 0) return <span className="task-row-glyph"><span className="live-dot is-working" role="img" aria-label="Running" /></span>;
  const state = status(task);
  const iconName: Record<string, string> = { in_progress: "progress", waiting: "waiting", delivered: "done" };
  const glyph = iconName[state];
  if (glyph) return <span className={`task-row-glyph ${state.replace("_", "-")}`} aria-hidden="true">
    <Icon name={glyph} size={14} />
  </span>;
  return <span className="task-row-glyph" aria-hidden="true"><span className={`status-dot ${state.replace("_", "-")}`} /></span>;
}

function TaskSignal({ task, bots, reasons }: {
  task: BoardTask; bots: BotSummary[]; reasons: string[];
}) {
  const asks = task.openAsks || [];
  const ask = asks[0];
  if (ask) {
    const author = ask.author && ask.author !== "owner"
      ? ` · @${bots.find((bot) => bot.id === ask.author)?.name || ask.author}` : "";
    return <span className="needs-you-badge">Decision{author}</span>;
  }
  if (reasons.length) return <span className="needs-you-badge">{reasons.map(needsYouLabel).join(" · ")}</span>;
  if ((task.workers?.active ?? 0) > 0) {
    const activity = task.latestActivity?.kind === "worker_active" ? task.latestActivity : null;
    const tone = activity?.state === "launching" || activity?.state === "pending" ? "waking" : "working";
    const phase = activity?.state === "launching" ? "Launching" : activity?.state === "pending" ? "Queued" : "Running";
    const who = [activity?.agent, task.workers.active > 1 ? `+${task.workers.active - 1}` : ""].filter(Boolean).join(" ");
    return <span className="task-live-pill">
      <span className={`live-dot is-${tone}`} aria-hidden="true" />
      <span>{who ? `${phase} · ${who}` : `${task.workers.active} running`}</span>
      {activity?.startedMs != null && <LiveTime since={activity.startedMs} />}
    </span>;
  }
  const assignees = (task.assignees || []).slice(0, 2)
    .map((id) => `@${bots.find((bot) => bot.id === id)?.name || id}`).join(" ");
  const updated = task.latestActivity?.at || task.updated || task.created;
  return <span className="task-row-time">
    {assignees && `${assignees} · `}
    <LiveTime at={updated} className="task-row-relative" />
  </span>;
}

function TaskRow({ task, bots, activeTaskId, onTask }: {
  task: BoardTask; bots: BotSummary[]; activeTaskId: string | null;
  onTask?: (id: string) => void;
}) {
  const reasons = needs(task);
  const activity = task.latestActivity;
  const summary = (activity?.kind === "worker_active" && activity.text)
    || (activity?.kind !== "worker_active" && activity?.kind !== "task_created" && activity?.text)
    || task.statusNote || task.status_note || String(task.description || "").split("\n")[0];
  const showState = reasons.length > 0 || !(task.workers?.active > 0);
  return <button type="button" className={`task-row${!reasons.length && task.workers?.active > 0 ? " is-live" : ""}`}
    data-task-id={task.id} aria-current={task.id === activeTaskId ? "true" : undefined}
    onClick={() => onTask?.(task.id)}>
    <TaskGlyph task={task} reasons={reasons} />
    <span className="task-row-main">
      <span className="task-row-line"><span className="task-row-num">#{task.number || ""}</span>
        <span className="task-row-title">{task.title}</span></span>
      {summary && <span className="task-row-note">{summary}</span>}
    </span>
    <span className="task-row-side">
      {showState && <span className="task-row-state">{taskStatusLabels[status(task)] || status(task)}</span>}
      <TaskSignal task={task} bots={bots} reasons={reasons} />
    </span>
  </button>;
}

function TaskGroup({ groupKey, label, rows, bots, activeTaskId, onTask, defaultOpen }: {
  groupKey: string; label: string; rows: BoardTask[]; bots: BotSummary[]; activeTaskId: string | null;
  onTask?: (id: string) => void; defaultOpen: boolean;
}) {
  const [shown, setShown] = useState(groupShown.get(groupKey) || 8);
  const [open, setOpen] = useState(defaultOpen ? !groupCollapsed.has(groupKey) : groupOpen.has(groupKey));
  return <details className="task-group" open={open} onToggle={(event) => {
    const next = event.currentTarget.open;
    setOpen(next);
    if (defaultOpen) { if (next) groupCollapsed.delete(groupKey); else groupCollapsed.add(groupKey); }
    else { if (next) groupOpen.add(groupKey); else groupOpen.delete(groupKey); }
  }}>
    <summary className="group-title">{label} {rows.length}</summary>
    <div className="task-group-body">
      {rows.slice(0, shown).map((task) => <TaskRow key={task.id} task={task} bots={bots}
        activeTaskId={activeTaskId} onTask={onTask} />)}
      {rows.length > shown && <button type="button" className="group-more" onClick={() => {
        setShown(rows.length); groupShown.set(groupKey, rows.length);
      }}>Show {rows.length - shown} more</button>}
    </div>
  </details>;
}

function TaskFilters({ tasks, value, update }: {
  tasks: BoardTask[]; value: Filters; update: (filters: Filters) => void;
}) {
  const tags = [...new Set(tasks.flatMap((task) => task.tags || []))].sort();
  return <form className="task-filters" aria-label="Filter Tasks" onSubmit={(event) => event.preventDefault()}>
    <input className="text-input" type="search" value={value.query} placeholder="Filter Tasks"
      aria-label="Filter Tasks" onChange={(event) => update({ ...value, query: event.currentTarget.value })} />
    <select className="text-input" aria-label="Status filter" value={value.status}
      onChange={(event) => update({ ...value, status: event.currentTarget.value })}>
      <option value="all">All statuses</option>
      {Object.entries(taskStatusLabels).filter(([key]) => key !== "reopened")
        .map(([key, label]) => <option key={key} value={key}>{label}</option>)}
    </select>
    <select className="text-input" aria-label="Tag filter" value={value.tag}
      onChange={(event) => update({ ...value, tag: event.currentTarget.value })}>
      <option value="all">All tags</option>
      {tags.map((tag) => <option key={tag} value={tag}>#{tag}</option>)}
    </select>
    <label className="task-filter-check">
      <input type="checkbox" checked={value.needs} aria-label="Needs your attention"
        onChange={(event) => update({ ...value, needs: event.currentTarget.checked })} />
      Needs your attention
    </label>
  </form>;
}

function TaskGroups({ project, tasks, bots, activeTaskId, onTask, onClear }: Props & { onClear: () => void }) {
  const visible = tasks.filter((task) => matchesFilter(task, boardFilters.get(project.id) || emptyFilters));
  const open = (state: string) => visible.filter((task) => !needs(task).length && status(task) === state);
  const attention = visible.filter((task) => needs(task).length);
  const active = open("in_progress"); const waiting = open("waiting"); const todo = open("todo");
  const done = open("delivered"); const canceled = open("canceled");
  const hasOpen = Boolean(attention.length || active.length || waiting.length || todo.length);
  const groups: Array<[string, string, BoardTask[], boolean]> = [
    ["needs", "Needs you", attention, true], ["in_progress", taskStatusLabels.in_progress || "In progress", active, true],
    ["waiting", taskStatusLabels.waiting || "Waiting", waiting, true], ["todo", taskStatusLabels.todo || "To do", todo, true],
    ["delivered", "Done", done, !hasOpen], ["canceled", taskStatusLabels.canceled || "Canceled", canceled, false],
  ];
  if (!visible.length && tasks.length) return <div className="empty-panel task-filter-empty">
    <p className="muted">No Tasks match these filters.</p>
    <button type="button" className="secondary" onClick={onClear}>Clear filters</button>
  </div>;
  return <>
    {visible.length > 0 && <div className="task-board-columns"><span aria-hidden="true" /><span>Task</span><span className="task-row-side">Status</span></div>}
    {groups.filter(([, , rows]) => rows.length).map(([key, label, rows, defaultOpen]) => (
      <TaskGroup key={`${project.id}:${key}`} groupKey={`${project.id}:${key}`} label={label} rows={rows}
        bots={bots} activeTaskId={activeTaskId} onTask={onTask} defaultOpen={defaultOpen} />
    ))}
  </>;
}

export function ProjectBoard(props: Props) {
  const { project, tasks, bots } = props;
  const [filters, setFilters] = useState(boardFilters.get(project.id) || emptyFilters);
  const update = (next: Filters) => { boardFilters.set(project.id, next); setFilters(next); };
  const clear = () => { boardFilters.delete(project.id); setFilters(emptyFilters); };
  return <section className="task-board">
    {tasks.length > 0 && <TaskFilters tasks={tasks} value={filters} update={update} />}
    {tasks.length === 0
      ? !(project.openWakes || []).length && <div className="empty-panel"><p className="muted">
        {bots.length ? "No tasks yet. Create a Task above or instruct a Bot from the left rail."
          : "No tasks yet. Create a Task above, or add a Bot from the left rail."}
      </p></div>
      : <TaskGroups {...props} onClear={clear} />}
  </section>;
}
