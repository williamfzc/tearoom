/**
 * Derived progress and Needs-you predicates for one Task, shared by the
 * Workspace Rail, Project Board, and Task Side Peek.
 * Reads the snapshot's per-phase Worker tallies and the Task side-thread Bot
 * count; `in_progress` with neither is idle, so the UI never shows a working
 * animation for a Task that is not actually advancing.
 */
import type { TaskSummary } from "../ipc/types";

export type TaskPhase =
  | "running" | "launching" | "queued" | "bot"
  | "idle" | "waiting" | "todo" | "delivered" | "canceled";

export interface TaskProgress {
  advancing: boolean;
  active: number;
  running: number;
  launching: number;
  queued: number;
  botWorking: number;
  phase: TaskPhase;
  tone: "working" | "waking" | "idle" | "ready" | "off";
  label: string;
}

type TaskProgressInput = Pick<TaskSummary, "status" | "workers"> & {
  botThreads?: { working?: number };
};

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

/**
 * `botWorkingOverride` lets the Task detail count live Bot sessions directly;
 * the Board reads the projection's `botThreads.working` instead.
 */
export function taskProgress(task: TaskProgressInput, botWorkingOverride?: number): TaskProgress {
  const counts = task.workers;
  const running = counts?.running ?? 0;
  const launching = counts?.launching ?? 0;
  const queued = counts?.pending ?? 0;
  const active = counts?.active ?? running + launching + queued;
  const botWorking = botWorkingOverride ?? task.botThreads?.working ?? 0;
  // Snapshots without phase tallies only carry `active`; count it as running.
  const runningCount = running + (active > 0 && running + launching + queued === 0 ? active : 0);
  const queuedCount = launching + queued;
  const base = { active, botWorking };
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
  if (botWorking > 0) {
    return {
      ...base, advancing: true, running: 0, launching: 0, queued: 0,
      phase: "bot", tone: "working",
      label: `${botWorking} bot${botWorking === 1 ? "" : "s"} working`,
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
