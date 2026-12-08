// Workspace read coordination in the desktop Outside layer.
// Fetches the selected Project and Task records through the typed Tauri boundary.
import { transport } from "../ipc/transport";
import type { ProjectDetail, RecordDto, TaskDetail, WorkerDto } from "../ipc/types";

export interface ProjectRead {
  id: string;
  detail: ProjectDetail;
  records: RecordDto[];
}

export interface TaskRead {
  id: string;
  detail: TaskDetail;
  records: RecordDto[];
  workers: WorkerDto[];
}

async function readProject(id: string): Promise<ProjectRead> {
  const [detail, { records }] = await Promise.all([
    transport.projectDetail({ project: id }),
    transport.projectRecords({ project: id, after: 0 }),
  ]);
  return { id, detail, records };
}

async function readTask(id: string): Promise<TaskRead> {
  const [detail, { records }, { workers }] = await Promise.all([
    transport.taskDetail({ task: id }),
    transport.taskRecords({ task: id, after: 0 }),
    transport.workerList({ task: id }),
  ]);
  return { id, detail, records, workers };
}

export function readWorkspaceSelection(projectId: string | null | undefined, taskId: string | null) {
  return Promise.all([projectId ? readProject(projectId) : null, taskId ? readTask(taskId) : null]);
}
