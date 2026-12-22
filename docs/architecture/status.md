---
type: architecture
title: Implementation status
description: Implementation boundaries and remaining acceptance for the Format-6 main crate and desktop cutover.
tags: [architecture, status]
timestamp: 2026-12-18
---

# Implementation status

This page is the sole implementation-gap source against
[../product.md](../product.md). Decisions and retirements live in
[../log.md](../log.md), layer boundaries in [layers.md](layers.md), and
executable/hand-run proof in [../evaluations.md](../evaluations.md).

## Format-6 cutover

The main Rust crate and [desktop app](../reference/app.md) use the Format-6
Bot, Project, Task, and Worker contracts. The desktop uses the same Store and
CLI and presents Bots Direct Chat (upper rail + decoupled Settings modal),
decoupled Projects (pure Task boards in the lower rail), and a Task Side Peek
with Completion criteria, inline `Status`/`Assignees`/`Tags` controls, a
Workers tab, blocked-terminal callout, Decision cards and Timeline.

| Boundary | Automated coverage | Remaining acceptance |
|---|---|---|
| Store and CLI | Format gate, entity and Record contract, status and inbox transactions, caller-controlled replay | Real-Agent journey evidence |
| Desktop | Tauri IPC integration and Chromium renderer scenarios for first run → focused Thread composer, rail hierarchy, inline Task links and peek focus return, historical chat records, timeline scrolling, asks/Wakes, Worker lifecycle, board disclosures, and terminal overlays | Native desktop and real-Agent journey evidence |
| Bot sessions | Mock Agents and embedded hc exercise aggregated knocks (including `done` resting sessions and opt-in `ready: quiet` templates via native `hc` env launch), explicit acknowledgment, crash recovery, idle release, and Task-based batch recovery | Real-Agent readiness (`agy`, `opencode`, custom `hc` templates) and multi-turn walks |
| Workers | Mock Agents and embedded hc exercise one-shot report, `{prompt}` exit-settled custom CLI Workers, `--model` passthrough, the blocked boundary, and recovery across a lost launch reply | Unattended startup and distinct-CLI reviewer walks |
| Wakes | Project clocks (`now`/`at`/`in`/`every`/`cron`+IANA `tz`), command lifecycle, isolated `worker` wakes with `notify` restraint, `pause`/`resume`/`trigger` controls, `tearoom wake` CLI, Task wait binding, and replaced-Wake regression coverage | Real-Agent wait, release, resume, and scheduled Worker routine walk |

Automated checks and historical Format-5 evidence are indexed in
[evaluations.md](../evaluations.md). All twelve stories remain open. The
registry distinguishes individual live-Agent
observations from complete Format-6 journeys. A shipped script can still fail
on the current revision.

## Known open gaps

### MCP Apps

Phase 1 of [mcp.md](mcp.md) is implemented: `tearoom mcp` serves
`ui://tearoom/board.html` (embedded `app/dist-mcp/index.html`, no xterm or
bundled webfont), exposes `open_board` and `cli_info` to the host model plus app-only
`tearoom_rpc` and `tearoom_poll` over shared `src/workspace/dispatch.rs` and
`WorkspaceChangeHub`, and renders `McpShell` with host-adaptive theme tokens.
Three Phase 2 items remain open: S5 on-demand loopback PTY browser jump-out
(`terminalAccess` is disabled in MCP mode today), deferred reverse context
bridge (`updateModelContext` / `sendMessage`), and server-side S11 multi-host
aggregation.

### Runtime recovery

Automatic `hc` crash recovery is shipped
([collaboration.md](collaboration.md#automatic-hc-crash-recovery)): the local
service runs as a detached OS process outside `hc`, distinguishes explicit
`service stop` from crashes via `desired_state`, restarts `hc` through a single
bounded recovery gate, and reconciles Workers, Wakes, and Bot sessions before
launching new work. If recovery retries trip into `Tripped`, the error surfaces
in `workspace.error` / [runtime status](../reference/app.md), and confirmed
manual restart remains available via
[service commands](../reference/cli.md#command-surface).

### Server and laptop

- **Access.** Both [browser endpoints](../reference/app.md#browser-remote-access)
  serve the shared UI. The desktop app pairs remote `tearoom server` deployments
  via [hosts](../../app/src/hosts/mod.rs) and
  [transport](../../app/ui/src/ipc/transport.ts) (routing RPC over Bearer token
  and live terminals over `/api/ws-ticket` + WebSocket without loosening WebView
  CSP), and merges Local and paired servers into one combined rail of Bots,
  Projects, and `Needs you` ([hostDirectory.ts](../../app/ui/src/state/hostDirectory.ts),
  [WorkspaceRail.tsx](../../app/ui/src/features/rail/WorkspaceRail.tsx)) with
  direct item routing, home-scoped drafts/tabs/terminals, visible offline status,
  and ambiguity-only machine selection on creation. Browser multi-origin combined
  navigation and a remote CLI client mode (driving a paired `tearoom server`
  directly from local `tearoom` CLI under [S11](../domain/user-stories.md#s11-operate-a-remote-tearoom-runtime-alongside-local-from-desktop-browser-or-cli))
  remain open. Separate browser sessions can coexist under the
  [pairing rules](remote-servers.md#pairing-authentication-and-security-boundary).
  See the [two-origin decision](../domain/open-questions.md#browser-remote-access).
- **Identity.** Each Store persists a stable `workspace_id` in
  `workspace_settings` ([identity.rs](../../src/store/identity.rs)), and
  authenticated `/api/session` and `/api/pair` responses in both the
  [headless gateway](../../src/gateway/auth.rs) and
  [desktop pairing](../../app/src/remote/http.rs) expose it. The desktop
  [host client](../../app/src/hosts/client.rs) pins `workspace_id` at pairing
  and blocks RPC writes on mismatch or revocation, while desktop drafts, view
  keys, and terminal sessions stay scoped to `(hostKey, id)` and purge on host
  removal. Browser multi-origin state remains open.
- **Remote controls.** The desktop-hosted browser receives the
  [desktop RPC allowlist](../../src/gateway/mod.rs) at session lookup.
  The UI uses it to hide unavailable Bot, schedule, Worker policy and restart
  controls. Terminal access and Task workspace edits have separate capabilities.
  Each gateway enforces its own permissions on the server.
- **Collaboration.** There is no deployment-to-deployment message path.
  [Membership and Task assignment](../../src/store/schema.rs) require local
  Bot rows, [author checks](../../src/store/streams.rs) resolve local IDs and
  [inbox delivery](../../src/store/inbox.rs) targets the same Store. The
  [remote Bot proposal](remote-servers.md#a-project-with-a-remote-bot-proposal)
  needs all three boundaries plus a peer authorization decision. The local
  inbox requires a local Project foreign key, so B cannot insert a request
  for A's Project directly. Resolve how B retains the request and correlates
  the reply without copying the Project before extending the inbox.
- **Attachments.** CLI writes require existing
  [references](../reference/cli.md#command-surface) and lack an equivalent
  local file upload command.
- **Distribution.** The [release workflow](../../.github/workflows/release.yml)
  packages the unified `tearoom` CLI (including `tearoom server`) and ad-hoc
  signed macOS `.dmg` desktop bundles. Signed and notarized desktop bundles and
  Linux desktop installers remain open.

### Verification still needed

- Run the [server and laptop journey](remote-servers.md#proof-plan) on a
  physical phone and two machines. The Debian gateway run and mobile
  viewport checks cover parts only. The legacy `app/remote/` prototype has been
  retired and [desktop pairing](../../app/src/remote/http.rs) serves the shared
  `app/ui/` bundle.
- Native macOS acceptance still needs window close, menu-bar reopen,
  Worker quit cancellation, shared daemon preservation, traffic-light
  clearance, titlebar dragging and a real Chinese IME candidate window.
- Verify unattended Linux service recovery and detached child cleanup in
  addition to the recorded Debian gateway smoke test. Check turn-two
  delivery for `agy`, the bundled OpenCode plugin and quiet custom templates.
- Complete [S1–S12](../domain/user-stories.md) with real Agents. In particular,
  verify distinct-CLI review, interruption and high-volume recovery, idle
  release with a live Wake, and fresh-session integration of a Worker batch. Also
  verify the [self-development journey](../product.md#completion-standard).
  Scripted Agents cannot establish these outcomes.
- The desktop derives open asks from Record histories. Measure long-running
  workspaces before aggregating multiple homes. Workspace-wide status
  filtering still scans Tasks.
