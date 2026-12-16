// Expandable Project Task tree and view options in the left rail.
// Groups Tasks by Time (Today/Yesterday/Earlier) or Label, retains done Tasks, and caps length inline.
import { useState } from "react";
import * as Dropdown from "@radix-ui/react-dropdown-menu";
import { Icon } from "../../components/Icon";
import { BotAvatarStack, taskActorNames } from "../../components/BotAvatar";
import type { HostKey } from "../../ipc/hosts";
import { taskNeedsYou, taskProgress } from "../../state/taskProgress";
import type { BotSummary, ProjectSummary, TaskSummary } from "../../ipc/types";

export type RailTaskGroupBy = "time" | "label";
export interface RailTaskView {
  groupBy: RailTaskGroupBy;
  showDone: boolean;
}

const STORAGE_KEY = "tearoom.rail.taskView";
const MAX_GROUP_TASKS = 4;
const DEFAULT_VIEW: RailTaskView = { groupBy: "time", showDone: true };

export function readRailTaskView(): RailTaskView {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return DEFAULT_VIEW;
    const parsed = JSON.parse(raw) as Partial<RailTaskView>;
    return {
      groupBy: parsed.groupBy === "label" ? "label" : "time",
      showDone: parsed.showDone !== false,
    };
  } catch {
    return DEFAULT_VIEW;
  }
}

export function saveRailTaskView(view: RailTaskView): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(view));
  } catch {
    // Ignore storage errors in restricted contexts.
  }
}

function taskRecencyMs(task: TaskSummary): number {
  const ts = Date.parse(task.latestActivity?.at || task.updated || task.created || "");
  return Number.isNaN(ts) ? 0 : ts;
}

export function railTaskRank(task: TaskSummary): number {
  if (taskNeedsYou(task)) return 0;
  if (taskProgress(task).advancing) return 1;
  return 2;
}

export function projectRailTasks(project: ProjectSummary, showDone = true): TaskSummary[] {
  return (project.tasks || [])
    .filter((task) => {
      if (taskNeedsYou(task)) return true;
      if (task.status === "canceled") return false;
      return showDone || task.status !== "delivered";
    })
    .sort((a, b) => railTaskRank(a) - railTaskRank(b) || taskRecencyMs(b) - taskRecencyMs(a) || b.number - a.number);
}

function dayBucket(iso?: string, now = new Date()): "today" | "yesterday" | "earlier" {
  if (!iso) return "earlier";
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) return "earlier";
  const startToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const startTarget = new Date(parsed.getFullYear(), parsed.getMonth(), parsed.getDate()).getTime();
  const diffDays = Math.round((startToday - startTarget) / 86_400_000);
  if (diffDays <= 0) return "today";
  if (diffDays === 1) return "yesterday";
  return "earlier";
}

export function groupTasksByTime(tasks: TaskSummary[], now = new Date()): Array<{ key: string; label: string; tasks: TaskSummary[] }> {
  const order: Array<{ key: "today" | "yesterday" | "earlier"; label: string }> = [
    { key: "today", label: "Today" },
    { key: "yesterday", label: "Yesterday" },
    { key: "earlier", label: "Earlier" },
  ];
  const buckets = new Map<string, TaskSummary[]>();
  for (const task of tasks) {
    const bucket = taskNeedsYou(task) || taskProgress(task).advancing
      ? "today"
      : dayBucket(task.updated || task.created, now);
    const list = buckets.get(bucket) || [];
    list.push(task);
    buckets.set(bucket, list);
  }
  return order
    .filter(({ key }) => (buckets.get(key)?.length ?? 0) > 0)
    .map(({ key, label }) => ({ key, label, tasks: buckets.get(key)! }));
}

export function groupTasksByLabel(tasks: TaskSummary[]): Array<{ key: string; label: string; tasks: TaskSummary[] }> {
  const buckets = new Map<string, TaskSummary[]>();
  for (const task of tasks) {
    const tag = (task.tags || []).find((t) => t.trim())?.trim() || "";
    const key = tag || "__untagged__";
    const list = buckets.get(key) || [];
    list.push(task);
    buckets.set(key, list);
  }
  return Array.from(buckets.entries())
    .sort(([a], [b]) => {
      if (a === "__untagged__") return 1;
      if (b === "__untagged__") return -1;
      return a.localeCompare(b);
    })
    .map(([key, list]) => ({
      key,
      label: key === "__untagged__" ? "Untagged" : key,
      tasks: list,
    }));
}

export function RailTaskViewMenu({ view, onChange }: {
  view: RailTaskView;
  onChange: (next: RailTaskView) => void;
}) {
  return (
    <Dropdown.Root modal={false}>
      <Dropdown.Trigger
        className="rail-add rail-view-trigger"
        aria-label="Project list display options"
        title="Group & filter tasks"
      >
        <Icon name="settings" size={14} />
      </Dropdown.Trigger>
      <Dropdown.Portal>
        <Dropdown.Content className="menu-panel floating-menu rail-view-menu" align="end" sideOffset={6}>
          <Dropdown.Label className="rail-menu-label">Group by</Dropdown.Label>
          <Dropdown.Item className="menu-item rail-menu-option" onSelect={() => onChange({ ...view, groupBy: "time" })}>
            <span>Time</span>
            {view.groupBy === "time" && <Icon name="check" size={13} />}
          </Dropdown.Item>
          <Dropdown.Item className="menu-item rail-menu-option" onSelect={() => onChange({ ...view, groupBy: "label" })}>
            <span>Label</span>
            {view.groupBy === "label" && <Icon name="check" size={13} />}
          </Dropdown.Item>
          <Dropdown.Separator className="menu-separator" />
          <Dropdown.Item className="menu-item rail-menu-option" onSelect={() => onChange({ ...view, showDone: !view.showDone })}>
            <span>Show completed</span>
            {view.showDone && <Icon name="check" size={13} />}
          </Dropdown.Item>
        </Dropdown.Content>
      </Dropdown.Portal>
    </Dropdown.Root>
  );
}

function RailTaskItem({ task, bots, hostKey, activeTaskId, onOpenTask, onSelect }: {
  task: TaskSummary; bots: BotSummary[]; hostKey?: HostKey; activeTaskId?: string | null;
  onOpenTask?: (taskId: string) => void; onSelect: () => void;
}) {
  const taskNeeds = taskNeedsYou(task);
  const progress = taskProgress(task);
  const taskWorking = !taskNeeds && progress.advancing;
  const isDone = !taskNeeds && task.status === "delivered";
  const dotTone = taskNeeds ? "needs" : task.status === "todo" || progress.tone === "idle" ? "idle" : "off";
  const actorState = taskNeeds ? "needs" : taskWorking ? "working" : "idle";
  const actors = taskNeeds || taskWorking ? taskActorNames(task, bots, actorState) : [];
  const label = taskNeeds ? "Needs you" : isDone ? "Done" : progress.label;
  const active = activeTaskId === task.id;
  return (
    <button key={task.id} type="button"
      className={`rail-task-item${taskWorking ? " is-active-work" : ""}${taskNeeds ? " is-needs" : ""}${isDone ? " is-done" : ""}`}
      data-rail-task-id={task.id} data-host-key={hostKey} aria-current={active ? "true" : undefined}
      title={`#${task.number} ${task.title} · ${[actors.map((n) => `@${n}`).join(" "), label].filter(Boolean).join(" · ")}`}
      onClick={() => onOpenTask ? onOpenTask(task.id) : onSelect()}>
      <span className="rail-task-indicator" aria-hidden="true">
        {taskWorking
          ? <Icon name="spinner" size={12} className="spin-icon rail-task-spinner" />
          : isDone
            ? <Icon name="done" size={12} />
            : !taskNeeds && task.status === "in_progress"
              ? <Icon name="progress" size={12} />
              : <span className={`live-dot is-${dotTone}`} />}
      </span>
      <span className="rail-task-title">{task.title}</span>
      {(taskNeeds || taskWorking) && (
        <BotAvatarStack names={actors} size={15} max={1} state={actorState}
          workerCount={taskWorking ? progress.active : undefined} className="rail-task-actors" />
      )}
    </button>
  );
}

export function RailTaskTree({ project, tasks, bots, hostKey, activeTaskId, view, onOpenTask, onSelect }: {
  project: ProjectSummary; tasks: TaskSummary[]; bots: BotSummary[]; hostKey?: HostKey;
  activeTaskId?: string | null; view: RailTaskView; onOpenTask?: (taskId: string) => void; onSelect: () => void;
}) {
  const [expandedAll, setExpandedAll] = useState<Record<string, boolean>>({});
  const groups = view.groupBy === "label" ? groupTasksByLabel(tasks) : groupTasksByTime(tasks);
  return (
    <div className="rail-task-tree" role="group" aria-label={`${project.title} tasks by ${view.groupBy}`}>
      {groups.map((group) => {
        const needsCount = group.tasks.filter(taskNeedsYou).length;
        const limit = expandedAll[group.key] ? group.tasks.length : Math.max(MAX_GROUP_TASKS, needsCount);
        const visible = group.tasks.slice(0, limit);
        const extra = group.tasks.length - visible.length;
        return (
          <div key={group.key} className="rail-task-subgroup" data-rail-group={`${view.groupBy}:${group.key}`}>
            <div className="rail-task-subhead">
              <span className="rail-task-sublabel">{group.label}</span>
              <span className="rail-task-subcount">{group.tasks.length}</span>
            </div>
            {visible.map((task) => (
              <RailTaskItem key={task.id} task={task} bots={bots} hostKey={hostKey}
                activeTaskId={activeTaskId} onOpenTask={onOpenTask} onSelect={onSelect} />
            ))}
            {extra > 0 && (
              <button type="button" className="rail-task-more"
                onClick={() => setExpandedAll((prev) => ({ ...prev, [group.key]: true }))}>
                +{extra} more
              </button>
            )}
            {expandedAll[group.key] && group.tasks.length > MAX_GROUP_TASKS && (
              <button type="button" className="rail-task-more"
                onClick={() => setExpandedAll((prev) => ({ ...prev, [group.key]: false }))}>
                Show less
              </button>
            )}
          </div>
        );
      })}
    </div>
  );
}
