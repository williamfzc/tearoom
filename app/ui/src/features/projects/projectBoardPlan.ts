// Pure grouping, filtering, and persistence helpers for the Project Board.
import { taskStatusLabels } from "../../presentation";
import { taskNeedsYou } from "../../state/taskProgress";
import type { BotSummary, LatestActivity, TaskSummary } from "../../ipc/types";

export type BoardGroupBy = "status" | "tag" | "assignee" | "none";

export const BOARD_GROUP_OPTIONS: { value: BoardGroupBy; label: string }[] = [
  { value: "status", label: "Status" },
  { value: "tag", label: "Tag" },
  { value: "assignee", label: "Assignee" },
  { value: "none", label: "None" },
];

const GROUP_BY_STORAGE_KEY = "tearoom.board.groupBy.v1";

export function readBoardGroupBy(): BoardGroupBy {
  try {
    if (typeof window === "undefined") return "status";
    const raw = window.localStorage.getItem(GROUP_BY_STORAGE_KEY);
    return raw === "tag" || raw === "assignee" || raw === "none" ? raw : "status";
  } catch {
    return "status";
  }
}

export function saveBoardGroupBy(groupBy: BoardGroupBy): void {
  try {
    if (typeof window === "undefined") return;
    window.localStorage.setItem(GROUP_BY_STORAGE_KEY, groupBy);
  } catch {
    // Ignore storage errors in restricted contexts.
  }
}

export interface BoardTask extends Omit<TaskSummary, "latestActivity"> {
  status_note?: string;
  progress?: string;
  latestActivity?: (Omit<LatestActivity, "state"> & { state?: string }) | null;
}

export interface Filters {
  query: string;
  status: string;
  tag: string;
  needs: boolean;
}

export interface TaskGroupPlan {
  key: string;
  label: string;
  rows: BoardTask[];
  defaultOpen: boolean;
  forceOpen: boolean;
  defaultLimit?: number;
  hideHeader?: boolean;
}

export const emptyFilters: Filters = { query: "", status: "all", tag: "all", needs: false };
export const countActiveFilters = (f: Filters) =>
  Number(Boolean(f.query.trim())) + Number(f.status !== "all") + Number(f.tag !== "all") + Number(f.needs);

export const taskStatus = (task: BoardTask) => task.status || task.progress || "todo";

export function matchesFilter(task: BoardTask, filter: Filters) {
  const query = filter.query.trim().toLowerCase();
  if (query && ![task.title, task.description, task.statusNote, task.status_note, ...(task.tags || [])]
    .filter(Boolean).some((value) => String(value).toLowerCase().includes(query))) return false;
  if (filter.status !== "all" && taskStatus(task) !== filter.status) return false;
  if (filter.tag !== "all" && !(task.tags || []).includes(filter.tag)) return false;
  return !filter.needs || taskNeedsYou(task);
}

const isOpenTask = (task: BoardTask) =>
  taskNeedsYou(task) || !["delivered", "canceled"].includes(taskStatus(task));

function taskRank(task: BoardTask): number {
  if (taskNeedsYou(task)) return 0;
  const state = taskStatus(task);
  if (state === "in_progress") return 1;
  if (state === "waiting") return 2;
  if (state === "todo") return 3;
  if (state === "delivered") return 4;
  return 5;
}

function taskRecencyMs(task: BoardTask): number {
  const ts = Date.parse(task.latestActivity?.at || task.updated || task.created || "");
  return Number.isNaN(ts) ? 0 : ts;
}

function sortGroupTasks(rows: BoardTask[]): BoardTask[] {
  return [...rows].sort(
    (a, b) => taskRank(a) - taskRank(b) || taskRecencyMs(b) - taskRecencyMs(a) || (b.number || 0) - (a.number || 0),
  );
}

function bucketPlan(
  rows: BoardTask[],
  canceled: BoardTask[],
  forceCanceled: boolean,
  fallbackKey: string,
  fallbackLabel: string,
  keyAndLabel: (task: BoardTask) => { key: string; label: string },
): TaskGroupPlan[] {
  const buckets = new Map<string, { label: string; rows: BoardTask[] }>();
  for (const task of rows) {
    const info = keyAndLabel(task);
    const key = info.key || fallbackKey;
    const label = info.key ? info.label : fallbackLabel;
    const entry = buckets.get(key) || { label, rows: [] };
    entry.rows.push(task);
    buckets.set(key, entry);
  }
  const groups: TaskGroupPlan[] = Array.from(buckets.entries())
    .map(([key, entry]) => ({
      key,
      label: entry.label,
      rows: sortGroupTasks(entry.rows),
      defaultOpen: true,
      forceOpen: false,
      defaultLimit: 8,
    }))
    .sort((a, b) => {
      if (a.key === fallbackKey) return 1;
      if (b.key === fallbackKey) return -1;
      const aOpen = Number(a.rows.some(isOpenTask));
      const bOpen = Number(b.rows.some(isOpenTask));
      if (aOpen !== bOpen) return bOpen - aOpen;
      return a.label.localeCompare(b.label);
    });
  if (canceled.length) {
    groups.push({
      key: "canceled",
      label: taskStatusLabels.canceled || "Canceled",
      rows: canceled,
      defaultOpen: false,
      forceOpen: forceCanceled,
    });
  }
  return groups;
}

// Pure disclosure plan for the Board. In Status mode, Done shows the recent 5 Tasks
// by default and Canceled stays collapsed unless a filter matches inside it.
export function boardGroupPlan(
  tasks: BoardTask[],
  filters: Filters,
  groupBy: BoardGroupBy = "status",
  bots: BotSummary[] = [],
) {
  const visible = tasks.filter((task) => matchesFilter(task, filters));
  const narrowed = Boolean(filters.query.trim() || filters.tag !== "all");
  const forced = (state: string, rows: BoardTask[]) => filters.status === state || (narrowed && rows.length > 0);
  const canceled = visible.filter((task) => !taskNeedsYou(task) && taskStatus(task) === "canceled");

  if (groupBy === "tag" || groupBy === "assignee") {
    const activeAndDone = visible.filter((task) => taskNeedsYou(task) || taskStatus(task) !== "canceled");
    const groups = groupBy === "tag"
      ? bucketPlan(activeAndDone, canceled, forced("canceled", canceled), "__untagged__", "Untagged", (task) => {
          const tag = (task.tags || []).find((t) => t.trim())?.trim() || "";
          return { key: tag, label: tag ? `#${tag}` : "Untagged" };
        })
      : bucketPlan(activeAndDone, canceled, forced("canceled", canceled), "__unassigned__", "Unassigned", (task) => {
          const id = (task.assignees || []).find((a) => a.trim())?.trim() || "";
          const name = bots.find((bot) => bot.id === id)?.name || id;
          return { key: id, label: id ? `@${name}` : "Unassigned" };
        });
    const idle = !activeAndDone.length && canceled.length > 0 && filters.status !== "canceled";
    return { visible, idle, groups };
  }

  if (groupBy === "none") {
    const activeAndDone = sortGroupTasks(visible.filter((task) => taskNeedsYou(task) || taskStatus(task) !== "canceled"));
    const groups: TaskGroupPlan[] = [];
    if (activeAndDone.length) {
      groups.push({
        key: "all",
        label: "Tasks",
        rows: activeAndDone,
        defaultOpen: true,
        forceOpen: true,
        defaultLimit: 20,
        hideHeader: true,
      });
    }
    if (canceled.length) {
      groups.push({
        key: "canceled",
        label: taskStatusLabels.canceled || "Canceled",
        rows: canceled,
        defaultOpen: false,
        forceOpen: forced("canceled", canceled),
      });
    }
    const idle = !activeAndDone.length && canceled.length > 0 && filters.status !== "canceled";
    return { visible, idle, groups };
  }

  const rowsFor = (state: string) => visible.filter((task) => !taskNeedsYou(task) && taskStatus(task) === state);
  const attention = visible.filter(taskNeedsYou);
  const active = rowsFor("in_progress");
  const waiting = rowsFor("waiting");
  const todo = rowsFor("todo");
  const done = rowsFor("delivered");
  const hasOpen = Boolean(attention.length || active.length || waiting.length || todo.length);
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
