// Pure Home overview projection over the existing WorkspaceSnapshot entities.
// Derives Needs-you triage, Running pulse, Recently delivered Tasks, and rail counts.
import type { BotSummary, OpenAsk, RunningWakeSummary, TaskSummary, WorkspaceSnapshot } from "../ipc/types";
import { botLiveState } from "./liveState";
import { taskProgress, type TaskProgress } from "./taskProgress";

export type HomeNeedItem =
  | {
      kind: "task";
      key: string;
      priority: number;
      sortAt: number;
      projectId: string;
      projectTitle: string;
      task: TaskSummary;
      reasons: string[];
      ask: OpenAsk | null;
    }
  | {
      kind: "bot";
      key: string;
      priority: number;
      sortAt: number;
      bot: BotSummary;
      reasonLabel: string;
      detail: string;
      isTerminalBlocked: boolean;
    };

export type HomeRunningItem =
  | {
      kind: "task";
      key: string;
      startedMs: number | null;
      projectId: string;
      projectTitle: string;
      task: TaskSummary;
      progress: TaskProgress;
    }
  | {
      kind: "bot";
      key: string;
      startedMs: null;
      bot: BotSummary;
      label: string;
      detail: string;
      tone: "working" | "waking";
    }
  | {
      kind: "wake";
      key: string;
      startedMs: number;
      wake: RunningWakeSummary;
    };

export interface HomeDeliveredItem {
  key: string;
  projectId: string;
  projectTitle: string;
  task: TaskSummary;
  at: string;
  sortAt: number;
}

export interface HomeSummary {
  needsYou: HomeNeedItem[];
  running: HomeRunningItem[];
  recentlyDelivered: HomeDeliveredItem[];
  allClear: boolean;
}

const DELIVERED_CAP = 20;

function parseTimestamp(iso?: string | null): number {
  if (!iso) return 0;
  const parsed = Date.parse(iso);
  return Number.isNaN(parsed) ? 0 : parsed;
}

function taskTimestamp(task: TaskSummary): { at: string; sortAt: number } {
  const at = task.latestActivity?.at || task.updated || task.created || "";
  return { at, sortAt: parseTimestamp(at) };
}

function normalizedReasons(task: TaskSummary): string[] {
  return (task.needsYou ?? [])
    .map((entry) => (typeof entry === "string" ? entry : entry.reason))
    .filter((reason): reason is string => Boolean(reason));
}

export function buildHomeSummary(snapshot: WorkspaceSnapshot): HomeSummary {
  const needsYou: HomeNeedItem[] = [];
  const running: HomeRunningItem[] = [];
  const recentlyDelivered: HomeDeliveredItem[] = [];

  for (const project of snapshot.projects) {
    for (const task of project.tasks) {
      const reasons = normalizedReasons(task);
      const { at, sortAt } = taskTimestamp(task);
      if (reasons.length > 0) {
        const ask = task.openAsks?.[0] ?? null;
        const priority = ask || reasons.includes("ask") ? 0 : reasons.includes("blocked") ? 1 : 2;
        needsYou.push({
          kind: "task",
          key: `task:${task.id}`,
          priority,
          sortAt,
          projectId: project.id,
          projectTitle: project.title,
          task,
          reasons,
          ask,
        });
      }
      const progress = taskProgress(task);
      if (progress.advancing) {
        const startedMs = task.latestActivity?.kind === "worker_active"
          ? (task.latestActivity.startedMs ?? null) : null;
        running.push({
          kind: "task",
          key: `task:${task.id}`,
          startedMs,
          projectId: project.id,
          projectTitle: project.title,
          task,
          progress,
        });
      }
      if (task.status === "delivered") {
        recentlyDelivered.push({
          key: `delivered:${task.id}`,
          projectId: project.id,
          projectTitle: project.title,
          task,
          at,
          sortAt,
        });
      }
    }
  }

  for (const bot of snapshot.bots) {
    const live = botLiveState(bot);
    if (bot.openAskCount > 0 || live.tone === "needs") {
      const hasAsk = bot.openAskCount > 0;
      const isTerminalBlocked = live.label === "Blocked" || live.label === "Terminal error";
      const priority = hasAsk ? 0 : isTerminalBlocked ? 1 : 2;
      const reasonLabel = hasAsk
        ? (bot.openAskCount > 1 ? `Needs your answer (${bot.openAskCount})` : "Needs your answer")
        : live.label;
      const detail = hasAsk ? (bot.openAsks?.[0]?.text || "") : (live.detail || bot.attention || "");
      needsYou.push({
        kind: "bot",
        key: `bot:${bot.id}`,
        priority,
        sortAt: 0,
        bot,
        reasonLabel,
        detail,
        isTerminalBlocked,
      });
    }
    // Check direct session activity with activeCount: 0 so a Bot whose Workers are
    // already represented as active Tasks is not double-counted in Running.
    const directLive = botLiveState({
      status: bot.status,
      activity: bot.activity,
      unread: bot.unread,
      attention: bot.attention,
      activeCount: 0,
    });
    if (directLive.tone === "working" || directLive.tone === "waking") {
      running.push({
        kind: "bot",
        key: `bot:${bot.id}`,
        startedMs: null,
        bot,
        label: directLive.label,
        detail: directLive.detail,
        tone: directLive.tone,
      });
    }
  }

  for (const wake of snapshot.runningWakes ?? []) {
    running.push({
      kind: "wake",
      key: `wake:${wake.projectId}:${wake.seq}:${wake.occurrence}`,
      startedMs: wake.startedMs,
      wake,
    });
  }

  needsYou.sort((a, b) => a.priority - b.priority || b.sortAt - a.sortAt || a.key.localeCompare(b.key));
  running.sort((a, b) => (b.startedMs ?? 0) - (a.startedMs ?? 0) || a.key.localeCompare(b.key));
  recentlyDelivered.sort((a, b) => b.sortAt - a.sortAt || b.task.number - a.task.number || a.key.localeCompare(b.key));

  return {
    needsYou,
    running,
    recentlyDelivered: recentlyDelivered.slice(0, DELIVERED_CAP),
    allClear: needsYou.length === 0 && running.length === 0,
  };
}

export function homeCounts(snapshot: WorkspaceSnapshot): { needs: number; running: number } {
  const summary = buildHomeSummary(snapshot);
  return { needs: summary.needsYou.length, running: summary.running.length };
}
