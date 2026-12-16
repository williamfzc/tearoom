// Workspace selection and polling for the desktop renderer.
// Keeps route changes synchronous and publishes only the latest IPC read.
import { useCallback, useEffect, useRef, useState } from "react";
import { transport } from "../ipc/transport";
import { subscribeActiveHost } from "../ipc/hosts";
import type { AgentDto, BotSummary, WorkspaceSnapshot } from "../ipc/types";
import { syncThemeConfig, themeSyncEpoch } from "./appearance";
import { readWorkspaceSelection, type ProjectRead, type TaskRead } from "./workspace-reads";

export type Route = { kind: "empty" | "settings" | "project" | "bot"; id: string | null };
interface Selection { route: Route; taskId: string | null }
const emptyRoute: Route = { kind: "empty", id: null };

function defaultRoute(snapshot: WorkspaceSnapshot): Route {
  if (snapshot.projects.length > 0) return { kind: "project", id: snapshot.projects[0]!.id };
  if (snapshot.bots.length > 0) return { kind: "bot", id: snapshot.bots[0]!.id };
  return emptyRoute;
}

function survivingRoute(snapshot: WorkspaceSnapshot, route: Route): Route {
  if (route.kind === "settings") return route;
  if (route.kind === "bot") {
    return snapshot.bots.some((bot) => bot.id === route.id) ? route : defaultRoute(snapshot);
  }
  if (route.kind === "project") {
    return snapshot.projects.some((project) => project.id === route.id) ? route : defaultRoute(snapshot);
  }
  return defaultRoute(snapshot);
}

export function resolveBotThread(bot: BotSummary, preferred?: string | null): string {
  if (preferred && (preferred === bot.directProjectId || bot.threads?.some((t) => t.id === preferred))) {
    return preferred;
  }
  return bot.directProjectId;
}

export function useWorkspace() {
  const [selection, setSelection] = useState<Selection>({ route: emptyRoute, taskId: null });
  const [botThreads, setBotThreads] = useState<Record<string, string>>({});
  const [snapshot, setSnapshot] = useState<WorkspaceSnapshot>();
  const [agents, setAgents] = useState<AgentDto[]>([]);
  const [projectRead, setProjectRead] = useState<ProjectRead | null>(null);
  const [taskRead, setTaskRead] = useState<TaskRead | null>(null);
  const [readError, setReadError] = useState("");
  const selected = useRef(selection);
  const activeThreads = useRef(botThreads);
  const cachedAgents = useRef(agents);
  const sequence = useRef(0);
  const pending = useRef(false);
  const dirty = useRef(false);
  const liveWork = useRef(false);

  const applySelection = useCallback((route: Route, taskId: string | null) => {
    const next = { route, taskId };
    selected.current = next;
    setSelection(next);
  }, []);

  const select = useCallback((route: Route, taskId: string | null) => {
    const prev = selected.current;
    if (prev.route.kind !== route.kind || prev.route.id !== route.id || prev.taskId !== taskId) {
      sequence.current += 1;
      pending.current = false;
    }
    applySelection(route, taskId);
  }, [applySelection]);

  const refresh = useCallback(async () => {
    const token = ++sequence.current;
    const themeEpoch = themeSyncEpoch();
    pending.current = true;
    dirty.current = false;
    try {
      const [data, discovered] = await Promise.all([
        transport.snapshot(),
        cachedAgents.current.length ? null : transport.agents().catch(() => null),
      ]);
      if (token !== sequence.current) return;
      if (data.theme) syncThemeConfig(data.theme, themeEpoch);
      if (discovered?.agents.length) setAgents(cachedAgents.current = discovered.agents);
      const route = survivingRoute(data, selected.current.route);
      const taskId = data.projects.some((project) => project.tasks.some((task) => task.id === selected.current.taskId))
        ? selected.current.taskId : null;
      applySelection(route, taskId);
      setSnapshot(data);
      const activeBot = route.kind === "bot" ? data.bots.find((bot) => bot.id === route.id) : undefined;
      const projectId = route.kind === "project" ? route.id
        : activeBot ? resolveBotThread(activeBot, activeThreads.current[activeBot.id]) : null;
      if (activeBot && projectId && activeThreads.current[activeBot.id] && activeThreads.current[activeBot.id] !== projectId) {
        activeThreads.current = { ...activeThreads.current, [activeBot.id]: projectId };
        setBotThreads(activeThreads.current);
      }
      const [project, task] = await readWorkspaceSelection(projectId, taskId);
      if (token !== sequence.current) return;
      setProjectRead(project);
      setTaskRead(task);
      liveWork.current = data.bots.some((bot) => bot.status === "working" || bot.unread > 0 || (bot.activeCount ?? 0) > 0)
        || Boolean(project?.detail.botSessions?.some((s) => s.status === "working" || s.unread > 0))
        || Boolean(task?.workers.some((w) => w.state === "running" || w.state === "launching" || w.state === "pending"));
      setReadError("");
    } catch (error) {
      if (token === sequence.current) setReadError(error instanceof Error ? error.message : String(error));
    } finally {
      if (token === sequence.current) {
        pending.current = false;
        if (dirty.current && !document.hidden) {
          dirty.current = false;
          void refresh();
        }
      }
    }
  }, [applySelection]);

  const selectBotThread = useCallback((botId: string, threadId: string) => {
    activeThreads.current = { ...activeThreads.current, [botId]: threadId };
    setBotThreads(activeThreads.current);
    void refresh();
  }, [refresh]);

  useEffect(() => {
    void refresh();
    let debounce: ReturnType<typeof setTimeout> | null = null;
    const unsubscribe = transport.subscribeChanges(() => {
      if (document.hidden) return;
      if (debounce) clearTimeout(debounce);
      debounce = setTimeout(() => {
        if (pending.current) dirty.current = true;
        else void refresh();
      }, 150);
    });
    const unsubscribeHost = subscribeActiveHost(() => {
      sequence.current += 1;
      pending.current = false;
      dirty.current = false;
      cachedAgents.current = [];
      activeThreads.current = {};
      setAgents([]);
      setBotThreads({});
      setSnapshot(undefined);
      setProjectRead(null);
      setTaskRead(null);
      setReadError("");
      applySelection(emptyRoute, null);
      void refresh();
    });
    const onVisibility = () => {
      if (!document.hidden && !pending.current) void refresh();
    };
    document.addEventListener("visibilitychange", onVisibility);
    let timer: ReturnType<typeof setTimeout> | null = null;
    let alive = true;
    const scheduleNext = () => {
      if (!alive) return;
      const intervalMs = transport.capabilities.isRemote ? 30000 : (liveWork.current ? 750 : 3000);
      timer = setTimeout(() => {
        if (!alive) return;
        if (!document.hidden && !pending.current) {
          void refresh().finally(scheduleNext);
        } else {
          scheduleNext();
        }
      }, intervalMs);
    };
    scheduleNext();
    return () => {
      alive = false;
      unsubscribe();
      unsubscribeHost();
      document.removeEventListener("visibilitychange", onVisibility);
      if (debounce) clearTimeout(debounce);
      if (timer) clearTimeout(timer);
      sequence.current += 1;
    };
  }, [refresh]);

  return { ...selection, botThreads, snapshot, agents, projectRead, taskRead, readError, select, selectBotThread, refresh };
}
