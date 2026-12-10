/**
 * Tauri transport adapter for the renderer's typed command boundary.
 * Native and browser harness globals share this same invoke/channel surface.
 */

import type { PanelTarget, TerminalEvent } from "./types";
import type { CommandArgs, CommandResult } from "./commands";

export interface Channel<T> {
  onmessage: ((message: T) => void) | null;
}

interface TauriInternals {
  invoke?: (command: string, args?: Record<string, unknown>) => Promise<unknown>;
  transformCallback?: (callback: (value: unknown) => void) => number;
}
interface TauriChannelConstructor {
  new <T = unknown>(): Channel<T>;
}
declare global {
  interface Window {
    __TAURI_INTERNALS__?: TauriInternals;
    __TAURI__?: { core?: { Channel?: TauriChannelConstructor } };
  }
}

type Args<K extends keyof CommandArgs> = CommandArgs[K];
type Result<K extends keyof CommandArgs> = CommandResult[K];

/** Invoke one registered Rust command using its exact camelCase IPC arguments. */
export function invoke<K extends keyof CommandArgs>(
  command: K,
  ...args: Args<K> extends undefined ? [] : [args: Args<K>]
): Promise<Result<K>> {
  const runtime = window.__TAURI_INTERNALS__;
  if (typeof runtime?.invoke !== "function") {
    throw new Error("Tearoom Tauri IPC runtime is unavailable");
  }
  const payload = args[0] as Record<string, unknown> | undefined;
  return runtime.invoke(command, payload) as Promise<Result<K>>;
}

/** Create a channel backed by Tauri's Channel or the browser harness callback bridge. */
export function createChannel<T>(onMessage?: (message: T) => void): Channel<T> | string {
  const NativeChannel = window.__TAURI__?.core?.Channel;
  if (typeof NativeChannel === "function") {
    const channel = new NativeChannel<T>();
    channel.onmessage = (message) => onMessage?.(message);
    return channel;
  }
  const runtime = window.__TAURI_INTERNALS__;
  if (typeof runtime?.transformCallback === "function") {
    const id = runtime.transformCallback((raw) => {
      if (!raw || typeof raw !== "object") {
        if (raw !== undefined) onMessage?.(raw as T);
        return;
      }
      if ("end" in raw) return;
      const message = "message" in raw ? raw.message : raw;
      if (message !== undefined) onMessage?.(message as T);
    });
    return `__CHANNEL__:${id}`;
  }
  return { onmessage: onMessage ?? null };
}

export const transport = {
  snapshot: () => invoke("workspace_snapshot"),
  agents: () => invoke("available_agents"),
  agentProbe: (args: Args<"agent_probe">) => invoke("agent_probe", args),
  hcTemplateSave: (args: Args<"hc_template_save">) => invoke("hc_template_save", args),
  botCreate: (args: Args<"bot_create">) => invoke("bot_create", args),
  botUpdate: (args: Args<"bot_update">) => invoke("bot_update", args),
  botDelete: (args: Args<"bot_delete">) => invoke("bot_delete", args),
  botFiles: (args: Args<"bot_files_list">) => invoke("bot_files_list", args),
  botRead: (args: Args<"bot_file_read">) => invoke("bot_file_read", args),
  botWrite: (args: Args<"bot_file_write">) => invoke("bot_file_write", args),
  projectCreate: (args: Args<"project_create">) => invoke("project_create", args),
  projectUpdate: (args: Args<"project_update">) => invoke("project_update", args),
  projectDelete: (args: Args<"project_delete">) => invoke("project_delete", args),
  projectRestart: (args: Args<"project_restart">) => invoke("project_restart", args),
  projectNewSession: (args: Args<"project_new_session">) => invoke("project_new_session", args),
  projectDetail: (args: Args<"project_detail">) => invoke("project_detail", args),
  projectRecords: (args: Args<"project_records">) => invoke("project_records", args),
  projectSend: (args: Args<"project_send">) => invoke("project_send", args),
  taskCreate: (args: Args<"task_create">) => invoke("task_create", args),
  taskUpdate: (args: Args<"task_update">) => invoke("task_update", args),
  taskStatus: (args: Args<"task_status">) => invoke("task_status", args),
  taskNote: (args: Args<"task_note">) => invoke("task_note", args),
  taskDelete: (args: Args<"task_delete">) => invoke("task_delete", args),
  taskDetail: (args: Args<"task_detail">) => invoke("task_detail", args),
  taskRecords: (args: Args<"task_records">) => invoke("task_records", args),
  taskBotRestart: (args: Args<"task_bot_restart">) => invoke("task_bot_restart", args),
  taskBotNewSession: (args: Args<"task_bot_new_session">) => invoke("task_bot_new_session", args),
  workerList: (args: Args<"worker_list">) => invoke("worker_list", args),
  workerSpawn: (args: Args<"worker_spawn">) => invoke("worker_spawn", args),
  workerPolicyUpdate: (args: Args<"worker_policy_update">) => invoke("worker_policy_update", args),
  workerStop: (args: Args<"worker_stop">) => invoke("worker_stop", args),
  projectFilesOpen: (args: Args<"project_files_open">) => invoke("project_files_open", args),
  taskFilesOpen: (args: Args<"task_files_open">) => invoke("task_files_open", args),
  projectAttachmentUpload: (args: Args<"project_attachment_upload">) => invoke("project_attachment_upload", args),
  taskAttachmentUpload: (args: Args<"task_attachment_upload">) => invoke("task_attachment_upload", args),
  projectFilePreview: (args: Args<"project_file_preview">) => invoke("project_file_preview", args),
  taskPreview: (args: Args<"task_file_preview">) => invoke("task_file_preview", args),
  panelInfo: (args: PanelTarget & { includeContext?: boolean }) => invoke("panel_info", args),
  attachPanel: (args: PanelTarget & { cols: number; rows: number; on: Channel<TerminalEvent> | string }) => invoke("attach_panel", args),
  terminalWrite: (args: Args<"terminal_write">) => invoke("terminal_write", args),
  terminalResize: (args: Args<"terminal_resize">) => invoke("terminal_resize", args),
  detachPanel: (args: Args<"detach_panel">) => invoke("detach_panel", args),
  resetKnock: (args: Args<"reset_knock">) => invoke("reset_knock", args),
  runtimeStatus: () => invoke("runtime_status"),
  serviceRestart: () => invoke("service_restart"),
  hcRestart: (args: Args<"hc_restart">) => invoke("hc_restart", args),
  wakeCreate: (args: Args<"wake_create">) => invoke("wake_create", args),
  wakeShow: (args: Args<"wake_show">) => invoke("wake_show", args),
  wakePause: (args: Args<"wake_pause">) => invoke("wake_pause", args),
  wakeResume: (args: Args<"wake_resume">) => invoke("wake_resume", args),
  wakeTrigger: (args: Args<"wake_trigger">) => invoke("wake_trigger", args),
  wakeCancel: (args: Args<"wake_cancel">) => invoke("wake_cancel", args),
};

export const idempotency = (prefix: string): string =>
  `${prefix}-${Date.now()}-${Math.random().toString(16).slice(2)}`;
