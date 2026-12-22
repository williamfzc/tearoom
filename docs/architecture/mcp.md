---
type: architecture
title: MCP Apps host integration
description: Phase 1 SEP-1865 stdio MCP server embedding a self-contained Tearoom Board inside AI hosts over shared workspace dispatch.
resource: src/mcp.rs
tags: [architecture, mcp, sep-1865, ui]
timestamp: 2026-12-22
---

# MCP Apps host integration

`tearoom mcp` embeds Tearoom's Board, Task inspector, and `Needs you` queue
inside any AI host that supports [MCP Apps (SEP-1865)](https://github.com/modelcontextprotocol/ext-apps)
without replacing the background engine (`tearoom.sqlite` Format 6, `herdr-core`,
Bots, Workers, and Wakes) or competing for the host's primary chat window.

## Contract (Phase 1)

`tearoom mcp [--ui-file <path>]` speaks newline-delimited JSON-RPC 2.0 over
`stdio` (concurrent Tokio task dispatch with serialized stdout writes; all
diagnostics go to `stderr`).

| Surface | Name | Visibility | Purpose |
|---|---|---|---|
| Resource | `ui://tearoom/board.html` | UI | Self-contained HTML bundle (`text/html;profile=mcp-app`) compiled from `app/dist-mcp/index.html` and embedded by `build.rs` |
| Tool | `open_board` | Model + App | Opens/focuses the Board panel (`project`, `task`, `filter` all optional). Returns a compact text summary (with `cli_info` / `tearoom skill` hint) in `content` and lightweight `initialTarget` in `structuredContent` — never a full snapshot |
| Tool | `cli_info` | Model + App | Returns the exact `tearoom` CLI binary path, active workspace environment (`TEAROOM_HOME` and non-default `TEAROOM_SERVICE_DIR` / `HC_SOCKET` / `HC_SESSION`), and starter commands (`--help`, `skill`, `project list`, `task list`, `bot list`) |
| Tool | `tearoom_rpc` | App only (`["app"]`) | Invokes `workspace::dispatch::dispatch(..., DispatchPolicy::Local)` in process, including attachment uploads |
| Tool | `tearoom_poll` | App only (`["app"]`) | Stateless revision check (`sinceRevision` -> `{ revision, changed }`) over `WorkspaceChangeHub` |

Host-level instructions in `initialize` direct CLI-capable hosts (Antigravity,
Claude Code, Cursor, Codex) to call `cli_info` and use the `tearoom` CLI
(`--help`, `tearoom skill`) for creating Tasks, assigning Bots, spawning
Workers, and answering asks rather than duplicating CLI CRUD as MCP tools.

On Antigravity, `open_board` declares `com.google.antigravity/ui.entrypoints`
for both `aux_pane` (with `hideFloatingComposer: true`) and `global`. Standard
SEP-1865 hosts ignore those extensions and render inline.

## Shared backend layers

To respect [layers.md](layers.md) (no peer imports between `src/mcp/` and
`src/gateway/`), both transports share two modules under `src/workspace/`:

- `src/workspace/dispatch.rs` and `dispatch_work.rs`: transport-neutral RPC
  dispatch with `DispatchPolicy::Local` (used by `tearoom mcp`) and
  `DispatchPolicy::RemoteGateway` (used by `tearoom server`, blocking
  desktop-only local folder opens).
- `src/workspace/change_watcher.rs`: `DbWatcher` and `WorkspaceChangeHub`.
  `WorkspaceChangeHub` runs at most one lazy background SQLite/`hc` watcher per
  MCP process, tracks a monotonic `AtomicU64` revision so multiple open views
  never consume each other's updates, and stops the watcher after 60s with no
  polls.

On the first `open_board` call, `tearoom mcp` invokes `auto_resume_service`
(best-effort) so existing Wakes resume after a machine restart while honoring
an explicit `desired_state == stopped`.

## Embedded UI bundle and shell

- **Single-file build (`app/ui/vite.config.mcp.ts`)**: builds
  `app/ui/mcp.html` -> `app/dist-mcp/index.html` without touching `app/dist/`
  (which `scripts/release-package.sh` verifies for `tearoom server` and the
  desktop app). Excludes `@xterm/xterm`, `PairGate`, and bundled Google Sans
  Flex webfonts, keeping the bundle around 1.45 MB (~413 kB gzipped).
- **MCP transport (`app/ui/src/ipc/mcpTransport.ts`)**: connects via
  `@modelcontextprotocol/ext-apps`, caps concurrent `callServerTool` calls at 8
  (below Antigravity's 24 in-flight cap), polls `tearoom_poll` every 1.5s while
  visible (no SSE/WebSocket CSP exceptions), routes external links through
  `app.openLink()`, and maps SEP-1865 host variables and theme onto Tearoom
  tokens via `app/ui/src/styles/tokens-mcp.css`.
- **Dedicated layout shell (`app/ui/src/McpShell.tsx`)**: reuses domain
  components (`ProjectWorkspace`, `TaskInspector`, `BotDirectPage`,
  `WorkspaceSettings`, `ShellModals`) with `terminalAccess={false}`. Narrow
  surfaces (`<= 768px`) collapse the rail into `McpTopbar` (Project/Bot switcher
  and amber `Needs you` dropdown); wide surfaces (`> 768px`) show the
  collapsible `WorkspaceRail`.

## Host configuration

```json
{
  "mcpServers": {
    "tearoom": {
      "command": "tearoom",
      "args": ["mcp"]
    }
  }
}
```

## Phase 2 open items

- **S5 live PTY terminal jump-out**: launching/reusing a loopback-only
  `gateway::router` backed by `PairingStore::open_memory()` and a dedicated
  one-time `/terminal?ticket=...` route opened via `app.openLink()`, with
  graceful WS drain when stdio closes. Phase 1 sets `terminalAccess={false}`.
- **Reverse context bridge**: `updateModelContext` / `sendMessage` buttons from
  Task cards back into the host conversation are deferred pending dogfooding.
- **S11 multi-host proxy**: moving remote host aggregation from Tauri down into
  the server/Store. Phase 1 operates on the local workspace only.

## Related

- [layers.md](layers.md)
- [remote-servers.md](remote-servers.md)
- [status.md](status.md#mcp-apps)
- [../reference/cli.md](../reference/cli.md)
