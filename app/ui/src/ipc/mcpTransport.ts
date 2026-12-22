/**
 * MCP Apps (SEP-1865) transport adapter using `@modelcontextprotocol/ext-apps`.
 * Routes workspace RPCs through app-only `tearoom_rpc` with concurrency limiting and
 * polls stateless workspace revisions through `tearoom_poll` without CSP exceptions.
 */
import {
  App,
  applyDocumentTheme,
  applyHostStyleVariables,
  type McpUiHostContext,
} from "@modelcontextprotocol/ext-apps";
import type { CommandArgs, CommandResult } from "./commands";
import { createConcurrencyLimiter, parseMcpTarget, type McpTarget } from "./mcpTarget";

export type { McpTarget };

const POLL_INTERVAL_MS = 1500;
const MCP_CONCURRENCY = 8;
const MCP_UNSUPPORTED = new Set([
  "remote_status",
  "remote_start",
  "remote_cancel",
  "remote_stop",
  "host_list",
  "host_pair",
  "host_check",
  "host_remove",
  "host_rpc",
  "host_attach_panel",
  "host_terminal_write",
  "host_terminal_resize",
  "host_detach_panel",
]);

const limiter = createConcurrencyLimiter(MCP_CONCURRENCY);
let mcpApp: App | null = null;
let connectPromise: Promise<App> | null = null;
let lastTarget: McpTarget | null = null;
let lastRevision = 0;
const targetListeners = new Set<(target: McpTarget) => void>();

export function isMcpRuntime(): boolean {
  return (
    typeof document !== "undefined" &&
    document.documentElement.dataset.runtime === "mcp"
  );
}

export function mcpSupports(command: keyof CommandArgs): boolean {
  return !MCP_UNSUPPORTED.has(String(command));
}

function applyHostContext(ctx: McpUiHostContext | undefined) {
  if (!ctx) return;
  if (ctx.theme === "light" || ctx.theme === "dark") {
    applyDocumentTheme(ctx.theme);
    document.documentElement.dataset.appearance = ctx.theme;
  }
  if (ctx.styles?.variables) {
    applyHostStyleVariables(ctx.styles.variables);
  }
}

function emitTarget(raw: unknown) {
  const parsed = parseMcpTarget(raw);
  if (!parsed) return;
  lastTarget = parsed;
  for (const listener of targetListeners) listener(parsed);
}

export function getLastMcpTarget(): McpTarget | null {
  return lastTarget;
}

export function subscribeMcpTarget(listener: (target: McpTarget) => void): () => void {
  targetListeners.add(listener);
  return () => {
    targetListeners.delete(listener);
  };
}

/** Connects the MCP Apps SDK bridge once; safe to call before first render. */
export function initMcpTransport(): Promise<App> {
  if (connectPromise) return connectPromise;
  const app = new App({ name: "Tearoom", version: "0.6.0" }, {});
  app.ontoolinput = ({ arguments: args }) => {
    emitTarget(args);
  };
  app.ontoolresult = (result) => {
    emitTarget(result.structuredContent);
  };
  app.onhostcontextchanged = (ctx) => {
    applyHostContext(ctx);
  };
  connectPromise = app
    .connect()
    .then(() => {
      mcpApp = app;
      applyHostContext(app.getHostContext());
      return app;
    })
    .catch((error) => {
      connectPromise = null;
      throw error;
    });
  return connectPromise;
}

function unwrapToolResult<T>(result: {
  isError?: boolean;
  structuredContent?: unknown;
  content?: Array<{ type: string; text?: string }>;
}): T {
  const firstText = result.content?.find((item) => item.type === "text" && typeof item.text === "string")?.text;
  if (result.isError) {
    throw new Error(firstText || "MCP tool call failed");
  }
  if (result.structuredContent !== undefined) {
    return result.structuredContent as T;
  }
  if (firstText) {
    return JSON.parse(firstText) as T;
  }
  return undefined as T;
}

export async function mcpRpc<K extends keyof CommandArgs>(
  command: K,
  args?: CommandArgs[K],
): Promise<CommandResult[K]> {
  const app = mcpApp ?? (await initMcpTransport());
  return limiter(async () => {
    const result = await app.callServerTool({
      name: "tearoom_rpc",
      arguments: {
        command: String(command),
        args: (args ?? {}) as Record<string, unknown>,
      },
    });
    return unwrapToolResult<CommandResult[K]>(result);
  });
}

export function mcpSubscribeChanges(onChange: (revision: number) => void): () => void {
  let active = true;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let inFlight = false;

  const schedule = () => {
    if (!active) return;
    timer = setTimeout(() => {
      void tick();
    }, POLL_INTERVAL_MS);
  };

  const tick = async () => {
    if (!active || document.hidden || inFlight) {
      schedule();
      return;
    }
    inFlight = true;
    try {
      const app = mcpApp ?? (await initMcpTransport());
      const result = await limiter(() =>
        app.callServerTool({
          name: "tearoom_poll",
          arguments: lastRevision > 0 ? { sinceRevision: lastRevision } : {},
        }),
      );
      const payload = unwrapToolResult<{ revision?: number; changed?: boolean }>(result);
      if (typeof payload?.revision === "number") {
        const changed = Boolean(payload.changed) && lastRevision > 0;
        lastRevision = payload.revision;
        if (changed && active) onChange(payload.revision);
      }
    } catch {
      // Transient poll errors are retried on the next interval without surfacing noise.
    } finally {
      inFlight = false;
      schedule();
    }
  };

  schedule();
  return () => {
    active = false;
    if (timer) clearTimeout(timer);
  };
}

export async function mcpOpenExternal(url: string): Promise<void> {
  if (!/^https?:\/\//i.test(url)) return;
  try {
    const app = mcpApp ?? (await initMcpTransport());
    if (app.getHostCapabilities()?.openLinks) {
      await app.openLink({ url });
    }
  } catch {
    // Hosts without openLinks ignore external navigation inside the sandbox.
  }
}
