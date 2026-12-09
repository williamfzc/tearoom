---
type: architecture
title: Remote servers and multi-host clients
description: Proposed Host-as-Workspace architecture for headless tearoom serve, direct-connect HTTP/SSE/WS transport, persistent multi-device pairing, and multi-host desktop aggregation.
tags: [architecture, remote, server, multi-host, pairing, proposal]
timestamp: 2026-12-09
---

# Remote servers and multi-host clients

> **Status:** Proposed target architecture — **not yet implemented**. Shipped
> behavior remains single-machine local execution plus the desktop's temporary
> same-network phone view documented in [status.md](status.md) and
> [../reference/app.md](../reference/app.md#browser-remote-access).

This document defines how Tearoom can run headlessly on an always-on server
(`tearoom serve`), serve full workspace capabilities directly to phones and
browsers over a private network, and let the desktop app aggregate multiple
machines in one window without changing Tearoom's domain model.

**Concept budget:** zero new domain entities. `Bot`, `Project`, `Task`,
`Worker`, and `Record` ([../product.md](../product.md)) stay unchanged. A
remote server is strictly an Outside-layer connection target (`Host`).

## Problem and mental model (`Host-as-Workspace`)

The target workflow is a developer laptop (e.g. a Mac) paired with one or more
always-on remote development hosts (e.g. a Linux devbox):

- A phone browser must be able to connect directly to the devbox with full
  workspace and terminal functionality even when the laptop is asleep or closed.
- The laptop desktop app must be able to use Bots, Projects, Tasks, and live
  terminals on both the local machine and the devbox seamlessly from one UI.

**Design choice: `Host-as-Workspace`.** Every machine running Tearoom owns an
independent, complete Format-6 workspace (`tearoom.sqlite`, `bots/`,
`projects/`, `tasks/`, Wakes, and its own `herdr-core` `hc` daemon):

```text
Phone browser ──────────────────────────────────┐
                                                ▼ (HTTP + SSE/WS, direct)
Desktop app ──┬── Local IPC ──► [Local Mac]   (local Bots / Projects / Tasks)
              └── HTTP + WS ──► [Devbox]      (devbox Bots / Projects / Tasks)
```

Strict locality boundary:

- Every Bot, Project, Task, Worker, Agent CLI binary, provider login, repository,
  and deliverable file belongs to **one host**.
- There are no cross-host Projects, no credential copying between machines, and
  no remote-mounted workspace filesystems.

## Headless server process topology (`tearoom serve`)

On a remote host, `tearoom serve` runs as a single Rust server process supervised
by `systemd` or `launchd`, backed by the local Format-6 Store and `hc` daemon:

```text
Clients (Desktop app / Phone browser)
        │
        │  HTTP JSON + SSE + terminal WS (private LAN / VPN / Tailscale / SSH -L)
        ▼
┌──────────────────────────────────────────────────────────┐
│  Devbox: tearoom serve (headless Rust binary)            │
│   ├─ Axum gateway (auth / HTTP API / SSE / WS / UI dist) │
│   └─ Collaboration pump (inbox / Worker settle / Wakes)  │
└──────────────┬─────────────────────────┬─────────────────┘
               │ SQLite WAL              │ Local Unix socket
               ▼                         ▼
    ~/.tearoom/tearoom.sqlite     herdr-core (hc daemon)
    bots/ projects/ tasks/         ├─ PTY: (Project, Bot)
                                   └─ PTY: active Workers
```

Two structural invariants govern the server:

1. **PTYs live in `hc`, not in HTTP or WebSocket connections.** Client
   disconnects, laptop sleep, or `tearoom serve` restarts never kill running
   Agent processes. Clients re-attach to live `hc` panels on reconnect.
2. **Clients never touch remote SQLite or `hc` sockets directly.** Every remote
   read, mutation, and terminal attach passes through the `tearoom serve`
   gateway so CLI, desktop, and phone share one validation and idempotency
   boundary.

### Crate and layer extraction

Today, the desktop command layer (`dashboard.rs`, `bot_commands.rs`,
`project_commands.rs`, `task_commands.rs`, `worker_commands.rs`,
`scoped_files.rs`, `agent_discovery.rs`, `agent_models.rs`,
`blocked_panels.rs`, and `terminal.rs` — roughly 2,000 lines of Rust) lives in
`app/src/` and couples workspace operations to `tauri::State` and
`tauri::ipc::Channel`.

To run `tearoom serve` headlessly on Linux without Tauri, GTK, or WebKit:

- Extract the Tauri-free workspace command handlers and terminal stream bridge
  into a shared workspace module/crate, keeping the synchronous core `tearoom`
  crate free of `tokio`/`axum` unless gated in a separate crate or feature.
- Keep `app/src/` as a thin Tauri IPC adapter over that shared surface, while
  `tearoom serve` mounts the same handlers behind Axum routes.
- Guard desktop-only actions (`open` in Finder/Explorer) on remote hosts and
  ensure Linux `PATH`/shim Agent discovery works without a GUI login shell.
- Disable the 1,800-second idle auto-exit from `src/cli/service_server.rs` when
  running under `tearoom serve` so Wakes and paired connections stay live 24/7.

## Connection and transport layer

Instead of building a custom multiplexed binary RPC protocol, `tearoom serve`
uses three orthogonal standard channels suited for direct corporate LAN, VPN,
Tailscale, or `ssh -L` port-forwarded connections:

| Channel | Mechanism | Responsibility |
|---|---|---|
| **Control & CRUD** | HTTP JSON API | Typed routes matching `app/ui/src/ipc/transport.ts` (~45 operations), carrying `idempotency_key` for safe retries and streaming file uploads/previews directly without single-socket size budgets. |
| **Change doorbell** | SSE (`GET /api/events`) | Emits minimal invalidation hints (`revision` and affected entity IDs) strictly as a wake-up signal. Clients always hydrate authoritative state from snapshot/tail endpoints so reconnecting after arbitrary offline gaps heals in one request ([Orca event restraint](../lessons/orca-event-restraint.md)). |
| **Live terminals** | Dedicated WebSocket (`/ws/terminal`) | Bridges directly to `src/hc/attach.rs` (`PanelStream`) over the local `hc` Unix socket. |

### Terminal WebSocket bridge

`src/hc/attach.rs` already provides framed `PanelStream` attach (`first paint` +
scrollback + ordered live VT bytes, plus `write`, `resize`, `focus`, and
`detach`):

- On WS upgrade, `tearoom serve` resolves the target `(project, bot)` or `worker`
  panel and opens a `PanelStream`.
- Binary WS frames carry raw VT output (server -> client) and keystrokes
  (client -> server). JSON text frames carry `resize(cols, rows)` and
  `focus(bool)`.
- Closing the WebSocket calls `PanelStream::detach()`, leaving the underlying
  `hc` terminal running.
- **Multi-viewer policy:** define explicitly whether a newly attached client
  takes active viewer focus (`wire::FOCUS`) or shares read/write observation, and
  trigger a clean redraw/re-attach when a mobile browser resumes from
  background.

### Unified frontend transport

Do not expand the standalone vanilla JS `app/remote/` prototype to feature
parity. Instead:

- Abstract `app/ui/src/ipc/transport.ts` behind a `WorkspaceTransport`
  interface with two implementations: `TauriIpcTransport` (local desktop IPC)
  and `HttpWsTransport` (HTTP + SSE + terminal WS).
- Serve the built `app/ui/` bundle directly from `tearoom serve` so desktop
  and phone browsers share one codebase, adding responsive narrow-screen layout
  and touch terminal ergonomics (accessory keys and virtual-keyboard handling).

## Pairing, authentication, and security boundary

Exposing full Bot, Worker, and terminal operations grants OS-user
shell-equivalent capability on the server host. Authentication evolves from
`app/src/remote/pairing.rs` (currently one in-memory 8-hour browser session) to
durable, per-device credentials:

1. **One-time invite (`tearoom pair`):** running `tearoom pair` on the server
   (without restarting `tearoom serve`) generates a strong random single-use
   invite token (2-minute TTL, stored only as a SHA-256 hash) and prints both a
   pairing URL and a terminal ASCII QR code.
2. **Redeem (`POST /api/pair`):** the desktop client or phone browser redeems
   the invite once. The invite is burned immediately and exchanged for a
   persistent, per-device token (stored hashed on disk with device label,
   creation time, and last-seen timestamp). Any device can be listed or revoked
   immediately via `tearoom pair list` and `tearoom pair revoke <id>`.
3. **Request & WS auth:**
   - Phone/browser clients use `HttpOnly; SameSite=Strict` session cookies paired
     with `Host`/`Origin` validation against CSRF.
   - Desktop clients send `Authorization: Bearer <device-token>` and exchange it
     for a short-lived (30-second), single-use WebSocket ticket (`POST
     /api/ws-ticket`) before upgrading `/ws/terminal`, keeping long-lived tokens
     out of URLs and access logs.

**Network binding defaults:** require explicit `--bind` and `--advertise`
flags; default to loopback or private-network interfaces and refuse public-internet
binds unless explicitly opted in. SSH port forwarding (`ssh -L`) and Tailscale /
corporate HTTPS reverse proxies work with zero wire-protocol changes.

## Phased delivery

| Phase | Scope | User-visible outcome |
|---|---|---|
| **Phase 1: Headless `tearoom serve` + unified Web UI** | Extract Tauri-free command crate, complete HTTP + SSE + terminal WS gateway, persistent `tearoom pair` device tokens, continuous `systemd`/`launchd` service mode, and responsive `app/ui/` serving. | Devbox runs 24/7; phones and browsers get full Tearoom functionality directly against the devbox without needing the laptop awake. |
| **Phase 2: Desktop server switcher** | Persist paired remote servers in the desktop client and add a host switcher (`Local` <-> `Devbox`) over `WorkspaceTransport`. Switching swaps the active transport and reloads snapshot. | Laptop desktop app seamlessly switches between local and devbox workspaces in one native window. |
| **Phase 3: Desktop unified multi-host rail** | Refactor frontend state from one workspace to `Map<HostId, HostState>`, maintain concurrent host connections/SSE streams, qualify every route and selection by `(hostId, entityId)`, aggregate `Needs you` counts, and scope Agent/file capabilities per host. | One sidebar displays local and remote Projects/Bots side by side with unified `Needs you` visibility. Requires zero Phase-1 server changes. |

## Refused in this design, with reopening conditions

- **Cross-machine federated Workers** (e.g., a local Bot spawning a Worker on
  the devbox, or mixed-host Projects): refused because it introduces remote
  callback tokens, distributed file ownership, and dual-sided reconciliation.
  Reopen only when a single Task routinely requires heterogeneous hardware
  Workers inside one timeline.
- **Hosted cloud relay and custom E2EE tunnels:** refused while direct corporate
  VPN, LAN, Tailscale, or SSH port forwarding reaches the server port. Reopen
  under the conditions in
  [../domain/open-questions.md](../domain/open-questions.md#browser-remote-access).
- **Automated SSH binary deployment / remote upgrade engine** (Orca
  `managed-server` style): refused because deploying a single static Rust binary
  plus a `systemd` unit to a few devboxes is far simpler than remote install
  locks, preflight probes, and rollback state machines. Reopen if managing
  dozens of ephemeral SSH hosts becomes routine.
- **Expanding standalone vanilla JS `app/remote/` to full parity:** refused to
  avoid maintaining two frontends; unify on `app/ui/`.

## Proof plan

When implementing each phase, verify at the boundary:

- **Headless build & service lifetime:** Linux binary compiles with zero Tauri/GTK
  dependencies and stays alive across idle intervals while preserving running
  `hc` terminals across `tearoom serve` restarts.
- **Auth & CSRF:** expired or replayed invites fail; revoked device tokens reject
  both HTTP and active WS connections immediately; mismatched `Host`/`Origin`
  POSTs are refused; expired WS tickets fail upgrade.
- **Transport parity:** HTTP routes preserve CLI `idempotency_key` semantics;
  SSE reconnects heal missed revisions via snapshot fetch; `/ws/terminal`
  delivers first paint, resize, input, and clean `detach()` without terminating
  the `hc` PTY.
- **Multi-host UI (`make check-browser`):** Phase-2 switching and Phase-3
  `Map<HostId, HostState>` routing never leak `(hostId, entityId)` state across
  hosts, and one unreachable host degrades cleanly without blocking local or
  other online hosts.
