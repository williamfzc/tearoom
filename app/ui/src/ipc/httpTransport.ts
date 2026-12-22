/**
 * Browser HTTP + SSE + WebSocket transport adapter for headless `tearoom server`.
 * Mirrors the typed WorkspaceTransport surface over cookie-authenticated routes.
 */
import type { CommandArgs, CommandResult } from "./commands";
import type { PanelTarget } from "./types";

export interface TerminalHandle {
  write(data: string | Uint8Array): void;
  resize(cols: number, rows: number): void;
  focus(focused: boolean): void;
  close(): void;
}

export interface TerminalHandlers {
  onData(chunk: Uint8Array): void;
  onClose(reason: string): void;
  onError?(message: string): void;
}

export interface WorkspaceCapabilities {
  readonly runtimeKind?: "tauri" | "http" | "mcp";
  readonly canManageHosts?: boolean;
  readonly canLogout?: boolean;
  readonly setTaskWorkspace?: boolean;
  readonly openFiles: boolean;
  readonly localRemoteControl: boolean;
  readonly isRemote: boolean;
  readonly host?: string;
}

export interface SessionInfo {
  paired: boolean;
  allowedCommands?: string[];
  deviceId?: string | null;
  workspaceId?: string | null;
  host?: string;
  mode?: string;
  capabilities?: Partial<WorkspaceCapabilities> & { terminal?: boolean };
}

export type HttpErrorKind = "auth" | "off" | "network" | "http";

export interface DisconnectInfo {
  reason: "off" | "network";
  message: string;
}

export class HttpTransportError extends Error {
  readonly kind: HttpErrorKind;
  readonly status?: number;
  constructor(message: string, kind: HttpErrorKind, status?: number) {
    super(message);
    this.name = "HttpTransportError";
    this.kind = kind;
    this.status = status;
  }
}

const textEncoder = new TextEncoder();
const unauthorizedListeners = new Set<(message: string) => void>();
const disconnectListeners = new Set<(info: DisconnectInfo) => void>();
export let canSetTaskWorkspace = true;
let allowedCommands: Set<string> | null = null;
export function httpSupports(command: keyof CommandArgs): boolean {
  return allowedCommands === null || allowedCommands.has(command);
}

let pinnedWorkspaceId: string | null = null;

export function onUnauthorized(listener: (message: string) => void): () => void {
  unauthorizedListeners.add(listener);
  return () => { unauthorizedListeners.delete(listener); };
}

export function onDisconnect(listener: (info: DisconnectInfo) => void): () => void {
  disconnectListeners.add(listener);
  return () => { disconnectListeners.delete(listener); };
}

function notifyUnauthorized(message: string) {
  for (const listener of unauthorizedListeners) listener(message);
}

function notifyDisconnect(info: DisconnectInfo) {
  for (const listener of disconnectListeners) listener(info);
}

export function formatDisconnectMessage(error: unknown): string {
  if (error instanceof HttpTransportError) {
    if (error.kind === "off") return "Remote access is off on the desktop. Turn it on in Settings → Remote access, then retry.";
    if (error.kind === "network") return "Connection lost to the desktop app. Check your network and retry.";
  }
  return error instanceof Error ? error.message : String(error);
}

async function parseJsonSafe(res: Response): Promise<unknown> {
  const text = await res.text();
  if (!text) return {};
  try { return JSON.parse(text); } catch { return { error: text }; }
}

async function fetchSafe(url: string, init: RequestInit): Promise<Response> {
  try {
    return await fetch(url, init);
  } catch {
    const message = "Cannot reach the desktop app. Check your connection and try again.";
    notifyDisconnect({ reason: "network", message });
    throw new HttpTransportError(message, "network");
  }
}

async function postJson<T>(url: string, body: unknown, notifyOn401 = true, sendWorkspaceId = true): Promise<T> {
  const headers: Record<string, string> = { "Content-Type": "application/json" };
  if (sendWorkspaceId && pinnedWorkspaceId) headers["X-Tearoom-Workspace-Id"] = pinnedWorkspaceId;
  const res = await fetchSafe(url, {
    method: "POST",
    credentials: "same-origin",
    headers,
    body: JSON.stringify(body ?? {}),
  });
  const data = (await parseJsonSafe(res)) as { error?: string } | T;
  if (!res.ok) {
    const message = (data as { error?: string })?.error || `HTTP ${res.status}`;
    if (res.status === 401) {
      if (notifyOn401) notifyUnauthorized(message);
      throw new HttpTransportError(message, "auth", 401);
    }
    if (res.status === 503) {
      notifyDisconnect({ reason: "off", message });
      throw new HttpTransportError(message, "off", 503);
    }
    throw new HttpTransportError(message, "http", res.status);
  }
  return data as T;
}

export function httpRpc<K extends keyof CommandArgs>(
  command: K,
  args?: CommandArgs[K],
): Promise<CommandResult[K]> {
  return postJson<CommandResult[K]>(`/api/rpc/${command}`, args ?? {});
}

export async function httpGetSession(): Promise<SessionInfo> {
  const res = await fetchSafe("/api/session", { credentials: "same-origin" });
  const data = (await parseJsonSafe(res)) as SessionInfo & { error?: string };
  if (!res.ok) {
    const message = data.error || `HTTP ${res.status}`;
    if (res.status === 503) {
      notifyDisconnect({ reason: "off", message });
      throw new HttpTransportError(message, "off", 503);
    }
    throw new HttpTransportError(message, res.status === 401 ? "auth" : "http", res.status);
  }
  canSetTaskWorkspace = data.capabilities?.setTaskWorkspace !== false;
  allowedCommands = data.allowedCommands ? new Set(data.allowedCommands) : null;
  pinnedWorkspaceId = data.paired && data.workspaceId ? data.workspaceId : null;
  return data;
}

export async function httpRedeemInvite(token: string, label?: string): Promise<SessionInfo> {
  const data = await postJson<SessionInfo>("/api/pair", { token, label }, false, false);
  if (data.workspaceId) pinnedWorkspaceId = data.workspaceId;
  return data;
}

export async function httpLogout(): Promise<void> {
  pinnedWorkspaceId = null;
  await postJson("/api/logout", {}, false, false);
  notifyUnauthorized("Signed out.");
}

export function httpSubscribeChanges(onChange: (revision: number) => void): () => void {
  if (typeof EventSource === "undefined") return () => {};
  const source = new EventSource("/api/events");
  source.addEventListener("change", (event) => {
    try {
      const data = JSON.parse((event as MessageEvent<string>).data) as { revision?: number };
      if (typeof data.revision === "number") onChange(data.revision);
    } catch {
      // Ignore malformed doorbell payloads; fallback poll covers recovery.
    }
  });
  return () => { source.close(); };
}

export async function httpOpenTerminal(
  target: PanelTarget,
  cols: number,
  rows: number,
  handlers: TerminalHandlers,
): Promise<TerminalHandle> {
  let ticket: string;
  try {
    ({ ticket } = await postJson<{ ticket: string }>("/api/ws-ticket", {}));
  } catch (error) {
    if (error instanceof Error && error.message === "HTTP 404") throw new Error("Terminal access is not available through this remote connection.");
    throw error;
  }
  const proto = location.protocol === "https:" ? "wss:" : "ws:";
  const ws = new WebSocket(`${proto}//${location.host}/ws/terminal?ticket=${encodeURIComponent(ticket)}`);
  ws.binaryType = "arraybuffer";
  let closed = false;
  let attached = false;
  let resolveAttach!: () => void;
  let rejectAttach!: (error: Error) => void;
  const ready = new Promise<void>((resolve, reject) => { resolveAttach = resolve; rejectAttach = reject; });
  const timeout = setTimeout(() => {
    if (attached || closed) return;
    closed = true;
    rejectAttach(new Error("Timed out connecting to the terminal."));
    ws.close();
  }, 30_000);
  const failAttach = (reason: string) => {
    clearTimeout(timeout);
    closed = true;
    rejectAttach(new Error(reason));
  };

  ws.addEventListener("open", () => {
    if (closed) { ws.close(); return; }
    ws.send(JSON.stringify({ t: "attach", ...target, cols, rows }));
  });
  ws.addEventListener("message", (event) => {
    if (closed) return;
    if (event.data instanceof ArrayBuffer) {
      handlers.onData(new Uint8Array(event.data));
      return;
    }
    if (typeof event.data === "string") {
      try {
        const frame = JSON.parse(event.data) as { t?: string; reason?: string };
        if (frame.t === "attached" && !attached) {
          attached = true;
          clearTimeout(timeout);
          resolveAttach();
        } else if (frame.t === "close") {
          if (!attached) { failAttach(frame.reason || "Could not attach to the terminal."); ws.close(); return; }
          closed = true;
          handlers.onClose(frame.reason || "Detached");
          ws.close();
        }
      } catch {
        // Ignore unexpected text frame.
      }
    }
  });
  ws.addEventListener("error", () => {
    if (!attached && !closed) { failAttach("Could not connect to the terminal socket."); ws.close(); return; }
    if (!closed) handlers.onError?.("Terminal socket error.");
  });
  ws.addEventListener("close", (event) => {
    if (closed) return;
    closed = true;
    if (event.code === 4001) notifyUnauthorized(event.reason || "Device revoked.");
    if (!attached) { clearTimeout(timeout); rejectAttach(new Error(event.reason || "Could not attach to the terminal.")); return; }
    handlers.onClose(event.reason || "Detached");
  });

  await ready;
  return {
    write(data) {
      if (closed || ws.readyState !== WebSocket.OPEN) return;
      ws.send(typeof data === "string" ? textEncoder.encode(data) : new Uint8Array(data));
    },
    resize(nextCols, nextRows) {
      if (closed || ws.readyState !== WebSocket.OPEN) return;
      ws.send(JSON.stringify({ t: "resize", cols: nextCols, rows: nextRows }));
    },
    focus(focused) {
      if (closed || ws.readyState !== WebSocket.OPEN) return;
      ws.send(JSON.stringify({ t: "focus", focused }));
    },
    close() {
      if (closed) return;
      closed = true;
      if (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING) {
        ws.close();
      }
    },
  };
}
