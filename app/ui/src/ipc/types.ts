/**
 * Desktop IPC data contracts shared by the React renderer.
 * Command names and serialized shapes follow the Tauri handlers in `app/src`.
 */

export type Id = string;
export type ProjectStatus = "todo" | "in_progress" | "waiting" | "delivered" | "canceled";
export type WorkerState = "pending" | "launching" | "running" | "done" | "empty" | "failed" | "canceled" | "lost" | "unconfirmed";
export interface Need { reason: string; bot?: Id; seq?: number; text?: string; task?: Id }
export interface WorkerCounts {
  active: number; settled: number;
  /** Per-phase active counts; absent on snapshots older than the projection. */
  pending?: number; launching?: number; running?: number;
}
export interface ProjectCounts { needsYou: number; activeWorkers: number; todo: number; inProgress: number; waiting: number; delivered: number; canceled: number }

export interface TaskSummary {
  id: Id;
  number: number;
  projectId: Id;
  title: string;
  description: string;
  status: ProjectStatus;
  statusNote: string | null;
  workspace?: string | null;
  workspaceDir?: string;
  workspaceBranch?: string | null;
  tags: string[];
  assignees: Id[];
  openAsks: OpenAsk[];
  created: string;
  updated: string;
  filesDir: string;
  joinRecipe: string;
  workers: WorkerCounts;
  latestActivity: LatestActivity | null;
  needsYou: Need[];
}

export interface ProjectSummary {
  id: Id;
  number: number;
  title: string;
  description?: string;
  bots: Id[];
  created: string;
  projectDir: string;
  filesDir: string;
  needsYou: Need[];
  joinRecipe: string;
  counts: ProjectCounts;
  tasks: TaskSummary[];
}
export type LivePanelState = string | { state?: string; status?: string } | null;

export interface BotThreadSummary {
  id: Id; title: string; kind: "main" | "side"; live: boolean;
  status: LivePanelState; activity?: string | null; unread: number;
  attention: string; openAskCount: number; recordCount?: number; created?: string;
}

export interface BotSummary {
  id: Id;
  name: string;
  command: string[];
  directProjectId: Id;
  threads?: BotThreadSummary[];
  home: string;
  purpose: string;
  projects?: number;
  openAskCount: number;
  openAsks?: OpenAsk[];
  unread: number;
  attention: string;
  status: LivePanelState;
  activity?: string | null;
  lastActivityAt?: string | null;
  activeCount: number;
}
export interface RunningWakeSummary {
  projectId: Id;
  projectTitle: string;
  botId: Id | null;
  taskId: Id | null;
  seq: number;
  occurrence: number;
  name: string;
  text: string;
  startedMs: number;
  kind: "worker" | "command";
}

export type ThemeName = "celadon";
export interface ThemeConfig {
  appearance: "system" | "light" | "dark";
  theme: ThemeName;
  dark?: Record<string, string>;
  light?: Record<string, string>;
  error?: string;
}

export interface WorkspaceSnapshot {
  initialized: boolean;
  home: string;
  serviceError: string | null;
  workspaceTags: string[];
  theme?: ThemeConfig;
  workerPolicy: WorkerPolicy;
  bots: BotSummary[];
  projects: ProjectSummary[];
  runningWakes?: RunningWakeSummary[];
}

export type AskOption = string | { label: string; description?: string; recommended?: boolean };
export type AskQuestion = { question: string; options?: AskOption[] };
export type PolicyRequestPatch = { defaultAgent?: string; allow?: string[]; deny?: string[]; models?: Record<string, string | null> };
export type OpenAsk = { seq: number; author: Id; text: string; options?: AskOption[]; questions?: AskQuestion[]; policy_request?: PolicyRequestPatch };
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
  scope_id: Id;
  seq: number;
  author: Id;
  at: string;
  content: RecordContent;
}
export type RecordContent = string | {
  text?: string;
  type?: string;
  mentions?: string[];
  ask?: { options?: AskOption[]; questions?: AskQuestion[] };
  policy_request?: PolicyRequestPatch;
  wake?: Record<string, unknown>;
  [key: string]: unknown;
};

export type QueueScopeType = "project" | "task";
export interface QueuedMessageContent { text?: string; reply_to?: number; attachments?: AttachmentRef[]; mentions?: string[]; [key: string]: unknown }
export interface QueuedMessageDto {
  id: Id; scopeType: QueueScopeType; scopeId: Id; author: Id; targetBots: Id[];
  content: QueuedMessageContent; position: number; paused: boolean; created: string; updated: string;
}

export interface ProjectDetail extends ProjectSummary {
  botSessions: BotSession[];
  queuedMessages?: QueuedMessageDto[];
  openWakes?: ProjectWake[];
  openAsks?: OpenAsk[];
}
export interface ProjectWake {
  seq: number;
  author?: string;
  text?: string;
  life?: "wait" | "routine";
  task?: Id | null;
  to?: Id[];
  schedule?: { kind: string; cron?: string; tz?: string; seconds?: number; at?: string } | null;
  run?: { command: string[]; cwd?: string | null; timeout_secs?: number | null } | null;
  when?: "success" | "failure" | null;
  once?: boolean;
  until?: string | null;
  worker?: { command?: string[]; cwd?: string | null; prompt?: string; notify?: string } | null;
  paused?: boolean;
  dormant?: boolean;
  nextRun?: string | null;
  running?: { occurrence: number; name: string; startedMs: number } | null;
  lastCheck?: { at: string; exitCode?: number | null } | null;
  lastOutcome?: { ending?: string; at?: string; text?: string; tail?: string } | null;
  occurrences?: number;
}
export interface BotSession {
  bot: Id;
  panel: string | null;
  live: boolean;
  status: LivePanelState;
  activity?: string | null;
  activityTrail?: string[] | null;
  attention: string;
  unread: number;
  /** Mail that arrived after the last doorbell: sent, not yet delivered to the Bot. */
  queued?: boolean;
}
export interface TaskDetail extends Omit<TaskSummary, "workers" | "projectId"> {
  projectId?: Id;
  project_id: Id;
  status_note?: string;
  waiting_wake_seq?: number | null;
  waitingWake?: ProjectWake | null;
  botSessions?: BotSession[];
  queuedMessages?: QueuedMessageDto[];
  files: string[];
  workers?: WorkerDto[];
}
// Serialized verbatim from core Worker (snake_case) by worker_list, which injects
// only panelStatus/panelActivity. The prompt text lives on the worker_spawn
// Task Record at prompt_seq; Worker itself carries no prompt field.
export interface WorkerDto {
  id: Id;
  task_id: Id;
  caller_project_id: Id | null;
  caller_task_id?: Id | null;
  caller_bot_id: Id | null;
  command: string[];
  cwd: string;
  panel: string;
  hc_address: string | null;
  baseline_turn: number | null;
  state: WorkerState;
  stop_requested: boolean;
  prompt_seq: number;
  result_seq: number | null;
  diagnostic_tail: string | null;
  exit_code: number | null;
  signal: number | null;
  error: string;
  created: string;
  started_ms: number | null;
  finished_ms: number | null;
  cleaned_up: boolean;
  panelStatus?: string | null;
  panelActivity?: string | null;
  panelActivityTrail?: string[] | null;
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
  baseCommand: string[];
  command: string[];
}
export interface AgentList { agents: AgentDto[] }
export interface WorkerPolicy {
  defaultAgent: string;
  priority: string[];
  allowCustomCommand: boolean;
  worktreePrompt?: boolean;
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
export interface AttachmentRef { file: string; name: string; mime: string; size: number; sha256: string }
export interface FileEntry { path: string; readonly: boolean }
export interface ScopedFiles { botId?: Id; projectId?: Id; taskId?: Id; files: FileEntry[] }
export interface FileContent { path: string; readonly: boolean; content: string }
export type FilePreview =
  | { kind: "text"; file: string; text: string }
  | { kind: "html"; file: string; html: string }
  | { kind: "image" | "video" | "download"; file: string; mime: string; dataUrl: string }
  | { kind: "unsupported"; file: string; size?: number; reason?: string };

export interface PanelTarget {
  project?: Id;
  task?: Id;
  bot?: Id;
  worker?: Id;
  wake?: { project?: Id; bot?: Id; seq: number; occurrence: number };
}

export interface ChannelRef<T> { onmessage: ((message: T) => void) | null }

export interface RuntimeStatus {
  running?: boolean;
  stopping?: boolean;
  workspace?: { root?: string; error?: string } | null;
  service?: { running?: boolean; workspace?: { root?: string } | null };
  hc?: { reachable?: boolean; socket?: string; error?: string; sessions_error?: string; status?: { version?: string; uptime_ms?: number; live?: number; finished?: number }; sessions?: RuntimeSession[] };
  last_error?: string | null;
}

export interface RuntimeSession { address: string; name: string; kind: "service" | "bot" | "worker" | "orphan" | "external"; detail: string }
