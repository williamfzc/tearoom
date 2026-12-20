// Desktop invocation contracts in the renderer IPC boundary.
// Command arguments use Tauri's camelCase keys and responses follow their Rust serializers.
import type {
  AgentList, AttachmentRef, ChannelRef, FileContent, FilePreview, Id, PanelStatus, PanelTarget,
  ProjectDetail, ProjectStatus, ProjectWake, QueuedMessageDto, QueueScopeType, RecordDto, RuntimeStatus,
  ScopedFiles, TaskDetail, TerminalEvent, ThemeConfig, WorkerDto, WorkerPolicy, WorkspaceSnapshot,
} from "./types";

export interface LinkPreview {
  url: string;
  finalUrl?: string;
  domain: string;
  title?: string | null;
  description?: string | null;
  siteName?: string | null;
  ok: boolean;
  nonHtml?: boolean;
  error?: string;
}

export interface CommandArgs {
  workspace_snapshot: undefined;
  theme_update: { appearance?: string; theme?: string };
  available_agents: undefined;
  agent_probe: { command: string[]; timeoutSecs?: number; cwd?: string };
  hc_template_save: { name: string; command: string; description?: string; readyQuiet: boolean };
  bot_create: { name: string; command: string[]; soul?: string | null };
  bot_update: { bot: Id; name?: string; command?: string[]; soul?: string };
  bot_delete: { bot: Id; confirm?: boolean };
  bot_thread_create: { bot: Id; title?: string };
  bot_thread_close: { project: Id; confirm: boolean };
  bot_files_list: { bot: Id };
  bot_file_read: { bot: Id; path: string };
  bot_file_write: { bot: Id; path: string; content: string };
  project_create: { title: string; description?: string | null; bots?: Id[] | null };
  project_update: { project: Id; title?: string | null; description?: string | null; addBots?: Id[] | null; removeBots?: Id[] | null };
  project_delete: { project: Id; confirm: boolean };
  project_restart: { project: Id; bot: Id; confirm?: boolean; newSession?: boolean; stop?: boolean };
  project_new_session: { project: Id; bot: Id; confirm?: boolean };
  project_compact: { project: Id; bot: Id; text?: string };
  project_detail: { project: Id };
  project_records: { project: Id; after?: number; tail?: number };
  project_send: { project: Id; text?: string; to?: Id[]; quiet?: boolean; replyTo?: number; cancel?: boolean; idempotencyKey?: string; json?: string; attachments?: AttachmentRef[]; followUp?: boolean };
  task_create: { project: Id; title: string; description?: string; workspace?: string; tags?: string[]; assignBots?: Id[]; handoff?: boolean };
  task_update: { task: Id; title?: string; description?: string; workspace?: string; addTags?: string[]; removeTags?: string[]; assignBots?: Id[]; unassignBots?: Id[]; handoff?: boolean };
  task_status: { task: Id; set: ProjectStatus | "reopened"; text: string; idempotencyKey?: string };
  task_note: { task: Id; text: string; to?: Id[]; askOptions?: string[]; replyTo?: number; quiet?: boolean; askAction?: "skip"; idempotencyKey?: string; attachments?: AttachmentRef[]; followUp?: boolean };
  task_delete: { task: Id; confirm: boolean };
  task_detail: { task: Id };
  task_records: { task: Id; after?: number; tail?: number };
  task_bot_restart: { task: Id; bot: Id; confirm?: boolean; newSession?: boolean };
  task_bot_new_session: { task: Id; bot: Id; confirm?: boolean };
  worker_list: { task?: Id; state?: string };
  worker_spawn: { task: Id; agent?: string; command?: string[]; prompt: string; cwd?: string; idempotencyKey?: string };
  worker_policy_update: { policy: WorkerPolicy };
  worker_stop: { worker: Id; reason?: string };
  project_files_open: { project: Id };
  task_files_open: { task: Id };
  task_workspace_open: { task: Id };
  project_attachment_upload: { project: Id; name: string; mime: string; data: string };
  task_attachment_upload: { task: Id; name: string; mime: string; data: string };
  project_file_preview: { project: Id; file: string; mime?: string };
  task_file_preview: { task: Id; file: string; mime?: string };
  link_preview: { url: string };
  panel_info: PanelTarget & { includeContext?: boolean };
  attach_panel: PanelTarget & { cols: number; rows: number; on: ChannelRef<TerminalEvent> | string };
  terminal_write: { session: number; data: string };
  terminal_resize: { session: number; cols: number; rows: number };
  detach_panel: { session: number };
  reset_knock: { project: Id; bot: Id };
  runtime_status: undefined;
  runtime_cleanup_orphan: { address: string };
  runtime_cleanup_finished: undefined;
  service_restart: undefined;
  hc_restart: { confirm: boolean };
  remote_status: undefined;
  remote_start: { origin?: string };
  remote_cancel: undefined;
  remote_revoke: { deviceId: string };
  remote_stop: undefined;
  host_list: undefined;
  host_pair: { invite: string; label?: string };
  host_check: { workspaceId: string };
  host_remove: { workspaceId: string };
  host_rpc: { workspaceId: string; command: string; args?: Record<string, unknown> };
  host_attach_panel: PanelTarget & { workspaceId: string; cols: number; rows: number; on: ChannelRef<TerminalEvent> | string };
  host_terminal_write: { session: number; data: string };
  host_terminal_resize: { session: number; cols: number; rows: number };
  host_detach_panel: { session: number };
  wake_create: {
    project: Id; text: string; task?: Id; to?: Id[];
    cron?: string; tz?: string; every?: number; inSecs?: number; at?: string; until?: string;
    run?: string[]; runCwd?: string; when?: "success" | "failure"; once?: boolean; timeoutSecs?: number;
    workerAgent?: string; workerModel?: string; workerPrompt?: string; workerCwd?: string;
    notify?: "always" | "on_failure" | "never"; idempotencyKey?: string;
  };
  wake_show: { project: Id; wakeSeq: number };
  wake_pause: { project: Id; wakeSeq: number };
  wake_resume: { project: Id; wakeSeq: number };
  wake_trigger: { project: Id; wakeSeq: number };
  wake_cancel: { project: Id; wakeSeq: number; idempotencyKey?: string };
  queue_enqueue: { scopeType: QueueScopeType; scopeId: Id; text: string; to?: Id[]; replyTo?: number; attachments?: AttachmentRef[] };
  queue_update: { scopeType: QueueScopeType; id: Id; text?: string; to?: Id[]; replyTo?: number; clearReplyTo?: boolean; attachments?: AttachmentRef[]; clearAttachments?: boolean };
  queue_cancel: { scopeType: QueueScopeType; id: Id };
  queue_send_now: { scopeType: QueueScopeType; id: Id };
  queue_steer_all: { scopeType: QueueScopeType; scopeId: Id };
  queue_interrupt_and_send: { scopeType: QueueScopeType; scopeId: Id; id?: Id };
  queue_resume: { scopeType: QueueScopeType; scopeId: Id; bot?: Id };
}

export interface CommandResult {
  workspace_snapshot: WorkspaceSnapshot;
  theme_update: ThemeConfig;
  available_agents: AgentList;
  agent_probe: { botReady?: boolean; cwd?: string; observedState?: string | null; exited?: boolean; exitCode?: number | null; output?: string | null; recommendation?: string };
  bot_create: { id: Id };
  bot_thread_create: { id: Id; title: string; side_bot_id?: Id };
  bot_thread_close: { id: Id; bot: Id; closed: boolean; deleted: boolean };
  project_create: { id: Id };
  task_create: { id: Id };
  project_attachment_upload: AttachmentRef;
  task_attachment_upload: AttachmentRef;
  project_detail: ProjectDetail;
  project_records: { records: RecordDto[] };
  project_compact: { project: Id; bot: Id; panel: string; address: string; command: string; sent: boolean; started?: boolean | null };
  task_detail: TaskDetail;
  task_records: { records: RecordDto[] };
  task_bot_restart: { task: Id; bot: Id; panel: string; restarted?: boolean; new_session?: boolean; seq?: number; acknowledged?: number };
  task_bot_new_session: { task: Id; bot: Id; new_session: boolean; seq: number; acknowledged: number; panel: string };
  worker_list: { workers: WorkerDto[] };
  worker_policy_update: { policy: WorkerPolicy };
  runtime_status: RuntimeStatus;
  runtime_cleanup_orphan: { killed: string };
  runtime_cleanup_finished: { removed: number; errors: string[] };
  remote_status: { origin: string | null; connected: boolean; active: boolean; deviceCount: number; invitePending: boolean;
    devices: Array<{ id: string; label: string; pairedAt: number; expiresAt: number }> };
  remote_start: { url: string; qr: string; expiresIn: number };
  remote_cancel: void;
  remote_revoke: void;
  remote_stop: void;
  host_list: Array<{ workspaceId: string; label: string; origin: string; deviceId: string; pairedAt: string }>;
  host_pair: { workspaceId: string; label: string; origin: string; deviceId: string; pairedAt: string };
  host_check: { workspaceId: string; status: "online" | "offline" | "revoked" | "mismatch"; error?: string; observedWorkspaceId?: string };
  host_remove: void;
  host_rpc: unknown;
  host_attach_panel: { session: number };
  host_terminal_write: void;
  host_terminal_resize: void;
  host_detach_panel: void;
  panel_info: PanelStatus;
  attach_panel: { session: number; panel: string };
  terminal_write: void;
  terminal_resize: void;
  detach_panel: void;
  project_files_open: void;
  task_files_open: void;
  task_workspace_open: void;
  bot_files_list: ScopedFiles;
  bot_file_read: FileContent;
  project_file_preview: FilePreview;
  task_file_preview: FilePreview;
  link_preview: LinkPreview;
  wake_create: RecordDto;
  wake_show: ProjectWake;
  queue_enqueue: QueuedMessageDto;
  queue_update: QueuedMessageDto;
  queue_cancel: { id: Id; deleted?: boolean };
  queue_send_now: {
    id?: Id;
    staged?: QueuedMessageDto;
    record?: RecordDto;
    followUpDelivered?: number;
    followUpStatus?: "nudged" | "queued_for_pump" | "no_targets";
    followUpQueuedForPump?: number;
    followUpRejected?: number;
  };
  queue_steer_all: {
    ids?: Id[];
    records?: RecordDto[];
    followUpDelivered?: number;
    followUpStatus?: "nudged" | "queued_for_pump" | "no_targets";
    followUpQueuedForPump?: number;
    followUpRejected?: number;
  };
  queue_interrupt_and_send: {
    ids?: Id[];
    records?: RecordDto[];
    interrupted?: number;
    interruptOutcomes?: Array<{ bot: Id; outcome: string }>;
    queuedForPump?: number;
    deliveryStatus?: "interrupted_queued_for_pump" | "queued_for_pump" | "no_targets";
  };
  queue_resume: { resumed?: number };
  [command: string]: unknown;
}
