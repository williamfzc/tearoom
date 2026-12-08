/**
 * Desktop IPC data contracts shared by the React renderer.
 * Command names and serialized shapes follow the Tauri handlers in `app/src`.
 */

export type Id = string;
export type ProjectStatus = "todo" | "in_progress" | "waiting" | "delivered" | "canceled";
export type WorkerState = "pending" | "launching" | "running" | "done" | "empty" | "failed" | "canceled" | "lost" | "unconfirmed";

export interface Need {
  reason: string;
  bot?: Id;
  seq?: number;
  text?: string;
  task?: Id;
}

export interface WorkerCounts { active: number; settled: number }
export interface ProjectCounts {
  needsYou: number;
  activeWorkers: number;
  todo: number;
  inProgress: number;
  waiting: number;
  delivered: number;
  canceled: number;
}

export interface TaskSummary {
  id: Id;
  number: number;
  projectId: Id;
  title: string;
  description: string;
  status: ProjectStatus;
  statusNote: string | null;
  tags: string[];
  assignees: Id[];
  openAsks: OpenAsk[];
  created: string;
  updated: string;
  filesDir: string;
  joinRecipe: string[];
  workers: WorkerCounts;
  latestActivity: LatestActivity | null;
  needsYou: Need[];
}

export interface ProjectSummary {
  id: Id;
  number: number;
  title: string;
  bots: Id[];
  created: string;
  filesDir: string;
  needsYou: Need[];
  joinRecipe: string[];
  counts: ProjectCounts;
  tasks: TaskSummary[];
}

export interface BotSummary {
  id: Id;
  name: string;
  command: string[];
  directProjectId: Id;
  home: string;
  purpose: string;
  projects?: number;
  openAskCount: number;
  unread: number;
  attention: string;
  status: PanelStatus | null;
  activity?: string | null;
  activeCount: number;
}

export interface WorkspaceSnapshot {
  initialized: boolean;
  home: string;
  serviceError: string | null;
  workspaceTags: string[];
  workerPolicy: WorkerPolicy;
  bots: BotSummary[];
  projects: ProjectSummary[];
}

export interface OpenAsk { seq: number; author: Id; text: string; options: string[] }
export interface LatestActivity {
  kind: string;
  agent?: string;
  author?: Id;
  text: string;
  at?: string;
  startedMs?: number;
  state?: WorkerState;
}

export interface RecordDto {
  scope: Id;
  seq: number;
  author: Id;
  at: string;
  content: RecordContent;
}
export type RecordContent = string | {
  text?: string;
  type?: string;
  mentions?: string[];
  ask?: { options: string[] };
  wake?: Record<string, unknown>;
  [key: string]: unknown;
};

export interface ProjectDetail extends ProjectSummary {
  botSessions: BotSession[];
}
export interface BotSession {
  id: Id;
  bot: Id;
  name: string;
  panel: string;
  live: boolean;
  status: PanelStatus | null;
  attention: string;
  unread: number;
  observed: boolean;
}
export interface TaskDetail extends Omit<TaskSummary, "workers" | "projectId"> {
  projectId?: Id;
  project_id: Id;
  status_note?: string;
  waiting_wake_seq?: number | null;
  files: string[];
  workers?: WorkerDto[];
}
export interface WorkerDto {
  id: Id;
  taskId: Id;
  state: WorkerState;
  command: string[];
  prompt: string;
  panel: string;
  callerBotId: Id | null;
  startedMs: number | null;
  finishedMs: number | null;
  exitCode: number | null;
  signal: string | null;
  diagnosticTail: string | null;
  resultSeq: number | null;
  panelStatus?: string | null;
  panelActivity?: string | null;
}

export interface AgentDto {
  id: Id;
  name: string;
  kind: string;
  installed: boolean;
  configured: boolean;
  readiness?: string;
  hasTemplate?: boolean;
  templateName?: string;
  description?: string;
  detectedModel: string | null;
  models: string[];
  baseCommand: string[];
  command: string[];
}
export interface AgentList { agents: AgentDto[] }
export interface WorkerPolicy {
  defaultAgent: string;
  allowCustomCommand: boolean;
  agents: Record<string, { allowed: boolean; model: string | null }>;
}

export interface PanelStatus {
  panel: string;
  live: boolean;
  status: string;
  activity?: string;
  reason?: string;
  progress?: string;
  command?: string[];
  attention?: string;
  directory?: string;
  address?: string;
}
export interface TerminalEvent { t: "data" | "close"; d?: string; reason?: string }
export interface Attachment { name: string; mime: string; data: string }
export interface FileEntry { path: string; readonly: boolean }
export interface ScopedFiles { botId?: Id; projectId?: Id; taskId?: Id; files: FileEntry[] }
export interface FileContent { path: string; readonly: boolean; content: string }
export interface FilePreview { name?: string; mime?: string; data?: string; content?: string; path?: string }

export interface CommandArgs {
  workspace_snapshot: undefined;
  available_agents: undefined;
  agent_probe: { command: string[]; timeoutSecs?: number };
  hc_template_save: { name: string; command: string; description?: string; readyQuiet: boolean };
  bot_create: { name: string; command: string[]; soul?: string | null };
  bot_update: { bot: Id; name?: string; command?: string[]; soul?: string };
  bot_delete: { bot: Id; confirm?: boolean };
  bot_files_list: { bot: Id };
  bot_file_read: { bot: Id; path: string };
  bot_file_write: { bot: Id; path: string; content: string };
  project_create: { title: string; bots?: Id[] };
  project_update: { project: Id; title?: string; addBots?: Id[]; removeBots?: Id[] };
  project_delete: { project: Id; confirm: boolean };
  project_restart: { project: Id; bot: Id; confirm?: boolean; newSession?: boolean };
  project_new_session: { project: Id; bot: Id; confirm?: boolean };
  project_detail: { project: Id };
  project_records: { project: Id; after?: number; tail?: number };
  project_send: { project: Id; text?: string; to?: Id[]; quiet?: boolean; replyTo?: number; cancel?: boolean; idempotencyKey?: string; json?: string; attachments?: Attachment[] };
  task_create: { project: Id; title: string; description?: string; tags?: string[]; assignBots?: Id[]; handoff?: boolean };
  task_update: { task: Id; title?: string; description?: string; addTags?: string[]; removeTags?: string[]; assignBots?: Id[]; unassignBots?: Id[]; handoff?: boolean };
  task_status: { task: Id; set: ProjectStatus; text: string; idempotencyKey?: string };
  task_note: { task: Id; text: string; to?: Id[]; askOptions?: string[]; replyTo?: number; quiet?: boolean; idempotencyKey?: string; attachments?: Attachment[] };
  task_delete: { task: Id; confirm: boolean };
  task_detail: { task: Id };
  task_records: { task: Id; after?: number; tail?: number };
  worker_list: { task?: Id; state?: string };
  worker_spawn: { task: Id; agent?: string; command?: string[]; prompt: string; cwd?: string; idempotencyKey?: string };
  worker_policy_update: { policy: WorkerPolicy };
  worker_stop: { worker: Id; reason?: string };
  project_files_open: { project: Id };
  task_files_open: { task: Id };
  project_attachment_upload: { project: Id; name: string; mime: string; data: string };
  task_attachment_upload: { task: Id; name: string; mime: string; data: string };
  project_file_preview: { project: Id; file: string; mime?: string };
  task_file_preview: { task: Id; file: string; mime?: string };
  panel_info: PanelTarget & { includeContext?: boolean };
  attach_panel: PanelTarget & { cols: number; rows: number; on: ChannelRef<TerminalEvent> | string };
  terminal_write: { session: number; data: string };
  terminal_resize: { session: number; cols: number; rows: number };
  detach_panel: { session: number };
  reset_knock: { project: Id; bot: Id };
  runtime_status: undefined;
  service_restart: undefined;
  hc_restart: { confirm: boolean };
  wake_pause: { project: Id; wakeSeq: number };
  wake_resume: { project: Id; wakeSeq: number };
  wake_trigger: { project: Id; wakeSeq: number };
  wake_cancel: { project: Id; wakeSeq: number; idempotencyKey?: string };
}

export interface PanelTarget {
  project?: Id;
  bot?: Id;
  worker?: Id;
  wake?: { project?: Id; bot?: Id; seq: number; occurrence: number };
}

export interface ChannelRef<T> { onmessage: ((message: T) => void) | null }

export interface CommandResult {
  workspace_snapshot: WorkspaceSnapshot;
  available_agents: AgentList;
  project_detail: ProjectDetail;
  project_records: { records: RecordDto[] };
  task_detail: TaskDetail;
  task_records: { records: RecordDto[] };
  worker_list: { workers: WorkerDto[] };
  worker_policy_update: { policy: WorkerPolicy };
  panel_info: PanelStatus;
  attach_panel: { session: number; panel: string };
  terminal_write: void;
  terminal_resize: void;
  detach_panel: void;
  project_files_open: void;
  task_files_open: void;
  bot_files_list: ScopedFiles;
  bot_file_read: FileContent;
  project_file_preview: FilePreview;
  task_file_preview: FilePreview;
  [command: string]: unknown;
}
