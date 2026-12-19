// Expandable Project Task tree and view options in the left rail.
// Defaults to a flat recency list with trailing relative times and hover actions; optional Label grouping remains behind the filter menu.
import { useState } from "react";
import * as Dropdown from "@radix-ui/react-dropdown-menu";
import { Icon } from "../../components/Icon";
import { LiveTime } from "../../components/LiveTime";
import { copyText, useContextMenu, type ContextMenuItem } from "../../components/ContextMenu";
import { taskActorNames } from "../../components/BotAvatar";
import type { HostKey } from "../../ipc/hosts";
import { taskGroupPulse, taskNeedsYou, taskProgress, taskPulseRank, type TaskGroupPulse } from "../../state/taskProgress";
import type { BotSummary, ProjectSummary, TaskSummary } from "../../ipc/types";
import { RailRowMenu } from "./RailRowMenu";

export type RailTaskGroupBy = "time" | "label";
export interface RailTaskView {
  groupBy: RailTaskGroupBy;
  showDone: boolean;
}

const STORAGE_KEY = "tearoom.rail.taskView.v2";
const MAX_FLAT_TASKS = 6;
const MAX_GROUP_TASKS = 4;
const DEFAULT_VIEW: RailTaskView = { groupBy: "time", showDone: false };

export function readRailTaskView(): RailTaskView {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return DEFAULT_VIEW;
    const parsed = JSON.parse(raw) as Partial<RailTaskView>;
    return {
      groupBy: parsed.groupBy === "label" ? "label" : "time",
      showDone: parsed.showDone === true,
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

export function projectRailTasks(project: ProjectSummary, showDone = false): TaskSummary[] {
  return (project.tasks || [])
    .filter((task) => {
      if (taskNeedsYou(task)) return true;
      if (task.status === "canceled") return false;
      return showDone || task.status !== "delivered";
    })
    .sort((a, b) => railTaskRank(a) - railTaskRank(b) || taskRecencyMs(b) - taskRecencyMs(a) || b.number - a.number);
}

export function groupTasksByLabel(tasks: TaskSummary[]): Array<{ key: string; label: string; tasks: TaskSummary[]; pulse: TaskGroupPulse }> {
  const buckets = new Map<string, TaskSummary[]>();
  for (const task of tasks) {
    const tag = (task.tags || []).find((t) => t.trim())?.trim() || "";
    const key = tag || "__untagged__";
    const list = buckets.get(key) || [];
    list.push(task);
    buckets.set(key, list);
  }
  return Array.from(buckets.entries())
    .map(([key, list]) => ({
      key,
      label: key === "__untagged__" ? "Untagged" : key,
      tasks: list,
      pulse: taskGroupPulse(list),
    }))
    .sort((a, b) => {
      if (a.key === "__untagged__") return 1;
      if (b.key === "__untagged__") return -1;
      return taskPulseRank(a.pulse.tone) - taskPulseRank(b.pulse.tone) || a.label.localeCompare(b.label);
    });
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
        <Icon name="filter" size={14} />
      </Dropdown.Trigger>
      <Dropdown.Portal>
        <Dropdown.Content className="menu-panel floating-menu rail-view-menu" align="end" sideOffset={6}>
          <Dropdown.Label className="rail-menu-label">Group by</Dropdown.Label>
          <Dropdown.Item className="menu-item rail-menu-option" onSelect={() => onChange({ ...view, groupBy: "time" })}>
            <span>Recent</span>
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

function RailTaskItem({ task, bots, hostKey, activeTaskId, onOpenTask, onSelect, onDeleteTask }: {
  task: TaskSummary; bots: BotSummary[]; hostKey?: HostKey; activeTaskId?: string | null;
  onOpenTask?: (taskId: string) => void; onSelect: () => void; onDeleteTask?: (task: TaskSummary) => Promise<void>;
}) {
  const openMenu = useContextMenu();
  const taskNeeds = taskNeedsYou(task);
  const progress = taskProgress(task);
  const taskWorking = !taskNeeds && progress.advancing;
  const isDone = !taskNeeds && task.status === "delivered";
  const dotTone = taskNeeds ? "needs" : task.status === "todo" || progress.tone === "idle" ? "idle" : "off";
  const actorState = taskNeeds ? "needs" : taskWorking ? "working" : "idle";
  const actors = taskNeeds || taskWorking ? taskActorNames(task, bots, actorState) : [];
  const label = taskNeeds ? "Needs you" : isDone ? "Done" : progress.label;
  const active = activeTaskId === task.id;
  const updatedAt = task.latestActivity?.at || task.updated || task.created;
  const openAction = () => (onOpenTask ? onOpenTask(task.id) : onSelect());
  const taskMenuItems: ContextMenuItem[] = [
    ...(!active ? [{ label: "Open Task", action: openAction }] : []),
    ...(task.number ? [{ label: `Copy #${task.number}`, action: () => copyText(`#${task.number}`) }] : []),
    { label: "Copy title", action: () => copyText(task.title) },
    ...(onDeleteTask ? [{ kind: "separator" as const }, { label: "Delete Task", danger: true, action: () => onDeleteTask(task) }] : []),
  ];
  return (
    <div className={`rail-row rail-task-row${active ? " is-current" : ""}`}>
      <button type="button"
        className={`rail-task-item${taskWorking ? " is-active-work" : ""}${taskNeeds ? " is-needs" : ""}${isDone ? " is-done" : ""}`}
        data-rail-task-id={task.id} data-host-key={hostKey} aria-current={active ? "true" : undefined}
        title={`#${task.number} ${task.title}${actors.length || label ? ` · ${[actors.map((n) => `@${n}`).join(" "), label].filter(Boolean).join(" · ")}` : ""}`}
        onClick={openAction}
        onContextMenu={(event) => openMenu(event, taskMenuItems)}>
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
        {!taskNeeds && !taskWorking && <LiveTime at={updatedAt} compact className="rail-row-time" />}
      </button>
      <span className="rail-row-actions">
        <RailRowMenu label={`Actions for ${task.title}`} items={taskMenuItems} />
      </span>
    </div>
  );
}

export function RailTaskTree({ project, tasks, bots, hostKey, activeTaskId, view, onOpenTask, onSelect, onDeleteTask }: {
  project: ProjectSummary; tasks: TaskSummary[]; bots: BotSummary[]; hostKey?: HostKey;
  activeTaskId?: string | null; view: RailTaskView; onOpenTask?: (taskId: string) => void; onSelect: () => void;
  onDeleteTask?: (task: TaskSummary) => Promise<void>;
}) {
  const [expandedAll, setExpandedAll] = useState<Record<string, boolean>>({});
  const [collapsedGroups, setCollapsedGroups] = useState<Record<string, boolean>>({});
  if (view.groupBy !== "label") {
    const activeCount = tasks.filter((task) => taskNeedsYou(task) || taskProgress(task).advancing).length;
    const limit = expandedAll.__flat__ ? tasks.length : Math.max(MAX_FLAT_TASKS, activeCount);
    const visible = tasks.slice(0, limit);
    const extra = tasks.length - visible.length;
    return (
      <div className="rail-task-tree" role="group" aria-label={`${project.title} tasks`}>
        <ul className="rail-task-list" role="list">
          {visible.map((task) => (
            <li key={task.id}>
              <RailTaskItem task={task} bots={bots} hostKey={hostKey}
                activeTaskId={activeTaskId} onOpenTask={onOpenTask} onSelect={onSelect} onDeleteTask={onDeleteTask} />
            </li>
          ))}
        </ul>
        {extra > 0 && (
          <button type="button" className="rail-task-more"
            onClick={() => setExpandedAll((prev) => ({ ...prev, __flat__: true }))}>
            +{extra} more
          </button>
        )}
        {expandedAll.__flat__ && tasks.length > MAX_FLAT_TASKS && (
          <button type="button" className="rail-task-more"
            onClick={() => setExpandedAll((prev) => ({ ...prev, __flat__: false }))}>
            Show less
          </button>
        )}
      </div>
    );
  }

  const groups = groupTasksByLabel(tasks);
  return (
    <div className="rail-task-tree" role="group" aria-label={`${project.title} tasks by label`}>
      {groups.map((group) => {
        const isOpen = !collapsedGroups[group.key];
        const needsCount = group.tasks.filter(taskNeedsYou).length;
        const limit = expandedAll[group.key] ? group.tasks.length : Math.max(MAX_GROUP_TASKS, needsCount);
        const visible = group.tasks.slice(0, limit);
        const extra = group.tasks.length - visible.length;
        return (
          <div key={group.key} className="rail-task-subgroup" data-rail-group={`label:${group.key}`}>
            <button type="button" className="rail-task-subhead" aria-expanded={isOpen}
              onClick={() => setCollapsedGroups((prev) => ({ ...prev, [group.key]: isOpen }))}>
              <Icon name="chevron" size={10} className="disclosure-chevron rail-subhead-chevron" />
              <span className="rail-task-sublabel">{group.label}</span>
              {group.pulse.needs > 0
                ? <><span className="live-dot is-needs" aria-hidden="true" /><span className="rail-count-warn">{group.pulse.needs}</span></>
                : group.pulse.working > 0 && !isOpen
                  ? <Icon name="spinner" size={10} className="spin-icon rail-project-spinner" />
                  : group.pulse.working === 0 && group.pulse.latestAt
                    ? <LiveTime at={group.pulse.latestAt} compact className="rail-row-time" />
                    : null}
            </button>
            {isOpen && <>
              <ul className="rail-task-list" role="list">
                {visible.map((task) => (
                  <li key={task.id}>
                    <RailTaskItem task={task} bots={bots} hostKey={hostKey}
                      activeTaskId={activeTaskId} onOpenTask={onOpenTask} onSelect={onSelect} onDeleteTask={onDeleteTask} />
                  </li>
                ))}
              </ul>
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
            </>}
          </div>
        );
      })}
    </div>
  );
}
