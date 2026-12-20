// Workspace read coordination in the desktop Outside layer.
// Fetches the selected Project and Task records through the typed Tauri boundary.
import { activeHostKey, type HostKey } from "../ipc/hosts";
import { transport } from "../ipc/transport";
import type { BotSummary, ProjectDetail, RecordDto, TaskDetail, WorkerDto } from "../ipc/types";

export interface ProjectRead {
  hostKey: HostKey;
  id: string;
  detail: ProjectDetail;
  records: RecordDto[];
}

export interface TaskRead {
  hostKey: HostKey;
  id: string;
  detail: TaskDetail;
  records: RecordDto[];
  workers: WorkerDto[];
}

async function readProject(hostKey: HostKey, id: string): Promise<ProjectRead> {
  const host = transport.forHost(hostKey);
  const [detail, { records }] = await Promise.all([
    host.projectDetail({ project: id }),
    host.projectRecords({ project: id, after: 0 }),
  ]);
  return { hostKey, id, detail, records };
}

async function readTask(hostKey: HostKey, id: string): Promise<TaskRead> {
  const host = transport.forHost(hostKey);
  const [detail, { records }, { workers }] = await Promise.all([
    host.taskDetail({ task: id }),
    host.taskRecords({ task: id, after: 0 }),
    host.workerList({ task: id }),
  ]);
  return { hostKey, id, detail, records, workers };
}

export function readWorkspaceSelection(
  projectId: string | null | undefined,
  taskId: string | null,
  hostKey: HostKey = activeHostKey(),
) {
  return Promise.all([
    projectId ? readProject(hostKey, projectId) : null,
    taskId ? readTask(hostKey, taskId) : null,
  ]);
}

/** A newer read of the same home supersedes both foreground and background reads. */
export function createHostReadVersions() {
  const reads = new Map<HostKey, symbol>();
  return {
    begin(key: HostKey) {
      const version = Symbol();
      reads.set(key, version);
      return () => reads.get(key) === version;
    },
    reset() { reads.clear(); },
  };
}

export function resolveBotThread(bot: BotSummary, preferred?: string | null): string {
  if (preferred && (preferred === bot.directProjectId || bot.threads?.some((t) => t.id === preferred))) return preferred;
  return bot.directProjectId;
}
