/**
 * Pure multi-host aggregation and creation destination rules in the Outside UI layer.
 * Combines Local and paired remote snapshots into home-qualified rail lists.
 */
import { LOCAL_HOST_KEY, LOCAL_HOST_LABEL, scopedKey, type HostKey, type HostStatus, type HostSummary } from "../ipc/hosts";
import type { BotSummary, ProjectSummary, WorkspaceSnapshot } from "../ipc/types";
import { needsYouLabel } from "../presentation";
import { botLiveState } from "./liveState";
import { taskNeedReasons, taskNeedsYou } from "./taskProgress";

export interface HostDirectoryEntry {
  key: HostKey;
  kind: "local" | "remote";
  label: string;
  origin?: string;
  status: HostStatus;
  error?: string;
  snapshot?: WorkspaceSnapshot;
}

export interface CombinedBot {
  key: string;
  hostKey: HostKey;
  hostLabel: string;
  bot: BotSummary;
  ambiguous: boolean;
}

export interface CombinedProject {
  key: string;
  hostKey: HostKey;
  hostLabel: string;
  project: ProjectSummary;
  ambiguous: boolean;
}

export interface CombinedNeed {
  key: string;
  hostKey: HostKey;
  hostLabel: string;
  kind: "bot" | "task" | "project";
  id: string;
  projectId?: string;
  threadId?: string;
  title: string;
  reasonLabel: string;
  count?: number;
}

export interface CombinedDirectory {
  isMultiHost: boolean;
  bots: CombinedBot[];
  projects: CombinedProject[];
  needs: CombinedNeed[];
  unavailable: HostDirectoryEntry[];
}

export interface CreateDestination {
  ask: boolean;
  hostKey: HostKey | null;
  projectId?: string;
  candidates: HostDirectoryEntry[];
  unavailable: HostDirectoryEntry[];
}

export function classifyHostError(error: unknown): HostStatus {
  const message = (error instanceof Error ? error.message : String(error || "")).toLowerCase();
  if (message.includes("workspace mismatch") || message.includes("now serves workspace") || message.includes("blocked:")) {
    return "mismatch";
  }
  if (message.includes("revoked") || message.includes("expired") || message.includes("401") || message.includes("pair this client")) {
    return "revoked";
  }
  return "offline";
}

export function hostStatusLabel(status: HostStatus): string {
  if (status === "mismatch") return "Workspace mismatch";
  if (status === "revoked") return "Revoked";
  if (status === "offline") return "Offline";
  if (status === "loading") return "Connecting…";
  return "Online";
}

function normalizedName(value: string): string {
  return value.trim().toLowerCase();
}

function collectBotNeed(entry: HostDirectoryEntry, bot: BotSummary): CombinedNeed | null {
  const live = botLiveState(bot);
  const sideAsk = bot.threads?.find((thread) => thread.openAskCount > 0);
  const sideNeed = bot.threads?.find((thread) => botLiveState({
    status: thread.status, activity: thread.activity, unread: thread.unread, attention: thread.attention,
  }).tone === "needs");
  const totalAsks = bot.openAskCount + (bot.threads?.reduce((sum, t) => sum + (t.kind === "side" ? t.openAskCount : 0), 0) ?? 0);
  if (totalAsks > 0) {
    return {
      key: `${entry.key}:need:bot:${bot.id}`,
      hostKey: entry.key,
      hostLabel: entry.label,
      kind: "bot",
      id: bot.id,
      threadId: bot.openAskCount > 0 ? bot.directProjectId : sideAsk?.id,
      title: `@${bot.name}`,
      reasonLabel: needsYouLabel("ask"),
      count: totalAsks,
    };
  }
  if (live.tone === "needs" || sideNeed) {
    const label = live.tone === "needs"
      ? (bot.attention ? needsYouLabel("attention") : needsYouLabel("blocked"))
      : (sideNeed?.attention ? needsYouLabel("attention") : needsYouLabel("blocked"));
    return {
      key: `${entry.key}:need:bot:${bot.id}`,
      hostKey: entry.key,
      hostLabel: entry.label,
      kind: "bot",
      id: bot.id,
      threadId: live.tone === "needs" ? bot.directProjectId : sideNeed?.id,
      title: `@${bot.name}`,
      reasonLabel: label,
    };
  }
  return null;
}

export function combineHosts(entries: HostDirectoryEntry[]): CombinedDirectory {
  const isMultiHost = entries.length > 1;
  const unavailable = entries.filter(
    (entry) => entry.status === "offline" || entry.status === "revoked" || entry.status === "mismatch",
  );
  const online = entries.filter((entry) => entry.status === "online" && Boolean(entry.snapshot));

  const botNameHosts = new Map<string, Set<HostKey>>();
  const projectTitleHosts = new Map<string, Set<HostKey>>();
  for (const entry of online) {
    for (const bot of entry.snapshot!.bots) {
      const key = normalizedName(bot.name);
      if (!botNameHosts.has(key)) botNameHosts.set(key, new Set());
      botNameHosts.get(key)!.add(entry.key);
    }
    for (const project of entry.snapshot!.projects) {
      const key = normalizedName(project.title);
      if (!projectTitleHosts.has(key)) projectTitleHosts.set(key, new Set());
      projectTitleHosts.get(key)!.add(entry.key);
    }
  }

  const bots: CombinedBot[] = [];
  const projects: CombinedProject[] = [];
  const needs: CombinedNeed[] = [];

  for (const entry of online) {
    const snap = entry.snapshot!;
    for (const bot of snap.bots) {
      const ambiguous = (botNameHosts.get(normalizedName(bot.name))?.size ?? 0) > 1;
      bots.push({ key: scopedKey(entry.key, bot.id), hostKey: entry.key, hostLabel: entry.label, bot, ambiguous });
      const need = collectBotNeed(entry, bot);
      if (need) needs.push(need);
    }
    for (const project of snap.projects) {
      const ambiguous = (projectTitleHosts.get(normalizedName(project.title))?.size ?? 0) > 1;
      projects.push({ key: scopedKey(entry.key, project.id), hostKey: entry.key, hostLabel: entry.label, project, ambiguous });
      let taskNeedCount = 0;
      for (const task of project.tasks || []) {
        if (!taskNeedsYou(task)) continue;
        taskNeedCount += 1;
        const reasons = Array.from(new Set(taskNeedReasons(task).map(needsYouLabel)));
        needs.push({
          key: `${entry.key}:need:task:${task.id}`,
          hostKey: entry.key,
          hostLabel: entry.label,
          kind: "task",
          id: task.id,
          projectId: project.id,
          title: `#${task.number} ${task.title}`,
          reasonLabel: reasons.join(" · ") || "Needs you",
        });
      }
      const nonTaskNeed = (project.needsYou || []).find((item) => !item.task && (item.bot || (item.reason === "ask" && taskNeedCount === 0)));
      if (nonTaskNeed) {
        needs.push({
          key: `${entry.key}:need:project:${project.id}`,
          hostKey: entry.key,
          hostLabel: entry.label,
          kind: "project",
          id: project.id,
          title: project.title,
          reasonLabel: needsYouLabel(nonTaskNeed.reason),
        });
      }
    }
  }

  return { isMultiHost, bots, projects, needs, unavailable };
}

export function initialLocalEntry(): HostDirectoryEntry {
  return { key: LOCAL_HOST_KEY, kind: "local", label: LOCAL_HOST_LABEL, status: "loading" };
}

export function mergeHostRegistry(prev: HostDirectoryEntry[], remotes: HostSummary[]): HostDirectoryEntry[] {
  const byKey = new Map(prev.map((entry) => [entry.key, entry]));
  const local = byKey.get(LOCAL_HOST_KEY) ?? initialLocalEntry();
  const nextRemotes = remotes.map((host): HostDirectoryEntry => {
    const existing = byKey.get(host.workspaceId);
    return existing
      ? { ...existing, label: host.label, origin: host.origin }
      : { key: host.workspaceId, kind: "remote", label: host.label, origin: host.origin, status: "loading" };
  });
  return [local, ...nextRemotes];
}

export function snapshotHasLiveWork(snapshot?: WorkspaceSnapshot): boolean {
  if (!snapshot) return false;
  return snapshot.bots.some((bot) => bot.status === "working" || bot.unread > 0 || (bot.activeCount ?? 0) > 0)
    || snapshot.projects.some((project) => (project.counts?.activeWorkers ?? 0) > 0);
}

export function resolveCreateDestination(input: {
  kind: "bot" | "project" | "task";
  entries: HostDirectoryEntry[];
  activeHostKey: HostKey;
  routeKind: "empty" | "settings" | "project" | "bot";
  pinnedHostKey?: HostKey;
  pinnedProjectId?: string;
}): CreateDestination {
  const { entries, activeHostKey, routeKind, pinnedHostKey, pinnedProjectId } = input;
  const candidates = entries.filter((entry) => entry.status === "online");
  const unavailable = entries.filter(
    (entry) => entry.status === "offline" || entry.status === "revoked" || entry.status === "mismatch",
  );
  if (entries.length <= 1) {
    return { ask: false, hostKey: entries[0]?.key ?? LOCAL_HOST_KEY, projectId: pinnedProjectId, candidates, unavailable };
  }
  if (pinnedHostKey) {
    return { ask: false, hostKey: pinnedHostKey, projectId: pinnedProjectId, candidates, unavailable };
  }
  const activeOnline = candidates.some((entry) => entry.key === activeHostKey);
  const contextualHost = (routeKind === "bot" || routeKind === "project") && activeOnline ? activeHostKey : null;
  return { ask: true, hostKey: contextualHost, projectId: pinnedProjectId, candidates, unavailable };
}
