// Workspace selection and polling for the desktop renderer.
// Keeps route changes synchronous and publishes only the latest IPC read.
import { useCallback, useEffect, useRef, useState } from "react";
import { transport } from "../ipc/transport";
import type { AgentDto, WorkspaceSnapshot } from "../ipc/types";
import { readWorkspaceSelection, type ProjectRead, type TaskRead } from "./workspace-reads";

export type Route = { kind: "home" | "settings" | "project" | "bot"; id: string | null };
interface Selection { route: Route; taskId: string | null }
const home: Route = { kind: "home", id: null };

function survivingRoute(snapshot: WorkspaceSnapshot, route: Route): Route {
  if (route.kind === "settings") return route;
  if (route.kind === "bot") {
    if (snapshot.bots.some((bot) => bot.id === route.id)) return route;
    return snapshot.bots[0] ? { kind: "bot", id: snapshot.bots[0].id } : home;
  }
  if (route.kind === "project" && snapshot.projects.some((project) => project.id === route.id)) return route;
  if (snapshot.projects[0]) return { kind: "project", id: snapshot.projects[0].id };
  if (snapshot.bots[0]) return { kind: "bot", id: snapshot.bots[0].id };
  return home;
}

export function useWorkspace() {
  const [selection, setSelection] = useState<Selection>({ route: home, taskId: null });
  const [snapshot, setSnapshot] = useState<WorkspaceSnapshot>();
  const [agents, setAgents] = useState<AgentDto[]>([]);
  const [projectRead, setProjectRead] = useState<ProjectRead | null>(null);
  const [taskRead, setTaskRead] = useState<TaskRead | null>(null);
  const [readError, setReadError] = useState("");
  const selected = useRef(selection);
  const cachedAgents = useRef(agents);
  const sequence = useRef(0);
  const pending = useRef(false);

  const select = useCallback((route: Route, taskId: string | null) => {
    const next = { route, taskId };
    selected.current = next;
    setSelection(next);
  }, []);

  const refresh = useCallback(async () => {
    const token = ++sequence.current;
    pending.current = true;
    try {
      const [data, discovered] = await Promise.all([
        transport.snapshot(),
        cachedAgents.current.length ? null : transport.agents().catch(() => null),
      ]);
      if (token !== sequence.current) return;
      if (discovered?.agents.length) setAgents(cachedAgents.current = discovered.agents);
      const route = survivingRoute(data, selected.current.route);
      const taskId = data.projects.some((project) => project.tasks.some((task) => task.id === selected.current.taskId))
        ? selected.current.taskId : null;
      select(route, taskId);
      setSnapshot(data);
      const projectId = route.kind === "project" ? route.id
        : route.kind === "bot" ? data.bots.find((bot) => bot.id === route.id)?.directProjectId : null;
      const [project, task] = await readWorkspaceSelection(projectId, taskId);
      if (token !== sequence.current) return;
      setProjectRead(project);
      setTaskRead(task);
      setReadError("");
    } catch (error) {
      if (token === sequence.current) setReadError(error instanceof Error ? error.message : String(error));
    } finally {
      if (token === sequence.current) pending.current = false;
    }
  }, [select]);

  useEffect(() => {
    void refresh();
    let debounce: ReturnType<typeof setTimeout> | null = null;
    const unsubscribe = transport.subscribeChanges(() => {
      if (document.hidden) return;
      if (debounce) clearTimeout(debounce);
      debounce = setTimeout(() => { if (!pending.current) void refresh(); }, 150);
    });
    const onVisibility = () => {
      if (!document.hidden && !pending.current) void refresh();
    };
    document.addEventListener("visibilitychange", onVisibility);
    const intervalMs = transport.capabilities.isRemote ? 30000 : 3000;
    const timer = setInterval(() => { if (!document.hidden && !pending.current) void refresh(); }, intervalMs);
    return () => {
      unsubscribe();
      document.removeEventListener("visibilitychange", onVisibility);
      if (debounce) clearTimeout(debounce);
      clearInterval(timer);
      sequence.current += 1;
    };
  }, [refresh]);

  return { ...selection, snapshot, agents, projectRead, taskRead, readError, select, refresh };
}
