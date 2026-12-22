/**
 * Pure MCP helper utilities: concurrency limiter for `callServerTool` and target resolution.
 * Kept DOM-free and SDK-free so Node tests exercise it directly.
 */
export interface McpTarget {
  project?: string | null;
  task?: string | null;
  filter?: string | null;
}

export interface TargetProjectRef {
  id: string;
  number?: number;
  title?: string;
  tasks: Array<{ id: string; number?: number }>;
}

export interface ResolvedMcpTarget {
  projectId: string | null;
  taskId: string | null;
  needsOnly: boolean;
}

export type ConcurrencyLimiter = <T>(work: () => Promise<T>) => Promise<T>;

/** Bounds simultaneous in-flight MCP tool calls (e.g. 8 under Antigravity's 24 cap). */
export function createConcurrencyLimiter(maxConcurrent = 8): ConcurrencyLimiter {
  const limit = Math.max(1, Math.floor(maxConcurrent));
  let active = 0;
  const queue: Array<() => void> = [];

  const next = () => {
    if (active >= limit) return;
    const start = queue.shift();
    if (start) start();
  };

  return <T>(work: () => Promise<T>): Promise<T> =>
    new Promise<T>((resolve, reject) => {
      const run = () => {
        active += 1;
        Promise.resolve()
          .then(work)
          .then(resolve, reject)
          .finally(() => {
            active -= 1;
            next();
          });
      };
      if (active < limit) run();
      else queue.push(run);
    });
}

function parseNumberRef(raw: string): number | null {
  const match = /^#?(\d+)$/.exec(raw.trim());
  return match ? Number(match[1]) : null;
}

/** Resolves an `open_board` target (`id` or `#number`) against the current workspace projects. */
export function resolveMcpTarget(
  target: McpTarget | null | undefined,
  projects: TargetProjectRef[],
): ResolvedMcpTarget {
  if (!target) return { projectId: null, taskId: null, needsOnly: false };
  const filter = (target.filter || "").trim().toLowerCase();
  const needsOnly = filter === "needs_you" || filter === "needs-you" || filter === "needs";
  const rawTask = (target.task || "").trim();
  const rawProject = (target.project || "").trim();

  if (rawTask) {
    const num = parseNumberRef(rawTask);
    for (const project of projects) {
      const hit = project.tasks.find(
        (task) => task.id === rawTask || (num !== null && task.number === num),
      );
      if (hit) {
        return { projectId: project.id, taskId: hit.id, needsOnly };
      }
    }
  }

  if (rawProject) {
    const num = parseNumberRef(rawProject);
    const hit = projects.find(
      (project) =>
        project.id === rawProject ||
        (num !== null && project.number === num) ||
        (project.title && project.title.toLowerCase() === rawProject.toLowerCase()),
    );
    if (hit) {
      return { projectId: hit.id, taskId: null, needsOnly };
    }
  }

  return { projectId: null, taskId: null, needsOnly };
}

/** Extracts normalized `McpTarget` fields from tool input or structured result. */
export function parseMcpTarget(raw: unknown): McpTarget | null {
  if (!raw || typeof raw !== "object") return null;
  const obj = raw as Record<string, unknown>;
  const source =
    obj.initialTarget && typeof obj.initialTarget === "object"
      ? (obj.initialTarget as Record<string, unknown>)
      : obj;
  const project = typeof source.project === "string" && source.project.trim() ? source.project.trim() : null;
  const task = typeof source.task === "string" && source.task.trim() ? source.task.trim() : null;
  const filter = typeof source.filter === "string" && source.filter.trim() ? source.filter.trim() : null;
  if (!project && !task && !filter) return null;
  return { project, task, filter };
}
