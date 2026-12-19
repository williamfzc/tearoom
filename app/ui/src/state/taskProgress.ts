/**
 * Derived progress and Needs-you predicates for one Task, shared by the
 * Workspace Rail, Project Board, and Task Side Peek.
 * Under Model B, Bots share a single warm Direct session across Tasks, so
 * Task-level advancing progress is derived strictly from per-phase Worker
 * tallies; `in_progress` with no active Worker is idle.
 */
import type { TaskSummary } from "../ipc/types";

export type TaskPhase =
  | "running" | "launching" | "queued"
  | "idle" | "waiting" | "todo" | "delivered" | "canceled";

export interface TaskProgress {
  advancing: boolean;
  active: number;
  running: number;
  launching: number;
  queued: number;
  phase: TaskPhase;
  tone: "working" | "waking" | "idle" | "ready" | "off";
  label: string;
}

type TaskProgressInput = Pick<TaskSummary, "status" | "workers">;

type TaskNeedsInput = {
  needsYou?: Array<string | { reason?: string }>;
  openAsks?: unknown[];
};

export function taskNeedReasons(task: TaskNeedsInput): string[] {
  const reasons = (task.needsYou || [])
    .map((reason) => (typeof reason === "string" ? reason : reason?.reason || ""))
    .filter(Boolean);
  if (reasons.length > 0) return reasons;
  return (task.openAsks?.length ?? 0) > 0 ? ["ask"] : [];
}

export function taskNeedsYou(task: TaskNeedsInput): boolean {
  return taskNeedReasons(task).length > 0;
}

const workersLabel = (count: number) => `${count} worker${count === 1 ? "" : "s"}`;

export function taskProgress(task: TaskProgressInput): TaskProgress {
  const counts = task.workers;
  const running = counts?.running ?? 0;
  const launching = counts?.launching ?? 0;
  const queued = counts?.pending ?? 0;
  const active = counts?.active ?? running + launching + queued;
  // Snapshots without phase tallies only carry `active`; count it as running.
  const runningCount = running + (active > 0 && running + launching + queued === 0 ? active : 0);
  const queuedCount = launching + queued;
  const base = { active };
  if (runningCount > 0) {
    return {
      ...base, advancing: true, running: runningCount, launching, queued,
      phase: "running", tone: "working",
      label: `${workersLabel(runningCount)} running${queuedCount ? ` · ${queuedCount} queued` : ""}`,
    };
  }
  if (launching > 0) {
    return {
      ...base, advancing: true, running: 0, launching, queued,
      phase: "launching", tone: "waking",
      label: `${workersLabel(launching)} launching${queued ? ` · ${queued} queued` : ""}`,
    };
  }
  if (queued > 0) {
    return {
      ...base, advancing: true, running: 0, launching: 0, queued,
      phase: "queued", tone: "waking", label: `${workersLabel(queued)} queued`,
    };
  }
  const idle = { ...base, advancing: false, running: 0, launching: 0, queued: 0 };
  switch (task.status) {
    case "in_progress":
      return { ...idle, phase: "idle", tone: "idle", label: "Idle · no active worker" };
    case "waiting":
      return { ...idle, phase: "waiting", tone: "idle", label: "Waiting · not advancing" };
    case "delivered":
      return { ...idle, phase: "delivered", tone: "ready", label: "Delivered" };
    case "canceled":
      return { ...idle, phase: "canceled", tone: "off", label: "Canceled" };
    default:
      return { ...idle, phase: "todo", tone: "off", label: "To do" };
  }
}

export interface TaskGroupPulse {
  needs: number;
  working: number;
  open: number;
  tone: "needs" | "working" | "idle";
  latestAt: string | null;
}

export interface TaskLabelPulse extends TaskGroupPulse {
  tag: string;
}

export type TaskPulseInput = {
  status?: string;
  workers?: TaskSummary["workers"];
  needsYou?: Array<string | { reason?: string }>;
  openAsks?: unknown[];
  updated?: string;
  created?: string;
  latestActivity?: { at?: string } | null;
  tags?: string[];
};

const PULSE_RANK: Record<TaskGroupPulse["tone"], number> = { needs: 0, working: 1, idle: 2 };

export function taskPulseRank(tone: TaskGroupPulse["tone"]): number {
  return PULSE_RANK[tone];
}

const isOpenTask = (task: TaskPulseInput) =>
  (task.status !== "delivered" && task.status !== "canceled") || taskNeedsYou(task);

export function taskGroupPulse(tasks: TaskPulseInput[]): TaskGroupPulse {
  let needs = 0;
  let working = 0;
  let open = 0;
  let latestAt: string | null = null;
  let latestMs = -1;
  for (const task of tasks) {
    const taskNeeds = taskNeedsYou(task);
    if (taskNeeds) needs += 1;
    else if (taskProgress({ status: (task.status || "todo") as TaskSummary["status"], workers: task.workers! }).advancing) working += 1;
    if (isOpenTask(task)) open += 1;
    const candidate = task.latestActivity?.at || task.updated || task.created;
    if (candidate) {
      const ms = Date.parse(candidate);
      if (!Number.isNaN(ms) && ms > latestMs) {
        latestMs = ms;
        latestAt = candidate;
      }
    }
  }
  const tone: TaskGroupPulse["tone"] = needs > 0 ? "needs" : working > 0 ? "working" : "idle";
  return { needs, working, open, tone, latestAt };
}

export function summarizeTaskLabels(tasks: TaskPulseInput[]): TaskLabelPulse[] {
  const buckets = new Map<string, TaskPulseInput[]>();
  for (const task of tasks) {
    if (!isOpenTask(task)) continue;
    const seen = new Set<string>();
    for (const raw of task.tags || []) {
      const tag = raw.trim();
      if (!tag || seen.has(tag)) continue;
      seen.add(tag);
      const list = buckets.get(tag) || [];
      list.push(task);
      buckets.set(tag, list);
    }
  }
  return Array.from(buckets.entries())
    .map(([tag, list]) => ({ tag, ...taskGroupPulse(list) }))
    .sort((a, b) => {
      const rankDiff = PULSE_RANK[a.tone] - PULSE_RANK[b.tone];
      if (rankDiff !== 0) return rankDiff;
      const aMs = a.latestAt ? Date.parse(a.latestAt) : -1;
      const bMs = b.latestAt ? Date.parse(b.latestAt) : -1;
      if (bMs !== aMs) return bMs - aMs;
      return a.tag.localeCompare(b.tag);
    });
}
