---
type: architecture
title: Remote servers and multi-host clients
description: Deployment ownership, browser gateways, desktop multi-host clients, continuity invariants, and the acceptance boundary for peer communication between deployments.
tags: [architecture, remote, server, multi-host, pairing]
timestamp: 2026-12-17
---

# Remote servers and multi-host clients

## Deployment boundaries

The [product target](../product.md#deployment-and-access) separates two
connections. A client accesses a deployment. A deployment can also be a
peer of another deployment. Only the first connection exists today
([implementation status](status.md#known-open-gaps)).

```text
Phone client   ──────► Server deployment ◄────── Laptop client
      │                       │                         │
      │                ↕ peer messages                  │
      └──────────────► Laptop deployment ◄──────────────┘
```

Each remote client arrow requires its own pairing. Laptop access to its
local deployment uses IPC. A peer connection carries collaboration messages
only. Pairing a phone to the server grants no access to the laptop.
Use an existing LAN or private network such as a VPN or Tailscale for
reachability. A client that cannot reach a home shows it as unavailable.
It must never redirect a write to a different deployment.

Each deployment owns its Store, Bot homes, Projects, Tasks, files, Agent
credentials and local `hc` sessions. A computer may run both a client and a
deployment. A phone can access an always-on server without a laptop in the
path. A desktop-hosted endpoint still depends on that desktop running.

Keep connection details outside the four domain entities. Identify a target
by its home and immutable local ID. Display names, addresses and short
numbers such as `#1` can coincide or change. Keep drafts, cached reads,
pending writes, terminal attachments and reconnect state scoped to the
same home. Removing one pairing must leave the others usable.

**Desktop multi-host client (shipped for desktop).** The laptop pairs its local
IPC workspace alongside one or more remote `tearoom server` deployments, binding
each connection to a stable `workspace_id` at pairing. A changed address must
prove continuity; if a different Store appears at the same address (`409
Conflict`), the server and client block writes and require explicit re-pairing,
never replaying a draft or queued action into the replacement. Test the
[phone origin boundary](../domain/open-questions.md#browser-remote-access)
before committing to combined navigation on the web.

[Peer trust and delivery](../domain/open-questions.md#serving-beyond-one-machine)
remain open. No shared SQLite file, replicated Project, credential copying,
or remote Worker launch is required for that exchange.

### A Project with a remote Bot (proposal)

A Project lives on A and a participating Bot lives on B. Both deployments
apply their own rules. A decides who may post in the Project. B decides
whether to accept a request for its Bot. A remote membership references the
Bot by home and immutable ID. It does not create a second runnable Bot on A.

Limit the first exchange to one Project, one addressed Bot and text replies.
Authorize that direction explicitly on both homes. Reject other Projects,
Bot identities and revoked grants, including on retry. The grant conveys
no terminal, file, Task assignment or Worker authority.

1. A appends the original Record and durably records the intended delivery
   together. Network I/O stays outside the Store transaction.
2. B accepts the request once into its local inbox and wakes its Bot. Only
   the addressed context crosses the link. The Bot's home and credentials
   stay on B. Acceptance does not mean the Bot has answered.
3. A retrieves the reply, checks the peer, Bot and original request, and
   appends a new Record in Project order before acknowledging receipt.
   The original Record stays immutable. A can initiate both exchanges
   when B cannot open a connection back to A.

A timeout leaves delivery unconfirmed. Resend only if the receiving home
can deduplicate the original request ID. Otherwise keep the outcome unknown.
If A is offline, B can retain a reply but cannot assign a Project sequence
or declare it published. No client or other deployment silently takes over.
Orca's [remote group questions](https://github.com/stablyai/orca/blob/dae57c77e6d586f590a0672b16699cefe21e62d3/src/main/bots/bot-group-remote.ts#L169-L179)
carry the human's authority and are never resent. Tearoom must preserve
the actual sender when a Bot initiates an exchange. Transport, peer
authorization and recovery policy remain open.

## Headless server process topology (`tearoom server serve`)

For startup and pairing, see [Run a headless deployment](../operations/building.md#run-a-headless-deployment).

The headless gateway serves one workspace and supervises a separate local
`tearoom service` process. The service drives inbox delivery, Worker settlement,
and Wakes. The gateway and service use the local Store. The `hc` daemon owns
the PTYs, so closing a browser leaves the underlying Agent running. Browser
clients use the gateway for workspace operations and terminal attachment.
They never open SQLite or the `hc` socket directly.

### Crate and layer extraction

The Tauri-free workspace command handlers (`dashboard`, `bot_commands`,
`project_commands`, `task_commands`, `worker_commands`, `wake_commands`,
`runtime_commands`, `scoped_files`, `agent_discovery`, `blocked_panels`,
`cli_runner`, and `terminal_target`) live under `src/workspace/`, and the HTTP/SSE/WS
gateway lives under `src/gateway/`. `app/src/` delegates to them as a thin
Tauri IPC adapter, while the core `core`, `store`, `collab`, and `hc` modules
stay free of `tokio`, `axum`, and Tauri.

Because `src/main.rs` reserves top-level `tearoom serve` / `hold` /
`--hc-launchd` for the embedded `herdr-core` daemon, the headless HTTP/SSE/WS
gateway ships as the `tearoom server` subcommand (`tearoom server serve` and
`tearoom server pair`) inside the single `tearoom` binary, statically
cross-compilable for `x86_64-unknown-linux-musl` with zero Tauri, GTK, or
WebKit dependencies:

- `tearoom server serve` embeds `app/dist/` via `build.rs` (or serves
  `--ui-dir`), defaults `TEAROOM_IDLE_SECS=0` so `tearoom service` stays alive
  24/7 while resting Bot panels still release on idle, and supervises service
  liveness when `tearoom.sqlite` exists.
- Linux `PATH`/shim Agent discovery in `src/workspace/cli_runner.rs`
  includes `~/.local/bin`, `~/.cargo/bin`, `/usr/local/bin`, `/usr/bin`, and
  `/bin` without requiring a GUI login shell, and desktop-only actions
  (`*_files_open`, `remote_*`) are gated by `transport.capabilities` and
  refused over HTTP.

## Connection and transport layer

The [headless router](../../src/gateway/mod.rs) exposes three channels.

| Channel | Responsibility |
|---|---|
| HTTP JSON (`/api/rpc/{command}`) | Workspace operations and attachment uploads. Retry semantics belong to each command. |
| SSE (`GET /api/events`) | A revision signals clients to refresh authoritative state. It carries no entity IDs or durable messages. |
| WebSocket (`/ws/terminal`) | Live terminal attachment via the local `hc` socket. |

### Terminal WebSocket bridge

`src/hc/attach.rs` already provides framed `PanelStream` attach (`first paint` +
scrollback + ordered live VT bytes, plus `write`, `resize`, `focus`, and
`detach`):

- On WS upgrade, `tearoom server serve` resolves the target `(project, bot)` or `worker`
  panel and opens a `PanelStream`.
- Binary WS frames carry raw VT output (server -> client) and keystrokes
  (client -> server). JSON text frames carry `resize(cols, rows)` and
  `focus(bool)`.
- Closing the WebSocket calls `PanelStream::detach()`, leaving the underlying
  `hc` terminal running.
- **Multi-viewer policy (settled in Phase 1a):** attaching over `/ws/terminal`
  and resuming browser visibility (`!document.hidden`) call `stream.focus(true)`
  (with `TerminalDrawer` refitting dimensions), while hiding the tab calls
  `stream.focus(false)`. All attached viewers share live read/write observation.

### Unified frontend transport

The shared [transport](../../app/ui/src/ipc/transport.ts) uses local IPC in
Tauri and same-origin HTTP in a browser. Both the desktop-hosted endpoint
and the headless gateway serve the React bundle. Their permissions differ
([browser access](../reference/app.md#browser-remote-access)).

## Pairing, authentication, and security boundary

Exposing full Bot, Worker, and terminal operations grants OS-user
shell-equivalent capability on the server host. The headless gateway stores
per-device credentials separately from the desktop's browser pairing store.
See [desktop browser access](../reference/app.md#browser-remote-access) for device lifetime and disconnect controls.

1. **One-time invite (`tearoom server pair`):** running `tearoom server pair` on the server
   (without restarting `tearoom server serve`) generates a strong random single-use
   invite token (default 2-minute TTL, stored only as a SHA-256 hash) and prints both a
   pairing URL and a terminal ASCII QR code.
2. **Redeem (`POST /api/pair`):** a computer or phone browser redeems
   the invite once. The invite is burned immediately and exchanged for a
   persistent, per-device token (stored hashed on disk with device label,
   creation time, and last-seen timestamp). Any device can be listed or revoked
   immediately via `tearoom server pair list` and `tearoom server pair revoke <id>`.
3. **Request & WS auth:**
   - Desktop-hosted browser RPC and event requests check a supplied
     `X-Tearoom-Workspace-Id` against the current Store and return `409` with
     the observed ID on mismatch. Headless browser clients use
     `HttpOnly; SameSite=Strict` session cookies paired
     with `Host`/`Origin` validation against CSRF. Headless gateways name
     cookies by advertised scheme and port so pairing or logging out on
     one port preserves the other session. HTTP 7761 and HTTPS 443 retain
     their original names. On other ports, pair again after upgrading and
     revoke obsolete grants through `pair list` and `pair revoke`. Browsers
     send matching cookies across ports. Use distinct hostnames when
     services do not share trust.
   - Bearer clients redeem invites with `POST /api/pair` (`mode: "token"`),
     send `Authorization: Bearer <device-token>` plus
     `X-Tearoom-Workspace-Id: <workspace_id>` on every HTTP RPC, SSE, and
     ticket request (returning `409 Conflict` with the observed `workspaceId`
     if a different Store now sits at that address), and exchange the Bearer
     token for a short-lived (30-second), single-use WebSocket ticket
     (`POST /api/ws-ticket`) before upgrading `/ws/terminal`, keeping
     long-lived tokens out of URLs and access logs. Active `/ws/terminal`
     sessions re-check device validity and close with WebSocket code `4001`
     (`Device revoked`) immediately upon revocation.

### State machine and invariants

- **Gateway shutdown.** Before waiting for HTTP connections to drain, the
  [server](../../src/cli/server.rs) ends all [event streams](../../src/gateway/events.rs).
  A browser may stay open through a restart. Closing a stream releases its
  subscription even if no further changes occur.
- **Desktop listener.** Adding a device reuses the active address. Canceling
  an invitation preserves paired devices and stops an unused listener.
  A normal quit preserves configuration, but startup restores listening only
  with a valid grant. **Disconnect all** revokes every grant and removes the
  configuration. Disconnecting one device preserves other grants and any
  pending invitation. With neither left, the listener stops. A browser logout
  alone can leave an active listener with no grants.
- **Desktop continuity guard (`HostRuntime` in `app/src/hosts/client.rs`):**
  each paired host's in-memory continuity state is `unverified`,
  `Verified { origin }`, or `Mismatch { observed }`. Any `409 Conflict` from
  HTTP RPC or `/api/ws-ticket` pins `Mismatch` and blocks subsequent writes and
  terminal attaches until the user removes and re-pairs the host. Any `401` or
  transport error clears cached `Verified` state so the next check re-proves
  identity. A late health check cannot clear a mismatch. Responses from a
  previous pairing cannot update its replacement.
- **Desktop directory status (`HostDirectoryEntry` in `app/ui/src/state/hostDirectory.ts`):**
  each paired host transitions across `loading`, `online`, `offline`,
  `revoked` (`401`), and `mismatch` (`409`). Only `online` hosts appear as
  writable creation targets; `offline`, `revoked`, and `mismatch` hosts surface
  status in plain text while leaving Local and other paired hosts unaffected.
  Local desktop preferences (`theme_update`) always route to `local`.

**Network binding defaults.** [`tearoom server serve`](../../src/cli/server.rs)
listens on `127.0.0.1:7761` by default. The advertised origin defaults to
HTTP at the bind address. Use `--bind` to select a reachable interface or
forward the loopback listener. Use `--advertise` when the client-facing
origin differs. Addresses outside the server's loopback, private and
link-local checks require `--allow-public`.

## Phased delivery

These phases cover client access only. The peer exchange has a separate
acceptance test below.

| Phase | Scope | User-visible outcome |
|---|---|---|
| **Phase 1a: Headless `tearoom server` + unified Web UI (shipped)** | Extracted Tauri-free `src/workspace/` & `src/gateway/` modules (folded into the unified `tearoom` binary as `tearoom server`), HTTP RPC + SSE doorbell + `/ws/terminal` gateway, durable `.serve-pairings.sqlite` (`tearoom server pair`), `TEAROOM_IDLE_SECS=0` 24/7 service mode, and shared transport and browser pairing in `app/ui/`. | Devbox runs 24/7 with zero Tauri/GTK deps; browsers can control the devbox and attach to live `hc` terminals while the laptop sleeps. |
| **Phase 1b: Mobile polish, workspace identity & legacy cleanup (shipped)** | Persisted stable `workspace_id` in `workspace_settings` and exposed it on authenticated `/api/session` and `/api/pair`, added touch terminal keybar and `visualViewport` refit in `app/ui/`, and retired the standalone `app/remote/` prototype. | Phones get unified `app/ui/` with touch terminal controls over the same gateway, and Store continuity is ready for Phase 2 clients. |
| **Phase 2: Independent connections (shipped for desktop)** | Pair remote `tearoom server` deployments from the desktop app (`app/src/hosts/`), pin `workspace_id` continuity (blocking writes on replacement/revocation), proxy RPC and `/ws/terminal`, and switch between Local and paired servers cleanly. | The desktop app can drive both its local workspace and paired always-on servers without leaving the app. |
| **Phase 3: Combined navigation (shipped for desktop)** | Combined multi-host navigation in `app/ui/` (`hostDirectory.ts`, `useWorkspace.ts`, `WorkspaceRail.tsx`, `RailMultiHost.tsx`, `createModal.tsx`): merges home-qualified Bots, Projects, and `Needs you` across Local and paired servers without a permanent host switcher, scopes drafts/tabs/terminals by home, shows unavailable homes in text, and asks for a target machine on creation only when context is ambiguous. | Click any Bot, Project, Task, or `Needs you` item to jump straight to its home deployment; unambiguous creation (such as a Task inside a Project) never asks for a machine, while ambiguous creation asks inline. |

## Refused in this design, with reopening conditions

- **Multiple writers assigning Project sequence numbers** would conflict
  with [single-home ownership](../product.md#deployment-and-access). Revisit
  only if disconnected deployments must independently publish to one Project.
- **Cross-machine Worker launches** remain deferred under the
  [execution boundary](../domain/open-questions.md#serving-beyond-one-machine).
- **Multi-hop routing, hosted relay and custom tunnels** are deferred under
  the [network access decision](../domain/open-questions.md#browser-remote-access).
- **Database replication and automatic home election** are out of scope.
  Revisit only if the product requires another machine to take over writes
  while a home is unavailable.
- **Automated SSH binary deployment / remote upgrade engine** (Orca
  `managed-server` style): use the [host service manager](../operations/building.md#run-a-headless-deployment)
  for a few machines. This avoids remote install locks, preflight probes
  and rollback state machines. Reopen if managing
  dozens of ephemeral SSH hosts becomes routine.
- **Expanding standalone vanilla JS `app/remote/` to full parity:** refused to
  avoid maintaining two frontends; unify on `app/ui/`.

## Proof plan

**Server and laptop (design target).** Create Project `#1` on both. From
the phone, post a different message to each. From the laptop client, reply
in the server Project and verify the reply on the phone. Put the laptop to
sleep. The phone can still post to the server and reach its Bots. A request
for a laptop Bot stays visibly unresolved. A write aimed at the laptop must
never land on the server's Project `#1`. Wake the laptop and verify both
histories from the phone. Revoke one client grant, then replace the
workspace at its old address. Verify the client cannot send an old draft
to the replacement and the other connection still works.

**Client-free round trip (design target).** Connect two independently running
deployments A and B. Close the phone and computer clients. Have a Bot on A
send a message to B and a Bot on B reply. Reopen a client and verify the
origin and reply in the intended conversations, with no manual forwarding.
Repeat with the same local Project number on each side. Disconnect B and
verify that A remains usable and never reports an unconfirmed delivery as
successful. Drop the acknowledgment after A stores a reply, then reconnect.
Verify one reply in A's Project and no second Bot wake from replay. Repeat
with the deployments' roles reversed.

Client access checks:

- **Headless build & service lifetime:** Linux binary compiles with zero Tauri/GTK
  dependencies and stays alive across idle intervals while preserving running
  `hc` terminals across `tearoom server serve` restarts.
- **Auth & CSRF:** expired or replayed invites fail; revoked device tokens reject
  both HTTP and active WS connections immediately; mismatched `Host`/`Origin`
  POSTs are refused; expired WS tickets fail upgrade.
- **Transport parity:** HTTP routes preserve CLI `idempotency_key` semantics;
  SSE reconnects heal missed revisions via snapshot fetch; `/ws/terminal`
  delivers first paint, resize, input, and clean `detach()` without terminating
  the `hc` PTY.
- **Multi-host UI.** Test identical names and IDs, an unsent
  draft, delayed responses, reconnect and revocation on one host. Confirm
  the other host's state and permissions are unchanged. Repeat the journey
  with two live deployments. Controlled IPC alone cannot prove routing.
