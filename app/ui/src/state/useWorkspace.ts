// Workspace selection and multi-host polling for the desktop renderer.
// Keeps route and host changes synchronous and publishes only the latest IPC read.
import { useCallback, useEffect, useRef, useState } from "react";
import { activeHostKey, LOCAL_HOST_KEY, scopedKey, setActiveHost, subscribeActiveHost, subscribeHostRegistry, type HostKey, type HostSummary } from "../ipc/hosts";
import { formatDisconnectMessage, transport } from "../ipc/transport";
import type { AgentDto, BotSummary, WorkspaceSnapshot } from "../ipc/types";
import { syncThemeConfig, themeSyncEpoch } from "./appearance";
import { classifyHostError, initialLocalEntry, mergeHostRegistry, snapshotHasLiveWork, type HostDirectoryEntry } from "./hostDirectory";
import { readWorkspaceSelection, type ProjectRead, type TaskRead } from "./workspace-reads";

export type Route = { kind: "empty" | "settings" | "project" | "bot"; id: string | null };
interface Selection { hostKey: HostKey; route: Route; taskId: string | null }
const emptyRoute: Route = { kind: "empty", id: null };
const REMOTE_RETRY_BACKOFF_MS = 15_000;

function defaultRoute(snapshot: WorkspaceSnapshot): Route {
  if (snapshot.projects.length > 0) return { kind: "project", id: snapshot.projects[0]!.id };
  if (snapshot.bots.length > 0) return { kind: "bot", id: snapshot.bots[0]!.id };
  return emptyRoute;
}

function survivingRoute(snapshot: WorkspaceSnapshot, route: Route): Route {
  if (route.kind === "settings") return route;
  if (route.kind === "bot") return snapshot.bots.some((bot) => bot.id === route.id) ? route : defaultRoute(snapshot);
  if (route.kind === "project") return snapshot.projects.some((project) => project.id === route.id) ? route : defaultRoute(snapshot);
  return defaultRoute(snapshot);
}

export function resolveBotThread(bot: BotSummary, preferred?: string | null): string {
  if (preferred && (preferred === bot.directProjectId || bot.threads?.some((t) => t.id === preferred))) return preferred;
  return bot.directProjectId;
}

export function useWorkspace() {
  const [selection, setSelection] = useState<Selection>({ hostKey: LOCAL_HOST_KEY, route: emptyRoute, taskId: null });
  const [hosts, setHosts] = useState<HostDirectoryEntry[]>(() => [initialLocalEntry()]);
  const [botThreads, setBotThreads] = useState<Record<string, string>>({});
  const [agentsByHost, setAgentsByHost] = useState<Record<HostKey, AgentDto[]>>({});
  const [projectRead, setProjectRead] = useState<ProjectRead | null>(null);
  const [taskRead, setTaskRead] = useState<TaskRead | null>(null);
  const [readError, setReadError] = useState("");
  const selected = useRef(selection);
  const hostsRef = useRef(hosts);
  const activeThreads = useRef(botThreads);
  const cachedAgents = useRef(agentsByHost);
  const sequence = useRef(0);
  const registryEpoch = useRef(0);
  const pending = useRef(false);
  const dirty = useRef(false);
  const liveWork = useRef(false);
  const suppressHostSync = useRef(false);
  const bgInFlight = useRef(new Set<HostKey>());
  const bgFailedAt = useRef(new Map<HostKey, number>());

  const updateHostEntry = useCallback((key: HostKey, patch: Partial<HostDirectoryEntry>) => {
    let changed = false;
    const next = hostsRef.current.map((entry) => {
      if (entry.key !== key) return entry;
      changed = true;
      return { ...entry, ...patch };
    });
    if (!changed) return;
    hostsRef.current = next;
    setHosts(next);
  }, []);

  const syncTransportHost = useCallback((hostKey: HostKey) => {
    const entry = hostsRef.current.find((item) => item.key === hostKey);
    suppressHostSync.current = true;
    try {
      setActiveHost(entry?.kind === "remote"
        ? { kind: "remote", workspaceId: entry.key, label: entry.label, origin: entry.origin || "" }
        : { kind: "local" });
    } finally {
      suppressHostSync.current = false;
    }
  }, []);

  const applySelection = useCallback((hostKey: HostKey, route: Route, taskId: string | null) => {
    const next = { hostKey, route, taskId };
    selected.current = next;
    setSelection(next);
  }, []);

  const select = useCallback((route: Route, taskId: string | null, hostKey?: HostKey) => {
    const prev = selected.current;
    const nextHost = hostKey ?? prev.hostKey;
    const hostChanged = prev.hostKey !== nextHost;
    if (hostChanged || prev.route.kind !== route.kind || prev.route.id !== route.id || prev.taskId !== taskId) {
      sequence.current += 1;
      pending.current = false;
    }
    if (hostChanged) {
      syncTransportHost(nextHost);
      setProjectRead(null);
      setTaskRead(null);
      setReadError("");
    }
    applySelection(nextHost, route, taskId);
  }, [applySelection, syncTransportHost]);

  const refreshBackgroundHosts = useCallback((activeKey: HostKey, forceAll = false) => {
    const epoch = registryEpoch.current;
    const now = Date.now();
    for (const entry of hostsRef.current) {
      if (entry.key === activeKey || bgInFlight.current.has(entry.key)) continue;
      const failedAt = bgFailedAt.current.get(entry.key);
      if (!forceAll && entry.kind === "remote" && failedAt && now - failedAt < REMOTE_RETRY_BACKOFF_MS) continue;
      bgInFlight.current.add(entry.key);
      const themeEpoch = entry.key === LOCAL_HOST_KEY ? themeSyncEpoch() : 0;
      void transport.forHost(entry.key).snapshot().then((data) => {
        if (epoch !== registryEpoch.current) return;
        bgFailedAt.current.delete(entry.key);
        if (entry.key === LOCAL_HOST_KEY && data.theme) syncThemeConfig(data.theme, themeEpoch);
        updateHostEntry(entry.key, { status: "online", error: undefined, snapshot: data });
      }).catch((error) => {
        if (epoch !== registryEpoch.current) return;
        const status = classifyHostError(error);
        bgFailedAt.current.set(entry.key, Date.now());
        updateHostEntry(entry.key, {
          status,
          error: error instanceof Error ? error.message : String(error),
          ...(status === "revoked" || status === "mismatch" ? { snapshot: undefined } : {}),
        });
      }).finally(() => { bgInFlight.current.delete(entry.key); });
    }
  }, [updateHostEntry]);

  const refresh = useCallback(async (options?: { forceAll?: boolean }) => {
    const token = ++sequence.current;
    const targetHost = selected.current.hostKey;
    const themeEpoch = themeSyncEpoch();
    pending.current = true;
    dirty.current = false;
    refreshBackgroundHosts(targetHost, Boolean(options?.forceAll));
    try {
      const hostTransport = transport.forHost(targetHost);
      const [data, discovered] = await Promise.all([
        hostTransport.snapshot(),
        cachedAgents.current[targetHost]?.length ? null : hostTransport.agents().catch(() => null),
      ]);
      if (token !== sequence.current) return;
      bgFailedAt.current.delete(targetHost);
      if (targetHost === LOCAL_HOST_KEY && data.theme) syncThemeConfig(data.theme, themeEpoch);
      if (discovered?.agents.length) {
        cachedAgents.current = { ...cachedAgents.current, [targetHost]: discovered.agents };
        setAgentsByHost(cachedAgents.current);
      }
      updateHostEntry(targetHost, { status: "online", error: undefined, snapshot: data });
      const route = survivingRoute(data, selected.current.route);
      const taskId = data.projects.some((project) => project.tasks.some((task) => task.id === selected.current.taskId))
        ? selected.current.taskId : null;
      applySelection(targetHost, route, taskId);
      const activeBot = route.kind === "bot" ? data.bots.find((bot) => bot.id === route.id) : undefined;
      const threadKey = activeBot ? scopedKey(targetHost, activeBot.id) : "";
      const projectId = route.kind === "project" ? route.id
        : activeBot ? resolveBotThread(activeBot, activeThreads.current[threadKey]) : null;
      if (activeBot && projectId && activeThreads.current[threadKey] && activeThreads.current[threadKey] !== projectId) {
        activeThreads.current = { ...activeThreads.current, [threadKey]: projectId };
        setBotThreads(activeThreads.current);
      }
      const [project, task] = await readWorkspaceSelection(projectId, taskId, targetHost);
      if (token !== sequence.current) return;
      setProjectRead(project);
      setTaskRead(task);
      liveWork.current = hostsRef.current.some((entry) => snapshotHasLiveWork(entry.snapshot))
        || Boolean(project?.detail.botSessions?.some((s) => s.status === "working" || s.unread > 0))
        || Boolean(task?.workers.some((w) => w.state === "running" || w.state === "launching" || w.state === "pending"));
      setReadError("");
    } catch (error) {
      if (token === sequence.current) {
        const status = classifyHostError(error);
        const message = formatDisconnectMessage(error);
        bgFailedAt.current.set(targetHost, Date.now());
        updateHostEntry(targetHost, {
          status,
          error: message,
          ...(status === "revoked" || status === "mismatch" ? { snapshot: undefined } : {}),
        });
        setReadError(message);
      }
    } finally {
      if (token === sequence.current) {
        pending.current = false;
        if (dirty.current && !document.hidden) { dirty.current = false; void refresh(); }
      }
    }
  }, [applySelection, refreshBackgroundHosts, updateHostEntry]);

  const syncRegistry = useCallback(async (forceRefresh = true) => {
    if (transport.capabilities.isRemote) {
      if (forceRefresh) void refresh({ forceAll: true });
      return;
    }
    const list = await transport.listHosts().catch(() => [] as HostSummary[]);
    registryEpoch.current += 1;
    const merged = mergeHostRegistry(hostsRef.current, list);
    hostsRef.current = merged;
    setHosts(merged);
    if (!merged.some((entry) => entry.key === selected.current.hostKey)) {
      syncTransportHost(LOCAL_HOST_KEY);
      setProjectRead(null);
      setTaskRead(null);
      setReadError("");
      applySelection(LOCAL_HOST_KEY, emptyRoute, null);
    }
    if (forceRefresh) void refresh({ forceAll: true });
  }, [applySelection, refresh, syncTransportHost]);

  const selectBotThread = useCallback((botId: string, threadId: string, hostKey?: HostKey) => {
    const key = scopedKey(hostKey ?? selected.current.hostKey, botId);
    activeThreads.current = { ...activeThreads.current, [key]: threadId };
    setBotThreads(activeThreads.current);
    void refresh();
  }, [refresh]);

  useEffect(() => {
    void syncRegistry(true);
    let debounce: ReturnType<typeof setTimeout> | null = null;
    const unsubscribe = transport.subscribeChanges(() => {
      if (document.hidden) return;
      if (debounce) clearTimeout(debounce);
      debounce = setTimeout(() => { if (pending.current) dirty.current = true; else void refresh(); }, 150);
    });
    const unsubscribeRegistry = subscribeHostRegistry(() => { void syncRegistry(true); });
    const unsubscribeHost = subscribeActiveHost(() => {
      if (suppressHostSync.current) return;
      const nextHost = activeHostKey();
      if (nextHost === selected.current.hostKey) return;
      sequence.current += 1;
      pending.current = false;
      dirty.current = false;
      setProjectRead(null);
      setTaskRead(null);
      setReadError("");
      applySelection(nextHost, selected.current.route.kind === "settings" ? selected.current.route : emptyRoute, null);
      void refresh({ forceAll: true });
    });
    const onVisibility = () => { if (!document.hidden && !pending.current) void refresh({ forceAll: true }); };
    document.addEventListener("visibilitychange", onVisibility);
    let timer: ReturnType<typeof setTimeout> | null = null;
    let alive = true;
    const scheduleNext = () => {
      if (!alive) return;
      const intervalMs = transport.capabilities.isRemote ? 30000 : (liveWork.current ? 750 : 3000);
      timer = setTimeout(() => {
        if (!alive) return;
        if (!document.hidden && !pending.current) void refresh().finally(scheduleNext);
        else scheduleNext();
      }, intervalMs);
    };
    scheduleNext();
    return () => {
      alive = false;
      unsubscribe();
      unsubscribeRegistry();
      unsubscribeHost();
      document.removeEventListener("visibilitychange", onVisibility);
      if (debounce) clearTimeout(debounce);
      if (timer) clearTimeout(timer);
      sequence.current += 1;
    };
  }, [applySelection, refresh, syncRegistry]);

  const activeEntry = hosts.find((entry) => entry.key === selection.hostKey);
  const localEntry = hosts.find((entry) => entry.key === LOCAL_HOST_KEY);
  return {
    ...selection,
    hosts,
    activeHostEntry: activeEntry,
    localSnapshot: localEntry?.snapshot,
    botThreads,
    snapshot: activeEntry?.snapshot,
    agents: agentsByHost[selection.hostKey] ?? [],
    projectRead,
    taskRead,
    readError,
    select,
    selectBotThread,
    refresh,
  };
}
