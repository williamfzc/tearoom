/**
 * Unified WorkspaceTransport selecting Tauri desktop IPC or browser HTTP/SSE/WS.
 * Preserves `invoke`, `createChannel`, and `idempotency` for Tauri and browser checks.
 */
import type { PanelTarget, TerminalEvent } from "./types";
import type { CommandArgs, CommandResult } from "./commands";
import { activeHostKey, getActiveHost, LOCAL_HOST_KEY, notifyHostRegistryChanged, notifyHostRemoved, setActiveHost, type HostKey } from "./hosts";
import {
  httpGetSession,
  httpLogout,
  httpOpenTerminal,
  httpRedeemInvite,
  httpRpc,
  httpSubscribeChanges,
  formatDisconnectMessage,
  HttpTransportError,
  onDisconnect,
  onUnauthorized,
  type DisconnectInfo,
  type SessionInfo,
  type TerminalHandle,
  type TerminalHandlers,
  type WorkspaceCapabilities,
} from "./httpTransport";

export type { DisconnectInfo, SessionInfo, TerminalHandle, TerminalHandlers, WorkspaceCapabilities };
export { formatDisconnectMessage, HttpTransportError, onDisconnect, onUnauthorized };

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

const isTauriRuntime = () =>
  typeof window !== "undefined" && typeof window.__TAURI_INTERNALS__?.invoke === "function";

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

function callOnHost<K extends keyof CommandArgs>(
  hostKey: HostKey,
  command: K,
  ...args: Args<K> extends undefined ? [] : [args: Args<K>]
): Promise<Result<K>> {
  if (isTauriRuntime()) {
    if (hostKey !== LOCAL_HOST_KEY) {
      return invoke("host_rpc", {
        workspaceId: hostKey,
        command: String(command),
        args: (args[0] ?? {}) as Record<string, unknown>,
      }) as Promise<Result<K>>;
    }
    return invoke(command, ...args);
  }
  return httpRpc(command, args[0] as Args<K>);
}

function call<K extends keyof CommandArgs>(
  command: K,
  ...args: Args<K> extends undefined ? [] : [args: Args<K>]
): Promise<Result<K>> {
  return callOnHost(activeHostKey(), command, ...args);
}

const encodeBytes = (data: string | Uint8Array) => {
  const bytes = typeof data === "string" ? new TextEncoder().encode(data) : data;
  return btoa(Array.from(bytes, (b) => String.fromCharCode(b)).join(""));
};
const decodeBase64 = (text: string) => Uint8Array.from(atob(text), (ch) => ch.charCodeAt(0));

async function tauriOpenTerminal(
  target: PanelTarget,
  cols: number,
  rows: number,
  handlers: TerminalHandlers,
  hostKey: HostKey = activeHostKey(),
): Promise<TerminalHandle> {
  let closed = false;
  let sessionId: number | null = null;
  const on = createChannel<TerminalEvent>((message) => {
    if (closed) return;
    if (message.t === "data" && message.d) handlers.onData(decodeBase64(message.d));
    if (message.t === "close") {
      closed = true;
      handlers.onClose(message.reason || "Detached");
    }
  });
  const isRemoteHost = hostKey !== LOCAL_HOST_KEY;
  const result = isRemoteHost
    ? await invoke("host_attach_panel", { workspaceId: hostKey, ...target, cols, rows, on })
    : await invoke("attach_panel", { ...target, cols, rows, on });
  const writeCmd = isRemoteHost ? "host_terminal_write" : "terminal_write";
  const resizeCmd = isRemoteHost ? "host_terminal_resize" : "terminal_resize";
  const detachCmd = isRemoteHost ? "host_detach_panel" : "detach_panel";
  if (closed) {
    await invoke(detachCmd, { session: result.session }).catch(() => undefined);
  } else {
    sessionId = result.session;
  }
  return {
    write(data) {
      if (closed || sessionId === null) return;
      invoke(writeCmd, { session: sessionId, data: encodeBytes(data) }).catch((error: unknown) => {
        if (!closed) handlers.onError?.(error instanceof Error ? error.message : String(error));
      });
    },
    resize(nextCols, nextRows) {
      if (closed || sessionId === null) return;
      invoke(resizeCmd, { session: sessionId, cols: nextCols, rows: nextRows }).catch(() => undefined);
    },
    focus() {},
    close() {
      if (closed) return;
      closed = true;
      const activeSession = sessionId;
      sessionId = null;
      if (activeSession !== null) void invoke(detachCmd, { session: activeSession }).catch(() => undefined);
    },
  };
}

export const transport = {
  get capabilities(): WorkspaceCapabilities {
    if (isTauriRuntime()) {
      const active = getActiveHost();
      if (active.kind === "remote") {
        return { openFiles: false, localRemoteControl: false, isRemote: false, host: active.origin };
      }
      return { openFiles: true, localRemoteControl: true, isRemote: false };
    }
    return { openFiles: false, localRemoteControl: false, isRemote: true, host: typeof location !== "undefined" ? location.origin : undefined };
  },
  listHosts: () => (isTauriRuntime() ? invoke("host_list") : Promise.resolve([])),
  pairHost: async (invite: string, label?: string) => {
    const summary = await invoke("host_pair", { invite, label });
    notifyHostRegistryChanged();
    return summary;
  },
  checkHost: (workspaceId: string) => invoke("host_check", { workspaceId }),
  removeHost: async (workspaceId: string) => {
    await invoke("host_remove", { workspaceId });
    const active = getActiveHost();
    if (active.kind === "remote" && active.workspaceId === workspaceId) {
      setActiveHost({ kind: "local" });
    }
    notifyHostRemoved(workspaceId);
    notifyHostRegistryChanged();
  },
  forHost: (hostKey: HostKey) => ({
    snapshot: () => callOnHost(hostKey, "workspace_snapshot"),
    agents: () => callOnHost(hostKey, "available_agents"),
    agentProbe: (args: Args<"agent_probe">) => callOnHost(hostKey, "agent_probe", args),
    hcTemplateSave: (args: Args<"hc_template_save">) => callOnHost(hostKey, "hc_template_save", args),
    botCreate: (args: Args<"bot_create">) => callOnHost(hostKey, "bot_create", args),
    projectCreate: (args: Args<"project_create">) => callOnHost(hostKey, "project_create", args),
    projectDelete: (args: Args<"project_delete">) => callOnHost(hostKey, "project_delete", args),
    projectNewSession: (args: Args<"project_new_session">) => callOnHost(hostKey, "project_new_session", args),
    projectCompact: (args: Args<"project_compact">) => callOnHost(hostKey, "project_compact", args),
    projectDetail: (args: Args<"project_detail">) => callOnHost(hostKey, "project_detail", args),
    projectRecords: (args: Args<"project_records">) => callOnHost(hostKey, "project_records", args),
    taskCreate: (args: Args<"task_create">) => callOnHost(hostKey, "task_create", args),
    taskDelete: (args: Args<"task_delete">) => callOnHost(hostKey, "task_delete", args),
    taskDetail: (args: Args<"task_detail">) => callOnHost(hostKey, "task_detail", args),
    taskRecords: (args: Args<"task_records">) => callOnHost(hostKey, "task_records", args),
    workerList: (args: Args<"worker_list">) => callOnHost(hostKey, "worker_list", args),
    workerStop: (args: Args<"worker_stop">) => callOnHost(hostKey, "worker_stop", args),
    panelInfo: (args: PanelTarget & { includeContext?: boolean }) => callOnHost(hostKey, "panel_info", args),
    openTerminal: (target: PanelTarget, cols: number, rows: number, handlers: TerminalHandlers): Promise<TerminalHandle> =>
      isTauriRuntime() ? tauriOpenTerminal(target, cols, rows, handlers, hostKey) : httpOpenTerminal(target, cols, rows, handlers),
  }),
  getSession: (): Promise<SessionInfo> =>
    isTauriRuntime()
      ? Promise.resolve({ paired: true, capabilities: { openFiles: true, localRemoteControl: true, isRemote: false } })
      : httpGetSession(),
  redeemInvite: (token: string, label?: string): Promise<SessionInfo> =>
    isTauriRuntime() ? Promise.resolve({ paired: true }) : httpRedeemInvite(token, label),
  logout: (): Promise<void> => (isTauriRuntime() ? Promise.resolve() : httpLogout()),
  subscribeChanges: (onChange: (revision: number) => void): (() => void) =>
    isTauriRuntime() ? () => {} : httpSubscribeChanges(onChange),
  openTerminal: (target: PanelTarget, cols: number, rows: number, handlers: TerminalHandlers, hostKey?: HostKey): Promise<TerminalHandle> =>
    isTauriRuntime() ? tauriOpenTerminal(target, cols, rows, handlers, hostKey) : httpOpenTerminal(target, cols, rows, handlers),
  snapshot: () => call("workspace_snapshot"),
  themeUpdate: (args: Args<"theme_update">) =>
    isTauriRuntime() ? callOnHost(LOCAL_HOST_KEY, "theme_update", args) : call("theme_update", args),
  agents: () => call("available_agents"),
  agentProbe: (args: Args<"agent_probe">) => call("agent_probe", args),
  hcTemplateSave: (args: Args<"hc_template_save">) => call("hc_template_save", args),
  botCreate: (args: Args<"bot_create">) => call("bot_create", args),
  botUpdate: (args: Args<"bot_update">) => call("bot_update", args),
  botDelete: (args: Args<"bot_delete">) => call("bot_delete", args),
  botThreadCreate: (args: Args<"bot_thread_create">) => call("bot_thread_create", args),
  botThreadClose: (args: Args<"bot_thread_close">) => call("bot_thread_close", args),
  botFiles: (args: Args<"bot_files_list">) => call("bot_files_list", args),
  botRead: (args: Args<"bot_file_read">) => call("bot_file_read", args),
  botWrite: (args: Args<"bot_file_write">) => call("bot_file_write", args),
  projectCreate: (args: Args<"project_create">) => call("project_create", args),
  projectUpdate: (args: Args<"project_update">) => call("project_update", args),
  projectDelete: (args: Args<"project_delete">) => call("project_delete", args),
  projectRestart: (args: Args<"project_restart">) => call("project_restart", args),
  projectNewSession: (args: Args<"project_new_session">) => call("project_new_session", args),
  projectCompact: (args: Args<"project_compact">) => call("project_compact", args),
  projectDetail: (args: Args<"project_detail">) => call("project_detail", args),
  projectRecords: (args: Args<"project_records">) => call("project_records", args),
  projectSend: (args: Args<"project_send">) => call("project_send", args),
  taskCreate: (args: Args<"task_create">) => call("task_create", args),
  taskUpdate: (args: Args<"task_update">) => call("task_update", args),
  taskStatus: (args: Args<"task_status">) => call("task_status", args),
  taskNote: (args: Args<"task_note">) => call("task_note", args),
  taskDelete: (args: Args<"task_delete">) => call("task_delete", args),
  taskDetail: (args: Args<"task_detail">) => call("task_detail", args),
  taskRecords: (args: Args<"task_records">) => call("task_records", args),
  taskBotRestart: (args: Args<"task_bot_restart">) => call("task_bot_restart", args),
  workerList: (args: Args<"worker_list">) => call("worker_list", args),
  workerSpawn: (args: Args<"worker_spawn">) => call("worker_spawn", args),
  workerPolicyUpdate: (args: Args<"worker_policy_update">) => call("worker_policy_update", args),
  workerStop: (args: Args<"worker_stop">) => call("worker_stop", args),
  projectFilesOpen: (args: Args<"project_files_open">) => call("project_files_open", args),
  taskFilesOpen: (args: Args<"task_files_open">) => call("task_files_open", args),
  taskWorkspaceOpen: (args: Args<"task_workspace_open">) => call("task_workspace_open", args),
  projectAttachmentUpload: (args: Args<"project_attachment_upload">) => call("project_attachment_upload", args),
  taskAttachmentUpload: (args: Args<"task_attachment_upload">) => call("task_attachment_upload", args),
  projectFilePreview: (args: Args<"project_file_preview">) => call("project_file_preview", args),
  taskPreview: (args: Args<"task_file_preview">) => call("task_file_preview", args),
  linkPreview: (args: Args<"link_preview">) => call("link_preview", args),
  panelInfo: (args: PanelTarget & { includeContext?: boolean }, hostKey?: HostKey) =>
    callOnHost(hostKey ?? activeHostKey(), "panel_info", args),
  resetKnock: (args: Args<"reset_knock">) => call("reset_knock", args),
  runtimeStatus: () => call("runtime_status"),
  runtimeCleanupOrphan: (args: Args<"runtime_cleanup_orphan">) => call("runtime_cleanup_orphan", args),
  runtimeCleanupFinished: () => call("runtime_cleanup_finished"),
  serviceRestart: () => call("service_restart"),
  hcRestart: (args: Args<"hc_restart">) => call("hc_restart", args),
  wakeCreate: (args: Args<"wake_create">) => call("wake_create", args),
  wakeShow: (args: Args<"wake_show">) => call("wake_show", args),
  wakePause: (args: Args<"wake_pause">) => call("wake_pause", args),
  wakeResume: (args: Args<"wake_resume">) => call("wake_resume", args),
  wakeTrigger: (args: Args<"wake_trigger">) => call("wake_trigger", args),
  wakeCancel: (args: Args<"wake_cancel">) => call("wake_cancel", args),
  queueEnqueue: (args: Args<"queue_enqueue">) => call("queue_enqueue", args),
  queueUpdate: (args: Args<"queue_update">) => call("queue_update", args),
  queueCancel: (args: Args<"queue_cancel">) => call("queue_cancel", args),
  queueSendNow: (args: Args<"queue_send_now">) => call("queue_send_now", args),
  queueSteerAll: (args: Args<"queue_steer_all">) => call("queue_steer_all", args),
  queueInterruptAndSend: (args: Args<"queue_interrupt_and_send">) => call("queue_interrupt_and_send", args),
  queueResume: (args: Args<"queue_resume">) => call("queue_resume", args),
};

export const idempotency = (prefix: string): string =>
  `${prefix}-${Date.now()}-${Math.random().toString(16).slice(2)}`;
