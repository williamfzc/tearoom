---
type: log
title: Change log
description: Dated record of product decisions and structural changes, newest first.
tags: [log, history]
timestamp: 2026-12-12
---

# Change log

## 2026-12-22 — Add Phase 1 MCP Apps (SEP-1865) stdio server and embedded Board

Added `tearoom mcp` ([architecture/mcp.md](architecture/mcp.md)) so Tearoom's
Board, Task inspector, and `Needs you` queue can render inside AI host panels
while keeping Bots, Workers, Wakes, and the Format-6 Store unchanged. Existing
Tauri desktop and `tearoom server` browser shells remain intact over the shared
`app/ui/` codebase.

**Choice:** expose a minimalist 4-tool MCP surface (`open_board` and `cli_info`
for the host model; app-only `tearoom_rpc` and stateless `tearoom_poll` for the
UI), sink
transport-neutral RPC dispatch and `DbWatcher`/`WorkspaceChangeHub` into
`src/workspace/`, build a separate self-contained `app/dist-mcp/index.html`
excluding `@xterm/xterm` and bundled webfonts (leaving `app/dist/` and release
packaging untouched), and render `McpShell` with host-driven SEP-1865 theming
and `terminalAccess={false}`.

**Refused:** duplicating `tearoom` CLI CRUD as model-facing MCP tools,
importing `src/gateway/` from `src/mcp/`, embedding a second copy of
`@xterm/xterm`, or reusing persistent `/#invite=` cookies for local terminal
jump-outs.

**Reopen:** when dogfooding shows a need for reverse context linkage
(`updateModelContext` / `sendMessage`), non-CLI hosts (e.g. Claude Desktop
without shell access), Phase 2 S5 loopback PTY jump-out, or Phase 2 S11
server-side multi-host aggregation.

## 2026-12-12 — Separate deployment communication from client access

[Product scope](product.md#deployment-and-access) now includes communication
between deployments, with one home per Project and per Bot. Phone and laptop
clients connect directly to each home. Combined navigation replaces a
mandatory server switcher. [Network reachability](domain/open-questions.md#browser-remote-access)
stays outside Tearoom.
The [acceptance test](architecture/remote-servers.md#proof-plan)
requires a round trip with all clients closed. Cross-host execution remains
a [separate decision](domain/open-questions.md#serving-beyond-one-machine).

## 2026-12-10 — Drop per-harness model and effort pickers in favor of direct launch commands

Maintaining per-CLI model cache parsers (`claude`, `codex`, `trae`, `pi`,
`opencode`, `agy`), live stdout probes, and per-harness `--effort`/`--thinking`
flag tables introduced brittle harness coupling that drifts across CLI versions
and duplicated what `herdr` / `herdr-core` already delegates to raw launch
commands and templates.

**Choice:** reverse the 2026-12-06 model-picker and 2026-12-09 effort-picker
additions: remove `agent_models.rs`, `agent_model_probe.rs`, `agent_models`
IPC/RPC, `ModelPicker.tsx`, and `EFFORT_SPECS`, and expose the `Launch command`
textarea directly in `BotForm.tsx` alongside the Agent/`herdr-core` template
selector and **Test readiness** probe.

**Refused:** continuing to reverse-engineer per-CLI model caches or effort flag
conventions outside `herdr-core`.
**Reopen** if `herdr` or `herdr-core` introduces a harness-neutral capability
contract for models or reasoning levels.

## 2026-12-10 — Ship Phase 1a headless tearoom-server and unified Web UI transport

Implemented Phase 1a of [remote-servers.md](architecture/remote-servers.md) in a
new Tauri-free `server/` (`tearoom-server`) crate and unified `app/ui/` behind
`WorkspaceTransport`, verified both locally and live on Debian Linux x86_64.

**Choice:** ship the headless gateway as the `tearoom-server` binary (avoiding a
collision with `src/main.rs`'s `tearoom serve` dispatch to embedded
`herdr-core`), store durable per-device credentials in
`<workspace_root>/.serve-pairings.sqlite`, disable `tearoom service` idle
auto-exit with `TEAROOM_IDLE_SECS=0` while preserving resting Bot panel release,
detect cross-process SQLite/`hc` changes for SSE `/api/events` via a persistent
read-only `PRAGMA data_version` watcher + panel fingerprint, and settle
`/ws/terminal` multi-viewer focus on `focus(true)` at attach/tab-resume.

**Refused:** adding `tokio`/`axum` to the synchronous `tearoom` crate, splitting
a separate collaboration pump from `tearoom service`, or expanding `app/remote/`.

**Reopen:** when moving to Phase 1b (responsive mobile layout and retiring
`app/remote/`) or Phases 2–3 (desktop host switcher and multi-host rail).

## 2026-12-10 — Isolate persistent per-`(Task, Bot)` side-thread sessions from Direct Chat

Routing Task comments (`task note`), Task assignment handoffs, and Task-bound
Wake firings into each Bot's single direct Project session mixed unrelated Task
conversations into Direct Chat and forced sibling Tasks to share one context
window.

**Choice:** reverse the 2026-12-05 Format-6 refusal of `(Task, Bot)` sessions
and introduce isolated per-`(Task, Bot)` side-thread sessions inside the
existing four-entity model (`a3c3d34`; canonical runtime contract in
[collaboration.md](architecture/collaboration.md#one-hc-session-per-project-bot-or-task-bot)).
Additive Format-6 runtime tables (`active_task_bot_panels`, `task_bot_inbox`,
`task_bot_knocks`, plus `workers.caller_task_id`) back scoped mailboxes,
10-minute independent idle release (`TEAROOM_TASK_IDLE_SECS`), immediate
teardown on Task delivery/cancellation, and `task inbox` / `task restart` /
`task new-session` commands without adding a fifth entity or reviving Task
rosters.

**Refused:** adding a fifth `Thread` entity, reviving Task Bot rosters or nested
Task Rooms, or keeping Task discussions multiplexed inside Direct Chat.

**Reopen:** if multi-Task workspaces show per-`(Task, Bot)` terminals creating
excessive process/memory overhead that idle release cannot contain, or if real
workflows require cross-Task conversational continuity inside one shared Bot
session.

## 2026-12-09 — Specify headless tearoom serve and multi-host client architecture

Documented the proposed [remote-servers.md](architecture/remote-servers.md)
architecture for running Tearoom on always-on servers (`tearoom serve`) and
connecting both phone browsers and multi-host desktop clients directly.

**Choice:** adopt `Host-as-Workspace` — each host owns an independent Format-6
Store and `hc` daemon, paired via durable per-device tokens (`tearoom pair`)
over standard HTTP JSON + SSE doorbell + `/ws/terminal` `PanelStream` bridging,
and unified on `app/ui/` through a `WorkspaceTransport` abstraction across
three delivery phases.

**Refused:** cross-machine federated Workers, hosted cloud relays with custom
E2EE tunnels, automated SSH binary deployment/rollback engines, and expanding
standalone vanilla JS `app/remote/` to feature parity.

**Reopen:** when direct private-network/VPN/SSH-tunnel access cannot reach
servers, when single Tasks routinely require heterogeneous multi-machine Workers,
or when managing many ephemeral SSH hosts makes manual binary + `systemd`
deployment a bottleneck.

## 2026-12-09 — Resume from the Task

The owner chose [Task-based recovery](architecture/collaboration.md#resume-from-tasks)
as the default. The earlier Plan convention duplicated the Task's status and
progress, which could send a fresh Bot back to stale instructions. Reopen the
decision when an interrupted run exposes a concrete gap in Task-based
recovery. Bot instructions and the startup reminder now point to Tasks.
The desktop removed its dedicated Plan menu and shows earlier Plan messages
in the transcript.

## 2026-12-09 — Separate Task Workers tab and shared third-pane file preview

The Task Side Peek now splits execution from conversation into three tabs
(**Activity** | **Workers** | **Files**), and shares the right-hand third pane
between live terminals and file previews.

**Choice:** move all active and settled Worker runs into the **Workers** tab
(with a live dot on the tab while active, click-to-open terminal rows, and
expandable settled reports + collapsed diagnostics), keep only a blocked/errored
**Needs you** strip above tabs, and keep **Activity** focused on human/Bot
comments, status changes, and handoffs. Reuse the resizable third pane for both
terminals and file previews (`FilePreviewDrawer`) instead of squeezing HTML,
Markdown, and code previews inside the narrow Task Peek column. Supersedes the
2026-12-08 decision that kept settled Worker runs inline inside **Activity**.

## 2026-12-09 — Pair a phone browser with the desktop

The desktop issues a one-click QR code and URL that pairs a phone browser in
one scan (no separate approval code). The phone view shares existing workspace
operations and leaves execution on the Mac. The owner chose same-network
pairing and removed the initial automatic Quick Tunnel. An owner-managed HTTPS
address remains available for off-network access. Reopen a hosted approach
under the conditions in [open questions](domain/open-questions.md#browser-remote-access).
The [desktop contract](reference/app.md#browser-remote-access) owns pairing behavior.

## 2026-12-09 — Retire the native iOS target

The desktop crate no longer carries a separate iOS entry point or build
configuration. The pre-Format-6 LAN contract remains linked from historical
evidence. The open phone use case is now
[browser remote access](domain/open-questions.md#browser-remote-access).

## 2026-12-08 — Finish the React desktop renderer cutover

The desktop now has one React renderer over the Vite bundle. Deleted the last
vanilla ES modules (`app/ui/*.js`), the `mountLegacyView` / composer transition
hosts; every surface that the coordinator still
mounted imperatively is a React feature again.

**Choice:** keep the browser suite as the regression oracle and let React
reconciliation replace the old full-subtree rebuild, so a poll refreshes Task
data without recreating a focused composer. The oracle changed in one place to
state that behavior instead of the stale title it used to assert. The Activity
timeline regained its legacy contracts in the port: collapsible long messages
and Worker reports, `from → to` status lines, mention routes, reply references,
wake and quiet badges, and collapsed diagnostics.

**Refused:** keeping any parallel vanilla path or a second Task meta/edit
implementation; the Task peek composes the existing status/assignee controls.

`pnpm typecheck`, `pnpm build`, `make check`, and `make check-browser` pass.
Native acceptance in the shipping WebView (overlay titlebar, live terminal
attach, real CJK IME, recovery controls) remains open in
[status.md](architecture/status.md#known-open-gaps).

## 2026-12-08 — Start the desktop renderer cutover

The [desktop frontend](architecture/desktop-frontend.md) now builds one offline
renderer with pnpm and Vite. The first migration checkpoint introduces a typed
Tauri boundary, React-owned workspace surfaces, and package-managed TipTap and
xterm. It also replaces the desktop typography and palette with the shared
tokens defined in the architecture. The status page tracks the remaining
imperative hosts and acceptance evidence.

## 2026-12-08 — Make Activity the canonical Worker history

The Task Side Peek exposed the same Workers in the expandable Workers drawer,
the live Activity footer, and the durable Record stream. Settled runs and raw
process diagnostics crowded out Goal, Progress, and owner decisions.

**Choice:** remove the Workers toggle, drawer, Past runs list, and duplicate
timeline live footer. Show only pending/launching/running Workers in one compact
top bar with activity, elapsed time, terminal/stop controls, and any blocked
terminal action. Keep every spawn, transition, and settlement in Activity:
successful reports remain readable and expandable, failed or empty endings get
one concise line, and exit/signal/tail evidence stays under **Diagnostics**.
Project-level Needs-you aggregation still retains lost and unconfirmed review.

**Refused:** maintaining a second settled-Worker list or showing raw exit and
terminal output inline in the primary Task hierarchy.

## 2026-12-07 — Durable causal Task event log and timeline visibility

Comparing Tearoom's Task timeline against Orca's `item_events` exposed missing
durable audit links: `create_task`, `update_task_*`, `stop_worker`, and Worker
start transitions wrote no Records; `task_note`, `worker_done`, and Wake-driven
`task_status` transitions enqueued `bot_inbox` rows without recording which
Bots were actually woken (`woke`); and the desktop timeline hid `from → to`,
read `worker_done.state` instead of `ending`, and collapsed timestamps to coarse
relative buckets (`1d`).

**Choice:** commit every Task lifecycle and wake event atomically inside the
existing Format-6 `task_records` stream (`task_created`, `task_updated`,
enriched `task_status`, `worker_spawn`, `worker_started`,
`worker_stop_requested`, `worker_done`, and `task_note` with exact `woke`
recipients) and surface day-grouped `HH:MM` timelines, collapsible Worker
briefs, causal `woke` badges, live running Worker cards, and board-level latest
activity ([collaboration.md](architecture/collaboration.md#durable-task-event-log-and-causal-audit)).

**Refused:** adding a separate activity-log table or side JSONL stream, or
writing noisy periodic knock-retry ticks into `task_records`.
**Reopen** a cross-Task Project-wide timeline view only if per-Task timelines
plus board-level latest activity prove insufficient during daily multi-Task use.

## 2026-12-07 — Align `herdr-core` compatibility, custom CLI onboarding, and Wake routines

Comparing Tearoom against real daily multi-Agent workflows in Orca (`opencode`
lead Bots, `agy` supervisory Bots, high-volume Claude Workers with per-run
`--model` overrides, and daily/periodic cron routines with `runsIn: new`
isolation) alongside a source audit of embedded `herdr-core` surfaced two
avoidable blockers:

1. **Unused `herdr-core` compatibility & rigid CLI onboarding:** Tearoom locked
   automated knocks to `if: "idle"` (blocking OSC 7501 CLIs like `agy` that rest
   in `done`), wrapped Bot `argv[0]` in `/usr/bin/env` (bypassing `hc`'s native
   `~/.config/herdr-core/templates/*.md` `ready: quiet`/`submit`/`paste_gap_ms`
   support), left non-OSC launch-with-prompt Worker exit settlement
   unimplemented, omitted `opencode` discovery/plugin support, and lacked
   `worker spawn --model` passthrough and a CLI readiness probe.
2. **Underpowered Wakes for daily routines:** requiring hand-crafted
   `project send --json` payloads with raw second intervals, waking only shared
   `(Project, Bot)` sessions (polluting main threads and spending LLM turns on
   healthy no-op runs), and lacking `pause`/`resume`/`trigger` controls made
   daily routines far weaker than Orca Automations.

**Choice:**
- Align directly with `herdr-core` and define three official CLI onboarding
  tiers ([agent-integration.md](reference/agent-integration.md#onboarding-custom-models-and-unsupported-clis)):
  (1) native/plugin OSC 7501 supporting both `idle` and `done` knocks (adding
  `opencode` discovery + `skill --opencode-plugin` / `--osc-adapter` and
  `agent probe`); (2) zero-adapter `{prompt}` launch-with-prompt exit-settled
  Workers plus `worker spawn --model` passthrough; (3) opt-in `hc` template
  (`ready: quiet`) support for non-OSC interactive Bots by removing Bot
  `/usr/bin/env` wrapping.
- Upgrade Wakes without adding a fifth entity
  ([wakes.md](architecture/wakes.md), [cli.md](reference/cli.md#wakes)): add
  5-field `cron` + IANA `tz`, add an isolated one-shot `worker` target with
  quiet-by-default `notify` (`on_failure`), add Record-backed
  `pause`/`resume`/`trigger` controls, expose first-class `tearoom wake` CLI
  commands, and add a desktop Wakes projection view.
- Record all newly aligned items as open implementation gaps in
  [status.md](architecture/status.md#known-open-gaps) before code changes begin.

**Refused:** adding a fifth `Automation` entity or side JSON ledger,
screen-scraping terminal output to guess Agent state, building an external
event bus or webhook listener, and multi-machine remote execution (explicitly
deferred for now).
**Reopen** multi-machine remote execution when single-machine Bot/Worker/Wake
workflows are proven end to end; reopen full RFC 5545 RRULEs only if 5-field
`cron` + `tz` cannot express a recurring schedule.

## 2026-12-06 — Decouple Bot direct chat from Projects and add Task assignees

Owner review of the live desktop window and comparison with Orca surfaced two
structural noise sources: (1) Projects exposed Bot badges and a redundant
`Chat` tab even though direct conversation belongs to the Bot itself (with
cross-project dispatch), and Bot pages showed Project membership lists; and (2)
the Task Side Peek felt sparse while lacking a clear wake target for Task
comments.

**Choice:** keep the four-entity model (`Bot`, `Project`, `Task`, `Worker`) and
preserve implicit routing beneath the UI: give every Bot an implicit direct
Project (`projects.direct_bot_id`, hidden from user Project listings) so clicking
a Bot in the rail opens its direct cross-project Chat (with `Settings` in a
decoupled modal) and clicking a Project opens pure grouped Tasks (zero Bot
badges, zero Chat tab). Add GitHub-Issue-style `task_assignees` (`Task.assignees`,
auto-assigned when a Bot creates a Task or spawns a Worker) so `task note`
wakes all assigned Bots plus any explicit `@mention` on their direct sessions,
alongside Task-scoped `--to @owner` decision cards and a unified chronological
Timeline inside Task Side Peek.

**Refused:** adding a fifth top-level entity for Bot chats or forcing users to
explicitly `@`-mention a Bot on every Task comment.
**Reopen** if real-Agent workflows need explicit multi-Bot Project chatrooms
surfaced directly inside the desktop window alongside Bot direct chat.

## 2026-12-06 — Add local Model picker, Role editing, and smooth real-use Agent loop

Owner testing of the running desktop window surfaced real-use friction in Bot
setup and Chat control: creating or editing a Bot only exposed raw command argv
with no local Model picker or Role (`SOUL.md`) field, 1-Bot Projects hid
**Manage Bots** even when multiple Bots existed, multi-Bot Projects lacked
1-click target `@Bot` chips and risked quiet notes, **Chat** gave no live
working indicator before a Bot replied, and offline terminals opened onto a
blank void.

**Choice:** extend `available_agents` (`app/src/agent_discovery.rs`) to read
locally installed Agent configs and model caches (`pi`, `codex`, `claude`,
`agy`), unify Bot creation and editing behind a shared Agent/Model/Role form
(`app/ui/bot-form.js`) keeping raw command argv under **▸ Advanced**, expose
**Manage Bots** whenever >1 Bot exists in the workspace, default multi-Bot
composers to the first Bot with 1-click `@Bot` chips, show a calm inline
`@Bot is working…` / `Waking @Bot…` status row in Chat, and show a helpful hint
in unstarted terminal drawers.

**Refused:** hardcoding a remote model catalog or running blocking subprocess
probes during modal open; discovery uses existing local CLI configs/caches and
keeps custom model entry available.
**Reopen** if future Agent CLIs add a fast local `--list-models` cache that
static config reading misses.

## 2026-12-06 — Strip desktop UI to minimalist batch-dispatch main loop

Owner review found the desktop still carried too much premature surface chrome
— search/filter bars, stacked cards, avatars, sequence badges, Activity logs,
Task note docks, inline Bot file editors, and a forced first-run Bot gate —
that got in the way of the primary batch-dispatch loop (**Chat** to direct the
lead Bot, **Tasks** to scan progress, and **Task Side Peek + Terminal** to
inspect outcomes or intervene). CLI and backend capabilities remain beneath the
interface.

**Choice:** remove forced onboarding so the desktop launches directly into an
empty Project/Bot home inviting on-demand **New Bot** and **New Project**; slim
the rail to flat **Projects** + footer **Bots**; compress the Project header to
one row (`Tasks | Chat`, quiet Bot terminal trigger, `⋯` menu); replace
filtered/tagged card stacks on **Tasks** with flat hairline status groups
(`Done` collapsed by default when active tasks exist); strip **Chat** down to
author name + Markdown + slim inline Task links + asks + active Wake bar +
composer; strip **Task Side Peek** to **Status** + **Source** (`Main chat`
jump), conditional **Outcome** (omitted when empty), and direct **Workers**
controls (duration, `>_`, **Stop**, diagnostic tail); and narrow the **Bots**
page to Bot switcher, **+ New Bot**, name, command, **Save**, **Delete Bot**,
and member Projects.

**Refused:** adding onboarding wizards or exposing low-frequency CLI admin
panels (`Copy CLI link`, `Open files`, `Bot files`, manual `Spawn worker`,
`Activity` audit log, `task_note` dock) on primary desktop surfaces before real
batch-dispatch usage demands them.
**Reopen** any hidden surface individually only when real Agent batch-dispatch
workflows hit a concrete missing action in the desktop window.

## 2026-12-06 — Attention-first Tasks overview, calm rail, and 3-zone Task Side Peek

Benchmarking against Codex Desktop, Cursor Agents, Conductor, and Linear plus
an owner walkthrough exposed two readability and flow problems: a Project with
ongoing work read as a chat log instead of showing what is in progress, waiting,
and closed; and the Task Side Peek stacked competing disclosures while hiding
Worker reports, `status_note`, and `blocked` terminal actions, the terminal
drawer covered the workspace, and the 3-second poll dropped expanded previews.

**Choice:** keep the four-entity model and three-layer architecture while making
attention and task state scannable: slim the left rail to live `Needs you`
triage + flat `Projects` + quiet `Bots` (revealing matching Tasks on search);
reopen `Tasks | Chat` as a first-class header switcher (defaulting to `Tasks`
when a Project has Tasks, `Chat` when empty); render `Tasks` as collapsible
grouped status cards (`Needs you`, `In progress`, `Waiting` with `status_note`,
`To do`, `Delivered` with `Show N more`, `Canceled`) with relative timestamps;
focus Task Side Peek into three zones (`1 of N` prev/next bar + hero, 2-row
**Status** + **Chat** source back-link card + **Outcome** with Agent
provenance, latest `worker report`, and deliverables, and **Workers** with
durations | **Activity** tabs + docked bottom note composer, with **Edit
details** / **Delete Task** in `⋯`); render Markdown (`## Plan`, headings,
checklists, bold, links) and `Enter`-to-send in a flush Thread composer; keep
creation forms in modal overlays; preserve expanded previews and disclosures
across polls; make the desktop terminal a flex Split View with macOS
traffic-light clearance; and show the Bot page's active attention summary.

**Refused:** adding a persisted Inbox/Triage entity, duplicating nested Project
Task trees in the rail, or keeping permanent stacked accordion folds inside the
Task Side Peek.
**Reopen** if single-Project workspaces show owners preferring Chat-first over
Tasks-first even when Tasks exist, or when real-Agent runs show high-volume
workspaces needing dedicated inbox filtering or inline Task field editing.

## 2026-12-06 — Make the Bot conversation the front door

The first Format-6 work window still buried the conversation. The Project header
competed with a New-task button and management actions, messages read like a
log, and nothing told the owner where to type; the first thing a fresh window
showed after setup was an empty center. A design pass proposed a fuller window,
but the concept skipped the first-run and board states and added semantics the
data model does not have.

**Choice:** a 1-Bot Project is presented as the direct chat with that Bot. The
header names the Bot and says **Direct chat**, Thread records carry an author
avatar and name, a Bot message naming a Task renders a **Task card** with that
Task's state, and the composer is docked with its recipient and **Send** in one
row and focused on arrival. An empty Thread names the Bot. Task cards open the
Side Peek; closing it restores focus to the Task card or rail row that opened
it. **New task** moved off the header into the Project menu and the Task board.
The Task peek orders needs, description, and deliverables before collapsed
**Workers** and **Activity** folds.

**Refused:** a separate Chat entity or route; a primary New-task button in the
Project header; and showing an owner ask inside a Task's peek before an
ask↔Task link exists. **Reopen** when real use shows owners still cannot find
how to start talking, or when Task work needs the board visible beside the
conversation.

## 2026-12-06 — Cut the desktop to one work window

The Format-6 desktop still opened on Bot configuration, then required a second
Project step, and kept the Project's Thread and Tasks in tabs beside a header
crowded with CLI, file, membership, and delete actions. The owner could finish
each action but not see one clear path from a request to a checked result.

**Choice:** one work window. A single setup screen pre-fills a Bot from detected
Agents and, on one explicit **Create Bot and Project** confirmation, saves the
Bot and its first Project and lands in the Thread. The rail is the only
hierarchy: each Project expands into its active Tasks and **All tasks**, and the
Task board is a view reached there. The Project header reduces sessions to
compact avatars with observed status dots and moves management into one menu;
the Thread's composer is docked and names its recipient; a message naming a
Task (`#number`) links to that Task. The Task Side Peek orders live decisions and
deliverables before Workers and activity.

**Refused:** a second configuration landing after Bot creation, a permanent
second sidebar, and keeping the Thread | Tasks tab strip as a second primary
navigation. **Reopen** when real journeys show the rail hierarchy failing to
scale or the Thread without a board tab hiding work the owner needs.

## 2026-12-06 — Define the Tearoom self-development journey

See the [completion standard](product.md#completion-standard),
[Worker context delivery](product.md#conversation-push-hook-delivery-and-runtime-policy),
and [Agent-facing interfaces](product.md#interfaces-app-and-cli).

## 2026-12-06 — Cut the code over to Format 6, and Needs you gets one owner

The code caught up with the 2026-12-05 decision in two milestones on `main`:
the main Rust crate (`a748613`), then the desktop (`app/`), which now reads the
same Store and writes through the same CLI. The Room, Direct Room, and
delivery modules are gone from `app/src` and `app/ui`; the Progressive Side
Peek drills down Project → Task → Terminal (Bot, Worker, or running Wake); and
the standalone Bot Chat view is retired because a 1-Bot Project is the direct
chat.

The Milestone 2 review found the two faces drifting apart and settled each
dispute in the page that owns the decision:

- **Needs you has one projection and three reasons.** The CLI and the desktop
  each derived "needs you" on their own, in different vocabularies: the CLI
  printed `unknown` for `unconfirmed`/`lost` Workers and for silent panels and
  labeled exhausted knock retries `blocked`; the desktop never flagged such a
  Worker at all; [cli.md](reference/cli.md) disagreed with
  [product.md](product.md#desktop-workspace). **Choice:** the three sources in
  product.md stand — `ask`, `blocked`, `attention` — and
  `src/collab/needs.rs` is their only implementation; both faces call it. An
  `unconfirmed`/`lost` Worker is `attention`; an unobserved or `unknown` panel
  raises nothing ([open-questions.md](domain/open-questions.md): no `Needs you`
  derived from silence). **Refused:** a fourth `unknown` reason, and a second
  copy of the derivation. **Reopen** when a real-Agent journey shows a Worker
  ending that is neither a settled state nor reviewable attention.
- **Both faces pay one retired-workspace gate.** A pre-Format-6 `~/.tearoom`
  is refused with the CLI's message on the desktop too, instead of posing as an
  empty workspace awaiting onboarding.
- **The desktop contract grew by two items the implementation needed:**
  `wake_cancel`, for the Wake card's **Cancel**, and the running-Wake terminal
  as a Layer-2 target ([app.md](reference/app.md)).
- **`service reset-knock` starts the local service** when the Bot has unread
  inbox items, so **Retry knock** reaches a running service rather than arming
  a knock nobody delivers.
- **A retried cancel replays its Record.** `project send --cancel` with an
  already-used idempotency key returns the Record that closed the Wake instead
  of refusing on a Wake that is no longer standing.

Remaining acceptance — native-window walks, real-Agent S1–S10, and the smaller
renderer gaps — is tracked in [status.md](architecture/status.md).

## 2026-12-05 — Cut over the product model to Bot, Project, Task, and Worker (Format 6)

Reviewing the entity model across Bots, Rooms, persistent Task panels, and the
unshipped `dispatches` draft surfaced a structural collision: the codebase had
inherited a Slack-style `(Room, Bot)` panel matrix while layering Orca-style
orchestrator-and-worker delegation on top. A single `rooms` table carried three
distinct objects (`Direct`, `Management`, and `Task`), parallel delegation had
two overlapping paths (child Task Rooms via `parent.coordinator` vs. in-Room
dispatches via `dispatch.author`), and Bots were split between stateful
collaborators with `MEMORY.md` and stateless concurrent workers.

The docs cut over cleanly to **Format 6 (`PRAGMA user_version = 6`)** with
four orthogonal entities ([AGENTS.md](../AGENTS.md), [product.md](product.md),
[concepts.md](domain/concepts.md), [workers.md](architecture/workers.md),
[storage-layout.md](reference/storage-layout.md), [cli.md](reference/cli.md),
[app.md](reference/app.md)):

- **Four entities, two `hc` session types:** **Bot** (long-lived free-floating
  collaborator with `bots/<id>/` home and memory), **Project** (conversation
  space + Task container; 1-Bot Project = direct chat, multi-Bot Project =
  group; at most one `(Project, Bot)` `hc` session), **Task** (first-class work
  item with `title`, `description`, `tags`, explicit `status` + `status_note`,
  `tasks/<id>/files/`, and audit stream — zero Bot roster and zero persistent
  `(Task, Bot)` panels), and **Worker** (stateless temporary execution instance
  created from an Agent CLI command + prompt + cwd, bound strictly to one Task
  and running in its own `hc` session without touching any Bot's `MEMORY.md`).
- **Bot mailbox (`bot_inbox`) + aggregated doorbell hooks & strict one-shot
  Workers (hardened after independent Codex source review against pinned
  `herdr-core`):** every Project mention, Worker callback, and Wake firing
  inserts atomically into `bot_inbox` with a monotonic `inbox_seq` and unique
  `source_key`. `project inbox` is strictly read-only; Bots explicitly
  acknowledge handled batches via `project inbox ack --up-to <seq>`, letting
  burst events coalesce into one `[TEAROOM HOOK]` knock and replacing
  per-message Bot `unknown` adjudication with bounded retry backoff. Workers
  are strictly **one-shot in v1** (no 2-minute `idle` grace or `worker send`
  until real journeys prove context reload dominates, and no nested Worker
  spawning), settling on terminal instance + baseline + verified clean end
  (never `hc.turn` alone, which increments on `blocked`/`error`), settling
  missing reports honestly as `empty` with a raw diagnostic tail only, and
  tearing down immediately on settlement or Task closure.
- **Explicit `tasks.status` + `waiting_wake_seq` with atomic audit:**
  `tasks.status`, `status_note`, and `waiting_wake_seq` live as indexed columns
  on `tasks` and update exclusively through one Store transition guard
  appending immutable `task_status` entries in `task_records` inside one SQLite
  transaction (`worker spawn` promotes `todo` → `in_progress` and refuses
  closed Tasks; at most one blocking Wake binds `waiting_wake_seq` so late or
  replaced Wakes cannot resume a newer wait). `Needs you` stays live-derived.
- **Retired (clean break, no migration):** `Room`, `RoomKind::Direct` and
  `room create --direct`, nested `rooms.parent` trees, `Task` rosters,
  `Project.coordinator`, one-hop `child_progress` propagation, `(Task, Bot)`
  panels, per-message Bot `unknown` adjudication, and the Bot-aliased
  `dispatches.md` draft (replaced by [workers.md](architecture/workers.md)).
  Format-5 workspaces are discarded cleanly (refused with exit 4). Code cutover
  gap is tracked in [status.md](architecture/status.md#format-6-cutover).

## 2026-12-05 — The plan Record: a fresh panel can take the plan over

Codex compared the design with Orca, Pi Durable, Temporal and Restate, the
DeepSeek Superagent prototype, LangGraph, and Beads. The direction holds —
Bot, Room, Record, wakes, dispatches — and the gap it named is that a fresh
panel can re-read a Room without being able to take a plan over. What
changed:

- **The plan Record** ([collaboration.md](architecture/collaboration.md)): a
  convention over ordinary Records, with no entity, marker, or projection.
  Its first line is `## Plan`; it is written unaddressed, so saving it wakes
  nobody; the one with the greatest seq in the Task Room is current. It holds
  the stage goal and acceptance, the decisions still in force with the
  owner's latest constraint, the open items by reference — a whole dispatched
  batch when the next step depends on it — and the next step with its
  condition to continue.
- **The name.** "Handoff" already meant a prompt delivered into a panel and,
  on the desktop, the latest Record addressed to a Bot, so the Record is
  called a plan. A stable marker (`"plan": true`, projected as
  `latestPlanSeq`) is refused until a real recovery needs it.
- **The dispatch briefing lost its absolutes**; superseded on 2026-12-05 by
  [workers.md](architecture/workers.md).
- **Nothing else was added**: no default expiry, no cron, no event bus, no
  chained wakes — each with the evidence that would reopen it.

S10 and E11 are proposed on the implementer's judgment: they follow the
owner's remark that these journeys could be stories, and the owner has not
confirmed them. No walk of S10 has run.

## 2026-12-05 — Make the CLI stories smooth where a panel dies or stalls

A real-Agent walk of stories S1–S7 found the delivery layer not yet smooth
where a panel dies or stalls at startup, and a CLI surface that hid what an
owner needs in order to act. What changed:

- **A delivery that was never submitted starts a fresh panel** instead of
  turning `unknown`. A Bot whose command dies at once is named after three
  launches (`attempts` on the delivery row), and nothing is reported sent. A
  panel that stalls at its prompt for thirty seconds counts as `blocked`, so
  the owner is asked.
- **`room restart` says what happened**, and `service resolve --outcome
  retry` actually retries: it starts the service the way `send` does.
- **What waits is visible**: `room show` carries `undelivered` and a
  `joinRecipe`, built in the library and shared by the desktop and the CLI.
- Small truths: removing a Bot that is not on the roster fails; `room create`
  prints the task's progress and makes sure the parent's files directory
  exists; history search finds by outcome; a direct Room's title follows a
  renamed Bot unless the owner customized it.

Each claim was re-walked with the real binary in isolated sandboxes; the
evidence is in the hand-run table of [evaluations.md](evaluations.md). None
of it was walked with a real Agent.

## 2026-12-04 — Specify dispatches: disposable workers that call back

The dispatch design (later superseded by [workers.md](architecture/workers.md)) went six
rounds with Codex to APPROVE, modeled on Orca's workers. A Bot that reads a
task starts a one-shot worker bound to it and withdraws; the worker's result
is explicit and tagged with the dispatch it answers, and a callback event
wakes the dispatcher. What it settled: a result, a cancel, and a terminal
event are three different shapes; a worker settles only on evidence
attributable to its own turn, which herdr-core already tracks; a blocked
worker is not a finished one; an unclear launch is never repeated. Specified,
not implemented.

## 2026-12-04 — Ship wakes on the CLI

Wakes ([wakes.md](architecture/wakes.md)) are implemented end to end on the
CLI. Implementing them against Codex's review changed the accepted design in
four places before any of it was kept:

- **Closures are Records, and only the runtime fires.** A firing counts only
  from author `tearoom`, and `send` refuses the runtime's event types from
  anyone else. A wake ends by an explicit cancel — `"cancel": true` beside
  `reply_to` — never by a plain reply: ending something that owns a process
  is an act, not an accident of conversation. Asks keep their by-reference
  answer; they destroy nothing.
- **No closure is re-decided against a later roster.** A wake whose
  recipients have all left is dormant — it launches nothing, fires only its
  own end, keeps no service alive — and comes back if a recipient does. A
  wake outlives its author. This replaced both "removing the author ends it"
  and "no recipient left closes it", either of which a remove-and-re-add
  would have revived.
- **The write path refuses what it cannot honor**: a payload that mixes
  purposes, a plan that cannot be placed on the calendar — found while
  implementing, because the interval constructor itself panicked — and a
  seventeenth open wake. The cap is a soft one, stated as such.
- **Occurrence arithmetic has one home**, on the clause, checked at every
  step; a second, unused copy in the Records module was deleted.

Four more review rounds then shaped the scheduler, each answering a failure
that survives a restart:

- **Each occurrence's launch and settlement are durable.** `wake_runs` holds
  the intent before the process starts and its end after, under the
  occurrence's identity.
- **Across an hc call, only a request provably not executed may be resent.**
  A launch is `Refused` (provably nothing started: the refusal is recorded on
  the row, reported once as `failed`, never launched again), `Unreachable`
  (the request never reached hc: the one case a later tick may retry), or
  `Unconfirmed` (everything else: the row stays and the occurrence is never
  resent).
- **Reporting an outcome never ends the cleanup.** hc's launch handler
  outlives the client, so no client-side grace bounds when a terminal can
  appear. The service sweeps its wake terminals at every start and at least
  every ten seconds and stops any that no unfinished run row claims, by hc's
  address for that exact terminal; each occurrence has a name of its own.
- **One ending rule serves tick and restart.** A recorded refusal settles
  before any deadline rule; at `until` a command that ended after the
  deadline is `deadline`; an occurrence whose command was still running when
  its timeout elapsed is a timeout however the command later ended, and only
  hc's own `killed` says the stop landed.

The fifth round's changes have not been through Codex's review again: the
owner asked to converge and try the result. 132 unit, 12 CLI, and
4 process-level checks pass with scripted stand-ins; the real-Agent walk
that would close S9 has not run.

## 2026-12-04 — Specify wakes: the automation substrate, modeled on Orca

The owner reopened the 2026-12-01 "no timer scheduler" decision: real daily
work waits on commands, times, and events outside Tearoom, and holding a panel
open or polling by Agent is what idle release exists to prevent. The design
([wakes.md](architecture/wakes.md)) is a direct study of Orca 1.4.280's
Automations, landed on Tearoom's three entities.

- **A wake is a Record** with a `wake` clause: *when* (now, at a time, or every
  interval), an optional command to run first, and which Bots to wake with
  what. Each firing appends one ordinary addressed Record, so dispatch, the
  Store, and the process layer are unchanged. It replaces the external
  cron-and-wrapper-script pattern for local waits, and reopens — without
  reviving — `collab wake`/`wakes.json`: there is no ledger beside the
  Records.
- **Learned from Orca, read from its bundle:** a wait is a schedule entry,
  never a sleeping command; a command gate keeps a recurring check from
  costing an Agent turn until something happens; a one-shot wait records
  whether it ended by event or by deadline; a missed occurrence gets a grace
  window and is otherwise skipped, never silently dropped.
- **Refused:** cron/RRULE/presets/time zones, an event bus or listener, a
  default expiry, a pause state — each with a reopening condition in
  [wakes.md](architecture/wakes.md#refused-here-with-reopening-conditions).
- **Status:** design only. [product.md](product.md),
  [collaboration.md](architecture/collaboration.md), and story S9 state the
  target; [status.md](architecture/status.md#bot-model-cutover) carries the
  gap.

## 2026-12-04 — Give each Bot a direct Room, name the three Needs-you sources, and answer asks by reference

The Bot page turned every quick message into a task under whichever project
came first, `Needs you` was one flag standing for three different jobs, and a
question from a Bot could only be answered by typing into a composer with no
link back to what was asked. A review with Codex and Antigravity Design
settled seven decisions on four mockups
([product.md](product.md#conversation-event-propagation-and-runtime-policy),
[app.md](reference/app.md#desktop-behavior)); this is the implementation.

- **Direct Rooms:** `Room.kind` joins `id`, `number`, and `tags` as an
  immutable field. `project` covers management and task Rooms; `direct` is
  the one Room a Bot holds with the owner, opened by the first message
  (`room create --direct --bot`, lookup-or-create), staffed by that Bot alone,
  never a parent, and left out of `--top-level`. It is dispatched like any
  other Room and its wake header says it is a conversation, not a task.
  This replaces "attach to the first project, or create `General`"
  ([storage-layout.md](reference/storage-layout.md#database-contract-tearoomsqlite)).
- **Structured asks:** an ask is a Record addressed to `owner` that may carry
  `ask.options` (`send --json`, no new flag). The owner answers with one
  Record that references the ask and addresses the asking Bot, so that ask
  alone clears and the Bot is woken; an unreferenced owner Record clears the
  latest open ask; closing the task clears all. Answered cards stay as
  receipts. Settles the first half of the open owner-review question
  ([open-questions.md](domain/open-questions.md#structured-owner-decision-cards-and-post-delivery-owner-ack)).
- **Three Needs-you sources:** `needs_you` was a boolean; it is now the list
  of reasons `ask`, `blocked`, `unknown`, in that order, from one projection
  (`needs_you_reasons`) shared by the CLI and the desktop. A task can carry
  several, settling one leaves the others, and lists summarise the reason
  without offering a place to answer.
- **Adjudication apart from replacement:** an `unknown` delivery gets a card
  scoped to that delivery and Bot — mark delivered, skip, or retry behind a
  second confirmation — over the existing `service resolve`. It never changes
  task progress; replacing the panel stays `room restart`.
- **No owner gate, restated:** a Bot records `Delivered` with evidence and the
  owner has Reopen and Reply. Refused: a confirm-delivery step, a PASS banner,
  and an acknowledgement state. Reopen when Tasks sit `Delivered` without the
  evidence their brief asked for.
- **Desktop:** the Bot page is **Chat** | **Tasks** | **Config**, with Chat on
  the direct Room and a Needs-you strip above it; Memory & Config moved from a
  Side Peek into the Config tab. The task page adds a reason chip, one line of
  current state, ask cards, a blocked-terminal banner that quotes only what
  the terminal reported, the adjudication card, and a pinned Delivered
  summary. Project Thread folds adjacent child events of one task, each stage
  still opening its own Record. The terminal expands to full screen without
  re-attaching.
- **What the data cannot prove is not drawn:** the word `PASS` no longer
  styles a card as a delivery, a written child event no longer shows a wake
  arrow, a panel that is not running reads **Not running** with no release
  reason unless one was recorded, and the latest handoff links its Record
  instead of naming a recipient.
- **Deleting a Bot** that has a direct Room now takes that conversation with
  it, so it needs `--confirm` (the desktop's second click supplies it) and
  refuses to orphan an active panel.
- **Cost:** following the `tags` and `number` precedent, `rooms.kind` joins
  format 5 in place; a format-5 database created before it is refused with
  exit 4 rather than upgraded. An in-place `ALTER TABLE` was not added.

## 2026-12-04 — Release idle panels, let the service exit, and never retain a stopping service

A cleanup of the development machine found 111 orphan processes up to eleven
days old: `hc` cores with their holders, per-workspace services, parked Agent
terminals, and attach viewers left behind by test and evaluation runs.
Nothing Tearoom starts had an idle exit. Three changes close that without
adding an entity or a command:

- **Idle panel release**
  ([collaboration.md](architecture/collaboration.md#idle-panel-release-close-or-inactivity),
  [product.md](product.md#conversation-event-propagation-and-runtime-policy)):
  a Room whose panels are all observed `idle` with nothing queued or in flight
  for `TEAROOM_IDLE_SECS` (default 1800) gives them back through the same path
  as `Delivered` / `Canceled`, and its rows are cleared only after `hc`
  confirmed the kill. This qualifies the 2026-11-10 continuity rule: a live
  panel keeps its conversation across wakes only until the idle limit, and the
  next wake after a release is a fresh process reading the Room — never
  `unknown`, which stays reserved for an unexpected disappearance.
- **Service idle exit and an always-exiting stop:** the service leaves once
  the workspace has had no live panel and nothing in flight for the same
  limit, and `service stop` always ends the process. A failed cleanup is
  recorded in `service-state.json` and finished by the next `service stop`,
  from the CLI when no service is left to ask.
- **Refused:** a two-minute default (Orca's documented default is thirty
  minutes, and Orca resumes the same session, which Tearoom cannot do);
  releasing `blocked`, `working`, or unreporting panels; per-panel release
  inside a Room (the Room is the unit `stop_room` already owns); and retaining
  the service for a cleanup retry, the mechanism that had kept one service
  alive for five days.

Reopen the default when real workspaces show which idle window keeps
conversations warm without hoarding Agent processes, and per-panel release
when one Room routinely mixes a long-running Bot with finished ones. Evidence
is in [evaluations.md](evaluations.md#hand-run-evidence).

## 2026-12-03 — Add S8/E9 batch orchestration, eliminate SQLite/IPC desktop stalls, and adopt Progressive Side Peek UX

Real-Agent batch testing and desktop performance/UX reviews settled three
changes without expanding the three-entity budget (**Bot**, **Room**, and
**Record**):

- **Orderly large-batch orchestration (S8 / E9) and startup-settle retry:**
  codified high-volume parallel Agent orchestration as
  [S8](domain/user-stories.md#s8-orchestrate-large-batches-of-parallel-agents-in-an-orderly-way)
  and [E9](evaluations.md#evaluations). Concurrent Claude Code 2.1.333 fan-out
  reproduced a `hc` `unavailable` / `"nothing was typed"` startup-settle
  rejection that froze deliveries in `unknown`; `HcRuntime::submit` now treats
  those transient rejections as retryable pending submits instead of `unknown`,
  `room show --observe` folds live `blocked`/`error` panels into `needs_you`,
  and `copy_link_recipe` / generated Bot instructions shell-quote `'#N'`
  references ([cli.md](reference/cli.md)).
- **Persistent WAL `Store` connection and non-blocking desktop snapshots:**
  opening and closing a fresh `READ_WRITE` WAL SQLite connection per read
  triggered macOS APFS `walClose` `F_FULLFSYNC` stalls (~200ms per close), and
  synchronous `hc terminal.list` calls inside `workspace_snapshot` could stall
  initial window paint. `Store` now holds a persistent
  `Arc<Mutex<Connection>>` and sets `PRAGMA journal_mode = WAL` only on DB
  creation ([persistence.md](architecture/persistence.md#append-and-read-contract));
  `app/` caches one `Store` per `(root, inode)`, uses bulk record/relation
  queries, probes `hc` blocked panels asynchronously on a non-blocking cache
  (`3s` TTL, `800ms` timeout), pauses renderer polls when hidden, removes
  CSP-blocked inline scripts, and recursively watches `app/ui/` in
  `app/build.rs`.
- **Progressive Side Peek (Slide-over Sheet) desktop target:** replaced flat
  multi-panel layouts with a unified three-layer progressive drill-down
  grammar across desktop views ([product.md](product.md#desktop-workspace),
  [app.md](reference/app.md#desktop-behavior)): **Layer 0** quiet grouped card
  lists (Project tasks and Bot Home), **Layer 1** floating rounded **Side
  Peek** sheets for task inspection and Bot **Memory & Config** (preserving
  list scroll position, with collapsed one-line deliverable cards that expand
  on click and `⤢` full-screen focus), and **Layer 2** on-demand **Terminal
  Side Peek** overlay (`Esc` detaches without stopping Bots). Refused:
  always-open three-column IDE panes, permanent Bot Live Presence or
  `SOUL.md`/`MEMORY.md` sidebars, pill-soup header badges, auto-expanded
  previews crowding threads, and tutorial helper prose in chrome. Implementation
  of the v2 `app/ui/` Side Peek overhaul against the shipped Orca-density
  baseline is tracked in [status.md](architecture/status.md#bot-model-cutover).

## 2026-12-02 — Consolidate CLI hierarchy, add Room tags and filtering, inline rename, and review/context ergonomics

A product and CLI design review closed four friction points without expanding
the three-entity budget (**Bot**, **Room**, and **Record**):

- **Consolidated CLI hierarchy (retired top-level `collab` and `room bots`):**
  top-level `collab` leaked an internal module boundary and split service
  lifecycle across `collab run` vs `service status|stop` while making
  `collab restart` sound like a service restart rather than a single Room-Bot
  panel replacement. Under the clean-break contract
  ([cli.md](reference/cli.md)):
  - Creation verbs standardize on `bot create` and `room create` (replacing
    `init`).
  - `room update` unifies `--title`, `--add-bot`/`--remove-bot`,
    `--coordinator`, and `--add-tag`/`--remove-tag`, while `room show --observe`
    replaces `room bots --observe`.
  - Panel replacement moves to `room restart --room <room> --bot <bot> [--confirm]`.
  - Local service lifecycle and delivery reconciliation consolidate under
    `service start|status|stop|deliveries|resolve`.
- **Linear-style `Room.tags` and composable task filtering:** added mutable,
  normalized lowercase `tags` on `Room` (`room_tags(room_id, tag)` in format-5
  `tearoom.sqlite`, supporting optional `prefix:value` conventions and
  workspace/project autocomplete) plus `--status`, repeatable `--tag` (AND),
  and `--query` on `room list`, mirrored by clickable status summary chips and
  composable filters in desktop Project and Bot Status views
  ([storage-layout.md](reference/storage-layout.md),
  [app.md](reference/app.md#desktop-behavior)). Refused: a fourth `Tag`/`Label`
  catalog entity with CRUD/custom-color management, label-group tables,
  sprints/cycles, story points, and persisted custom views. Reopen tag catalog
  metadata only if bulk tag renaming or descriptions become a real daily need.
- **Inline Room renaming, workspace short numbers (`#N`), and optional starter
  titles:** added an immutable workspace-monotonic integer `number` (`#1`,
  `#2`, ..., stored in `rooms.number` via `counters`, never reused on delete)
  so humans and Agents can reference non-ASCII Rooms as `--room #108` without
  per-project prefix configuration; wired owner inline title editing in desktop
  Project and Task Room headers; documented `room update --title` in generated
  Bot instructions so Agents can refine vague titles once scope is clear; and
  allowed omitting `--title` on task creation when a brief/note is provided
  (deriving a starter title from the brief's first line). Refused a separate
  `done_means`/`goal` column on `Room` for now to keep Room fields minimal.
- **Explicit `--to @owner` asks and `--progress canceled`:** extended `--to` to
  accept `@owner` in any Room — raising `Needs you` directly to the owner
  without starting the service or creating a Bot delivery, and clearing when
  `owner` replies (or a task closes) — avoiding a separate `--progress needs_you`
  enum. Added `--progress canceled` for child task Rooms so abandoned work
  keeps full audit history with an explicit reason, releases idle panels,
  propagates one hop to `parent`, appears distinctly under **History**, and
  remains reopenable.
- **Parent context pointers, 1-minute review previews, fresh panel restarts,
  and sibling task duplication:** child task Room wakes now carry lightweight
  `parent` Room ID and `TEAROOM_PARENT_FILES` (`rooms/<parent-id>/files/`)
  pointers without stuffing transcripts; desktop comment cards render native
  inline image/video previews and one-click local `.html` walkthrough previews
  strictly contained inside `rooms/<id>/files/`; the terminal drawer exposes
  **Fresh restart** (`room restart`) alongside elapsed activity signals; and
  Task Rooms add **Duplicate as sibling task** plus compact Agent CLI badges
  for low-friction heterogeneous multi-Bot comparison/racing
  ([collaboration.md](architecture/collaboration.md),
  [app.md](reference/app.md)). Structured interactive owner decision cards and
  separate post-delivery owner `Ack` stay open in
  [open-questions.md](domain/open-questions.md#structured-owner-decision-cards-and-post-delivery-owner-ack).

Pending code implementation against the shipped format-5 baseline is tracked
in [status.md](architecture/status.md#bot-model-cutover).

## 2026-12-01 — Move Bot metadata into SQLite and remove redundant fields/side effects

A final schema audit before implementation closed the remaining split-source
and YAGNI gaps:

- **Moved Bot metadata into `tearoom.sqlite` and deleted `bot.json`:** `bots`
  (`id`, unique `name`, `command` argv) now lives alongside `rooms`, `records`,
  and dispatch tables inside one atomic SQLite transaction, closing multi-process
  name-uniqueness, `bot delete`, and known-author races. `bots/<id>/` becomes
  100% pure Markdown (`SOUL.md`, `MEMORY.md`, `memory/`, generated
  `AGENTS.md`/`CLAUDE.md`).
- **Removed placeholder `device` and redundant `agent` fields:** local
  execution is implicit today (remote execution stays documented in
  [open-questions.md](domain/open-questions.md#serving-beyond-one-machine) for
  when a remote trust model is actually designed); creation UI still prefills
  presets from detected local CLIs directly into `command`, and Codex
  `--no-daemon` checks inspect `command[0]`.
- **Removed hidden `General` Room auto-creation on `bot init`:** `bot init`
  purely creates a Bot with zero hidden Room side effects, avoiding surprise
  Rooms in CLI scripts and `bot delete` deadlocks on the first Bot.
- **Restricted CLI `send --as` to `owner` or known Bots:** `tearoom` is
  strictly runtime-only for propagated child→parent state events.

## 2026-12-01 — Adopt hybrid SQLite + filesystem storage for format 5

Once format 5 replaced per-project Git-tracked `.tearoom/` directories with one
global `~/.tearoom/` workspace, the main argument for hand-rolled JSONL +
sidecar lock/recovery files disappeared while multi-process writes and
cross-Room Bot Status queries became primary workloads. Following Orca's
proven hybrid split (plain files for human/Agent-edited Bot homes, SQLite for
concurrent transactional state):

- **Filesystem (`bots/<id>/` and `rooms/<id>/files/`):** `bot.json`,
  `SOUL.md`, `MEMORY.md`, `memory/`, generated `AGENTS.md`/`CLAUDE.md`, and
  per-Room attachment directories stay plain files for direct human and Agent
  CLI editing.
- **Single SQLite database (`~/.tearoom/tearoom.sqlite`, WAL mode,
  `PRAGMA user_version = 5`):** stores `rooms`, immutable append-only
  `records`, `idempotency`, and separate collaboration dispatch tables
  (`dispatch_cursors`, `deliveries`) using bundled `rusqlite` (single static
  binary, zero external runtime dependencies).
- **Eliminated 9 sidecar/lock files:** `store.json`, `room.json`,
  `records.jsonl`, `idempotency.jsonl`, `append-pending.json`, `dispatch.json`,
  `lock`, `.dispatcher.lock`, and `.dispatch.lock` (single-dispatcher admission
  stays alongside the per-user service socket in `TEAROOM_SERVICE_DIR`).

## 2026-12-01 — Trim speculative mechanisms from the Bot-model cutover

A post-cutover Occam audit removed five pieces of speculative or parallel
machinery before code implementation:

- **Removed `collab wake` and `wakes.json`:** keep the projected `Waiting`
  progress state (`waiting_on`), but embed no timer scheduler or `--on-delivered`
  DAG inside Tearoom (which duplicated parent-Room propagation). External
  checkers, scripts, coordinators, and the owner wake `Waiting` Rooms through
  ordinary `tearoom send --to @bot --idempotency-key <key>`.
- **Retired external Herdr GUI app bindings (`herdr.json`, `herdr.lock`, `room
  open`, `room herdr ensure`):** Tearoom embeds `herdr-core` (`tearoom hc`) and
  renders live terminals directly in the desktop drawer, so syncing session/tab
  state with the separate Herdr app is unnecessary.
- **Folded `model` into `command` argv:** removed the separate `model` field
  and `Bot::model_args` flag-mapping exception so `command` is executed
  verbatim with zero hidden flag injection.
- **Simplified `send`:** dropped positional-vs-`--text` duplication and added
  `--progress waiting|delivered|reopened` so Bots and operators never hand-escape
  progress JSON in shell commands.
- **Deferred LAN phone face / iOS (`lan-face.md`, `collab pair`)** outside the
  core format-5 cutover so desktop + CLI cut over cleanly without carrying a
  second HTTP/iOS contract in lockstep.

## 2026-11-30 — Cut over the product model to Bot, Room, and Record

The previous "protocol-first" framing treated Room and Record as the kernel and
Role as optional workspace-scoped launch config, while the desktop had already
grown into a team-of-Bots product. Following a design review anchored on Orca's
bot homes, Vercel's eve layout, and two Orca source audits (`662a4419c7`:
prompt-injection layering and event/state-transition/wakeup routing), the
entire documentation graph cuts over cleanly:

- **Three entities, Bot first.** `Role` is renamed to **Bot** and promoted to a
  first-class collaborator identity alongside **Room** and **Record**
  ([AGENTS.md](../AGENTS.md), [product.md](product.md),
  [domain/concepts.md](domain/concepts.md)).
- **Global Bot home (immutable `id`, mutable config) and ephemeral `hc`
  workhorses.** Each Bot owns `bots/<id>/` (`bot.json`, `SOUL.md`, `MEMORY.md`,
  `memory/`, and Tearoom-generated `AGENTS.md`/`CLAUDE.md`) under one per-user
  workspace root (`~/.tearoom` / `TEAROOM_HOME`, format 5). Immutable `id`
  anchors rosters, records, and home paths so display `name`, `agent`,
  `command`, `model`, and `SOUL.md` remain freely editable. Every Bot runs in
  its own home using `bot.json`'s required, editable `command` argv (prefilled
  with Agent unattended/yolo presets), with `device: local`. Heavy execution
  delegation stays out of the entity model: a Bot spawns ephemeral workhorse
  terminals as `hc` children of its own panel and reports outcomes under its
  own Bot `id`.
- **Projects as management Rooms via optional acyclic `parent`.** Rather than
  hardcoding a two-level cap or adding a fourth `Project` entity, `room.json`
  keeps an optional acyclic `parent` pointer. Today's UI presents top-level
  Rooms as project management Rooms (auto-ensuring default `General` once the
  first Bot exists) and child Rooms underneath as task Rooms, without
  `room move` or `--subtree`.
- **One-hop child→parent lifecycle event propagation & idle panel release.**
  Ordinary child Room chatter stays strictly local. Explicit task lifecycle
  transitions (`delivered`, `reopened`) emit one deterministic, coalesced
  `tearoom`-authored event into the direct `parent` Room (never cascading
  upward), waking an explicitly designated `coordinator` if present. `Needs
  you` (`blocked`/`error`/`unknown`) routes directly to the owner rather than
  waking parent Bots. Recording `Delivered` releases idle `hc` panels (and
  owned child workhorse terminals) in that Room.
- **Prompt delivery & trust framing principles.** Standing rules arrive from
  Bot home cwd files; wakes are lightweight pointers under *"PTY writes prove
  handoff, not consumption"*; `MEMORY.md` and peer records are labeled as
  content rather than trusted instructions; lifecycle hooks observe state only
  ([collaboration.md](architecture/collaboration.md#prompt-delivery-and-trust-framing)).
- **Task + Comments views, per-Bot Status pages, `Waiting` + one-shot wakes,
  and per-Room `files/`.** Keep the three entity names (`Bot`, `Room`,
  `Record`) while retiring chat-bubble styling for task work: child task Rooms
  render as full-width **Task + Comments** pages, project Rooms pair their
  status-grouped task list with a coordination thread (keeping project context
  isolated and fresh-panel-restartable to avoid Home Chat overload), and each
  Bot gets a **Bot Status** home page (`Home` grouping all its cross-project
  tasks by `Needs you`/`In progress`/`Waiting`/`To do`/`Delivered` + `Files &
  Config`). Task progress adds `Waiting` (for external conditions with
  `waiting_on`), backed by persisted one-shot wakes (`wakes.json`, supporting
  `--at`/`--in`/`--on-delivered` and auto-expired on `Delivered`). Each Room
  owns `rooms/<id>/files/` for task scratch and evidence so `bots/<id>/` stays
  clean. Explicit `@self` wakes work normally, and anti-loop is strictly
  Room/hop-scoped rather than Bot-ID-scoped.
- **Consolidated user stories & doc cleanup.** Consolidated the 13 overlapping
  legacy stories into seven journeys (**S1–S7** in
  [user-stories.md](domain/user-stories.md), **E1–E8** in
  [evaluations.md](evaluations.md)), rewrote [cli.md](reference/cli.md),
  [app.md](reference/app.md), and [storage-layout.md](reference/storage-layout.md)
  to the target contract, removed three obsolete pre-cutover mockup PNGs
  (`task-intake.png`, `task-directory.png`, `task-workspace.png`), and
  deduplicated repeated facts across the docs.
- **Retired (clean break, no migration):** `Role`, per-project `.tearoom`
  workspaces and the dual `--task-list` Store, repository/directory binding
  (`task bind`, `Bind directory`, managed `work/`, worktree picker), `room
  move` and `--subtree`, unstaffed Rooms/To do, silent `bootstrap_agents`,
  free-form/empty `--as` signatures, and standalone silence mediation (old
  S12).
- **Reopening conditions:** accept non-`local` `device` only with a remote
  trust/transport model; add one-shot deadline waits (`--once`/`--by`) or 3+
  level UI navigation only when real usage demands them.

The code cutover gap against the currently shipped binary is tracked in
[status.md](architecture/status.md#bot-model-cutover).

## 2026-11-29 — Make the Role library answer who does what

An independent Codex review of the Role configuration area found the root of
the awkwardness: the interface cast a Role simultaneously as collaborator,
launch configuration, and assignment target. The [Role
library](reference/app.md#desktop-behavior) now leads with the collaborator — rows
carry only a name, purpose, and **Edit**; **New role** and **Edit** switch to
a full-height authoring view with **Run with**, **Model override** (blank
means the runtime default, with the detected default named), and the Role
home in the editor details. The composer shows an **Assign to** group with
each Role's purpose visible, starts with no preselected Role, and its
**Choose recipients…** menu splits **In this Room** from **Other roles**
(which join on send). Purposes are stored as typed — the first-line backfill
and silent truncation are gone — and bootstrapped agents get purposes like
`General-purpose tasks with Claude Code`. A picked project folder now
becomes the save target before it is an opened workspace. The avatar fills
are flat single hues, and the decorative gradients and star marks are gone.
The composer now treats `@` as the only recipient mechanism — suggestions
cover Room members and saved Roles, and choosing a Role outside the Room
notes and performs the join on send; the recipients button is gone. The
new-task composer dropped its Role chips for the same `@` mechanism through
a shared mention module: choosing toggles the remembered selection, a line
under the prompt names the exact assignment, and the main action always
reads the same list the submit uses. An independent Codex pass over the
@-only round caught two real bugs — a stale selection that made the button
say Save while the submit assigned, and Enter submitting the raw @ query —
plus two visibility gaps, all fixed. The
`More Room actions` menu gains **Copy room link**, a CLI recipe that hands a
Room to an agent outside Tearoom, recorded as
[S13](domain/user-stories.md#s7-external-assistant-joins-a-room-from-the-cli)
with its first real-Agent step already evidenced in
[evaluations.md](evaluations.md).

## 2026-11-28 — Consolidate desktop task entry, roles, and history

The desktop uses one [task composer](reference/app.md#desktop-behavior) for new work.
It retains the roster editor for managing participants, and the composer can
invite a saved Role when sending an assignment. The rail separates active
work from delivered tasks. History opens the original delivery evidence in
the Room. The role editor gives purpose and standing instructions their own
fields. The earlier sketches remain linked from the
[desktop workspace](product.md#desktop-workspace).

An interaction pass over the real renderer closed the round: the rail head now
holds **New task**, **Roles**, and the overflow menu in place of the old
footer entry; role cards size to their content inside the scrolling library;
the task list rebuilds only when poll content actually changes; **New task**
stays hidden in a project-only session where the composer has no destination;
and the task search stays hidden until the first task exists. An independent
Codex review of the walkthrough frames judged the interface fit for a
small-scale trial; its adopted points renamed the composer entry to
**Assign to role…**, kept one authoring label in the library, and named the
runtime in the edit-mode model placeholder. Evidence is in
[evaluations.md](evaluations.md).

## 2026-11-28 — Auto-discover local agents and add an instant-dispatch desktop home

Opening Tearoom without a selected task (or clicking `+ New task` / `⌘N`) now
lands directly on a centered instant-dispatch composer (`app/ui/home.js`,
`app/ui/home.css`) rather than an empty screen behind four modal dialogs.
On desktop startup, `bootstrap_agents` (`app/src/agent_discovery.rs`, sharing
binary resolution in `app/src/cli_runner.rs`) probes `claude`, `codex`, and
`pi`, reads non-secret local settings for readiness and default models, and
bootstraps configured agents once into the task Store as ordinary reusable
`Role`s (recorded in `workspace.json` so user deletions are never resurrected).
Users can dispatch work in one step (`Enter` creates the task, binds an
optional folder/worktree from `app/ui/task-directory.js`, adds selected Agents,
and sends the assignment) or click `Agents & prompts` (`app/ui/bot-setup.js` +
`update_project_role`) to edit instructions and model overrides in place.
[product.md](product.md) and [the app contract](reference/app.md) were updated
for this direct entry while preserving CLI `task add` unstaffed intake and the
three-entity model.

## 2026-11-28 — Prefer newest Claude Code build and polish desktop task UX

`app/src/cli_runner.rs` now appends existing `~/.nvm/versions/node/*/bin`
directories (newest Node version first) so Finder-launched desktop processes
discover nvm-installed Agents, and `app/src/role_setup.rs` selects the highest
semver `claude` executable rather than stopping at an older `2.1.270` binary on
`PATH`. Against real Claude Code `2.1.330`, desktop IPC verified native
OSC 7501 `trust this folder` detection (`Needs you` / `blocked`), interactive
approval over `terminal.attach`, transition to `idle`, and wake delivery into
the panel before Claude's host-configured local gateway (`127.0.0.1:3425`)
returned `502`. An everyday usability pass on `app/ui/` added newest-first
ordering within each task progress group, inline and fenced code formatting,
clickable `↩` reply jumps with target highlighting, explicit guidance on empty
unstaffed tasks, tinted status labels in the terminal drawer header, focus
return to the composer after saving participants, and `Cmd/Ctrl+Enter` form
submission in task and progress dialogs (documented in
[the app contract](reference/app.md) and [agent integration](reference/agent-integration.md)).

## 2026-11-28 — Give each duplicated rule one owner

The task list is a second local Store over the same Room and Record model,
shared by the CLI and the desktop; the desktop keeps the two write paths
[in layers.md](architecture/layers.md#layer-boundaries) — CLI subprocesses
for invariant-bearing mutations, `tearoom::tasks` in-process for the task
catalog. A Role's optional `model` is a launch detail that replaces the
invisible `--arg` convention; the agent-type-to-flag mapping has one owner
in the [CLI contract](reference/cli.md#rooms). Rules that had been
stated twice converged to one owner each: the roster minimum to the CLI,
the hc status report projection to `tearoom::collab::terminal_report`, the
record preview to `tearoom::collab::preview_text`, role-name validity to
the addressing parser, and locating and running the CLI from the desktop to
`app/src/cli_runner.rs`. The UI reaches every backend capability only
through `app/ui/transport.js`, and the Bot editor is its own component
beside the participant editor. The desktop renderer was read back against
the approved mockups, and an independent UX review's suggestions were
adopted except two refused on principle: a Bot that reported nothing is
never shown as "Working", and `Finished` stays the Agent's-turn label —
delivery is a separate record. The Pi status extension now reports the
Agent's current tool call. A follow-up desktop usability pass added sibling
`tearoom` CLI discovery next to `tearoom-app`, Bot tool (`agentType`) badges in
Bots and Participants, `Delivered`/`Reopened` tags above progress records,
unstaffed/unaddressed composer hints, `DispatchState`-backed
`Starting…`/`Waiting for ready`/`Needs you` status labels (documented in
[the app contract](reference/app.md)), and an explicit `Refresh` label in the
rail menu. What was deferred is recorded in
[open questions](domain/open-questions.md#standing-v1-boundaries),
not restated here.

## 2026-11-28 — Ship a shared desktop and CLI task list

[CLI task intake](reference/cli.md#rooms) and the
[desktop task list](reference/app.md#desktop-behavior) now share a local Room Store.
Task directories are applied when an Agent process launches. Project Rooms
remain available under Projects.

## 2026-11-28 — Start from the task and bind its directory later

The [task workspace](product.md#desktop-workspace) starts from the Room
list. A task may arrive as a CLI To do before anyone picks a Bot or repository.
The task's group keeps its identity when the working directory changes. This
supersedes the project-first opening and Bot setup flows below as the design
target. At this point the implementation still used workspace-scoped storage
and project opening; the same-day entry above records when the shared task
list changed that.

## 2026-11-28 — Open desktop projects explicitly

Startup loads the [projects opened by the person](reference/app.md#desktop-behavior).
This supersedes automatic discovery through Spotlight, the home-directory
sweep, and the collaboration service registry.

## 2026-11-28 — Put task Rooms in a desktop task list

The [desktop task workspace](product.md#desktop-workspace) makes tasks
the entry point for project work, with group chat in the center and the live
Agent terminal available on demand. This supersedes chat-first navigation
as the design target. [S10](domain/user-stories.md#s3-start-and-deliver-a-task-with-one-bot)
owns the acceptance criteria.

## 2026-11-27 — Make the browser checks reproducible

The [focused checks](operations/building.md#focused-checks) give desktop chat
and phone regressions a shared setup and repeatable entry points. The browser
job runs alongside the Rust checks. Real-Agent acceptance stays with the
[evaluation journeys](evaluations.md#acceptance-journeys).

## 2026-11-27 — Send only the addressed message on wake

The [wake](architecture/collaboration.md#prompt-delivery-and-trust-framing) includes the
current request and Room read and reply commands. The Agent reads earlier
records when it needs them.

## 2026-11-27 — Set up Bots before starting a chat

The desktop [chat story](domain/user-stories.md#s3-start-and-deliver-a-task-with-one-bot)
sets up reusable Bots in the project and opens a chat as soon as the person
chooses its participants. The conversation shows each Bot's name and status
in place.

## 2026-11-26 — Make the first send the start of work

The [desktop kickoff story](domain/user-stories.md#s3-start-and-deliver-a-task-with-one-bot)
separates reusable project roles, Room participants, and message recipients.
The [Room roster rule](product.md#conversation-event-propagation-and-runtime-policy) sets the
minimum at one role across both CLI and desktop; a direct chat can grow by
adding roles in place, and new project roles can be saved from installed Agent
tools inside the chat draft. The
[coordination story](domain/user-stories.md#s2-organize-projects-in-management-rooms-and-break-out-child-tasks)
replaces alphabetical selection and empty-Room wakes with explicit coordinator
designation and a person-assignment kickoff gate. Revisit automatic coordinator
selection only if a project can explicitly opt in to a visible choice that
users can review before kickoff. Remaining real-Agent proof is tracked in
[status](architecture/status.md).

## 2026-11-26 — Start a chat with selected roles on desktop

[New chat](reference/app.md#desktop-behavior) brings first-Room creation and reusable
role selection into the desktop window. The same Room also opens in the CLI.

## 2026-11-19 — Show each macOS Room role's status independently

The [desktop roster](reference/app.md#live-bot-terminal-drawer) checks statuses on
Room entry and keeps a slow lookup from holding up other roles. A live panel
without status reports now has its own label. The desktop shows the avatars
and status dots together, and reveals names and labels on hover or focus.
The [terminal drawer](reference/app.md#live-bot-terminal-drawer) stays visible at
narrow desktop widths and explains when it is waiting for a live panel.

## 2026-11-19 — Address Room roles from the app composer

The [app composer](reference/app.md#desktop-behavior) now uses an implicit sender and
offers Room roles when the user types `@`. Selecting a role keeps the existing
explicit delivery contract and replaces the separate recipient selector.

## 2026-11-19 — Default mediation to the first Room role

Applied the [mediator selection rule](architecture/collaboration.md#child-to-parent-state-event-propagation)
to existing and new Room rosters. The CLI shows the effective role and still
supports explicit disablement. A roster change leaves the previous wake
subject to the same rearm rule as before.

## 2026-11-19 — Verify an Agent before relying on unattended delivery

Aligned the setup example and [S4](domain/user-stories.md#s4-collaborate-and-review-with-multiple-bots-in-one-room)
with the [delivery contract](architecture/collaboration.md#delivery-and-recovery).
The [Agent setup guide](reference/agent-integration.md#startup-and-observed-readiness)
now leads with native status and verifies readiness before work is assigned.
Restored the [one-wake recovery guarantee](architecture/collaboration.md#child-to-parent-state-event-propagation)
when a first wake survives an interruption before its progress marker is saved.

## 2026-11-18 — A quiet Room is adjudicated once per stop

Rooms can now name a mediator. `room roles --mediator <role>` binds one roster
role (empty clears it; the role must already be on the roster); when every
delivery of that Room is terminal, the dispatch service appends one
runtime-signed addressed record — author `tearoom`, `--to` the mediator —
asking it to close the Room, direct the next step, or record a blocker. The
wake rides the ordinary record → intent → delivery pipeline; the ledger gains
no new intent shape, only a `mediated` progress marker beside `cursor` and
`fresh`.

The stop rule is the user's: silence after a wake means the Room ended
normally, and the runtime does nothing — no status field, no closing marker,
no timeout. A new stop requires a record authored by someone other than the
runtime and the mediator after the previous wake; the guard is derived from
the stream plus the marker, and the wake's idempotency key makes a crashed
append retry-safe. Refused: a silence timeout (T=0 by decision — the concept
is deleted, and every broadcast in a mediated Room is therefore adjudicated
once the ledger settles), a name-convention mediator, and a ledger intent
without a record (it would fork the delivery contract). Known accepted costs,
documented in [collaboration.md](architecture/collaboration.md#child-to-parent-state-event-propagation):
a service start mediates each historically quiet mediated Room once, and the
signature-based guard inherits the unverified-label stance of every other
signature. Dispatch bookkeeping moved from `collab.rs` into `collab/state.rs`
to pay the line budget this change would otherwise exceed; configuration and
the delivery ledger now have separate owners.

## 2026-11-17 — Retry phone sends by payload, and let a recovered poll restore the face

The phone transport no longer keeps one global pending key. A send is
identified by its exact Room, text, author, and recipient set; that identity
gets a key on its first uncertain attempt, the pair is persisted locally, and
it is dropped on confirmation or a definite 4xx refusal. Retrying the same
payload replays the record the Mac may already hold, while editing the text,
changing the Room, or changing recipients gets a fresh key. A 5xx is treated
as uncertain because the CLI may have saved the record before the service
failed to report it; a 4xx is definite. Refused: reusing the last key for
different content (the face produced a false idempotency conflict), deriving
the key from content alone (two identical messages are legitimate), and
discarding a pending key on a 5xx (the save may have landed).

The LAN send boundary now distinguishes a saved record from a refusal. When
the CLI prints the record but the wake fails, `/v1/send` returns 200 with that
record and a warning, so the phone renders the same saved-with-warning message
as the desktop instead of claiming "not sent" and inviting a duplicate.
Unconfirmed keys are kept without silent eviction. The phone no longer
advertises the desktop's role-panel controls (static roster text only) and
boots without the Tauri global; a LAN failure shows phone copy rather than the
desktop discovery hint. A revoked token offers Pair again on the gate,
which forgets the stored endpoint and token and returns to the connect screen
instead of trapping the phone.

The face's view state now has one restoration path. `refreshState` returns
whether its fetch succeeded and, on success, either shows the app or the
empty-workspace hint; a failed poll shows the reconnect gate but keeps the
selected Room. It also carries a generation, and only the newest LAN poll
applies its result or failure, so a slow older response cannot hide a newer
success or clear a newer reconnect gate. The pairing hook no longer
overwrites a post-pairing network error with a stale no-rooms message, and
the boot path no longer has the same overwrite. The browser harness
reproduced both original defects before the fix and passed afterwards; the
real LAN service journey covers pairing, send, service stop, restart,
recovery, and a lost response. See
[reference/app.md](reference/app.md) and [evaluations.md](evaluations.md).

## 2026-11-17 — The app grows a phone face

The same Tauri crate now builds for iOS. The desktop and phone faces share
one UI behind a single transport seam (`app/ui/transport.js`): the desktop
talks to the local Store and CLI through the existing Tauri commands, the
phone talks to the paired Mac's LAN face over fetch and keeps its endpoint
and token in local storage. First run on iOS shows the connect gate fed by
`tearoom collab pair`; there is no second renderer, no second send shape,
and the desktop payload contract is unchanged byte for byte. The desktop
Rust command surface is compiled out on iOS (`cfg(target_os = "ios")`), so
the phone face is a bare webview — no workspace code, no CLI discovery, no
panel drawer on a device that has no PTY and no hc socket. Refused: a
separate mobile repository or a second UI implementation (one seam was
already the whole coupling — five invoke sites), serving the drawer over
the LAN face (no PTY semantics; the phone reads rooms, not terminals), and
committing the generated Xcode project (gen/ stays reproducible-by-command;
the two Info.plist keys the LAN face needs are documented in
[reference/app.md](reference/app.md)). The phone face contract is in
[reference/app.md](reference/app.md).

## 2026-11-16 — The service grows an opt-in LAN face

`tearoom collab pair` enables a minimal HTTP face inside the per-user
collaboration service and prints one address and one single-use pairing
code; a phone exchanges the code for a workspace-bound bearer token and then
reads Room streams (`rooms`, `records` with its own `after` boundary) and
appends records (`send`, idempotent by key). A phone send is a writer like
any other: it lands in the same Store stream, so the dispatcher and recovery
machinery treat it without special cases, and there is no Mac→phone push —
the Room stream is the outbox and the phone polls with its own boundary,
matching the desktop face's polling contract. This reopens the network-face
question the 2026-11-14 browser removal settled, on narrower terms: the
removed face was an always-on loopback page with origin policy; this one is
off until paired, speaks to a native app instead of a browser, and is
token-gated with the pairing code single-use, five-minute, five-attempt. The
face carries no second append implementation — sends shell out to the CLI
`send` command, the same single-owner path the desktop app uses. Refused:
TLS (plain HTTP is scoped to the trusted LAN in the [threat model](https://github.com/williamfzc/tearoom/blob/0a9745ba36f8bc5d81c5e2eaf0b197f5f658e7ad/docs/reference/lan-face.md#reading-contract-threat-model-and-refusals); reopening is a logged decision when the face leaves
that scope), mDNS discovery (the printed address is the v1 match; reopen
when manual entry frictions real use), an SSE/push channel (the polling
contract already exists), a phone-side dispatch subscription (the Room
stream already is the durable outbox; a Mac-side viewer outbox would
duplicate a caller-owned guarantee), and serving the role panel or terminal
drawer (no PTY semantics over this face; reopen only with a concrete remote
Agent story). The contract is in [reference/lan-face.md](https://github.com/williamfzc/tearoom/blob/0a9745ba36f8bc5d81c5e2eaf0b197f5f658e7ad/docs/reference/lan-face.md).

## 2026-11-15 — The desktop app is a machine-wide dashboard

The desktop app drops the workspace switcher: discovery now merges the
collaboration service's registry, a Spotlight sweep for `.tearoom` markers,
and the app's own history, validates every candidate by opening its Store,
and the rail groups all found workspaces' rooms side by side. Selecting a
room selects its workspace implicitly — records, sends, and panel attach
take that workspace root explicitly instead of a stored "current" workspace.
Refused: scanning the filesystem beyond Spotlight (no honest source for
never-touched directories), and a separate dashboard page (the rail already
shows everything at once). The folder picker survives as the fallback when
discovery finds nothing.

## 2026-11-14 — The desktop app opens a role's live panel

Clicking a role's name in the desktop app now opens an inline terminal on
that role's panel. The stream is herdr-core's framed `terminal.attach` —
the same viewer protocol Herdr's panes and `hc attach` speak — wrapped as a
library in `hc/attach.rs`; the app renders it with a vendored xterm.js and
never owns a PTY. Refused: a read-only-only viewer (interactive matches
Herdr-pane trust and lets first-use prompts be resolved in place), a
subprocess-based attach behind an extra PTY dependency, and a second
terminal-emulator implementation. The drawer is a second viewer of an
existing Role's runtime state, not a new concept; Herdr stays optional.

## 2026-11-14 — The browser face becomes a desktop app

The optional `tearoom web` loopback browser face is removed and replaced by a
Tauri desktop app under `app/`. The app is the same kind of view — navigate
Rooms, read history, append addressed messages — hosted in a native window
instead of an HTTP server; the loopback binding, page token, and origin rules
were transport policy for the browser and die with it. The app reads through
the Store and sends through the CLI `send` command, keeping message
composition and service activation under one owner instead of moving the
service machinery down a layer. Refused: a second send implementation inside
the app, and keeping both faces alive side by side (the clean-break policy).
The app's contract is in [reference/app.md](reference/app.md).

## 2026-11-14 — Rooms separate identity from labels

A Room now has an immutable id — its birth directory name — while its name
and a new description are editable labels changed through `room update` and
set at birth with `room init --description`. References (`room#seq`), parent
pointers, rosters, delivery state, and Herdr bindings all anchor to the id,
so editing the info card never breaks history; because every existing name
already was the id, no migration is needed. Refused: alias redirects for
retired names (a second truth), name snapshots inside records, and opaque
generated ids where the birth name is available. This replaces the
2026-11-09 refusal of renaming; the reopened need is the owner's requirement
that labels stay editable. The contract is in
[reference/cli.md](reference/cli.md#rooms) and the file shape in
[reference/storage-layout.md](reference/storage-layout.md).

## 2026-11-12 — Implement the local collaboration service

Addressed CLI and web messages now activate one per-user Tearoom service,
which registers and dispatches multiple workspaces. `service status`,
`service stop`, and confirmed `service forget` expose its lifecycle. hc owns a
service terminal and its Agent children; the service is bound to the hc socket
selected at first activation. The canonical contract, identity limits, and unverified platform
cases are in [collaboration delivery](architecture/collaboration.md#local-collaboration-service)
and the [evidence record](evaluations.md).

## 2026-11-12 — Set a local service lifecycle target

The initial design chose one local service per user with short-lived CLI
commands, replacing one foreground dispatcher per workspace. Room history
remains workspace-owned and Herdr remains optional. The removed hosted service
is not restored. The design and its implementation are now described in
[collaboration.md](architecture/collaboration.md#local-collaboration-service);
[status.md](architecture/status.md) distinguishes shipped behavior from
remaining verification.

## 2026-11-11 — Publish binaries through GitHub Releases

GitHub Releases replaces R2 as the sole binary distribution channel, keeping
source and releases together without a separate artifact service. Checksums
and the dependency SBOM remain part of each release; the current process is in
the [release guide](operations/releasing.md).

## 2026-11-10 — Simplify the local conversation view

The local browser view now gives the room list and conversation a quieter
messaging layout. Recipient selection opens on demand, while message details
and accessible record references remain available. The Store and delivery
contracts are unchanged. The browser checks are recorded in
[evaluations](evaluations.md#hand-run-evidence).

## 2026-11-10 — Put the Rust package at the repository root

Tearoom has one Rust package. Its manifest, source and tests now live at the
repository root, using the usual Cargo layout. Build, release and documentation
references follow the move; Room data and behavior are unchanged.

## 2026-11-10 — Deliver Room updates without directing Agent work

Explicit recipients now wake roles; a name in message text alone does not.
Wakes carry new Room records, while role instructions are sent on the first
wake and after explicit replacement. A finished turn releases the next queued
delivery without requiring a prescribed reply. A missing previously used panel
requires reconciliation instead of silently creating a new conversation. See
[collaboration delivery](architecture/collaboration.md).

## 2026-11-10 — Keep Agent context and decisions with the Agent

Tearoom owns Room routing, delivery and role lifecycle, not an Agent's context
management or work decisions. Wakes should carry new Room messages directly;
the Agent can read more history when needed. The current prompt and queue gaps
are recorded in [status](architecture/status.md#open-verification-post-cutover), and the boundary is
in [product](product.md#conversation-event-propagation-and-runtime-policy).

## 2026-11-10 — Keep dispatch running during a short lock collision

Manual delivery operations and dispatcher scans share a state lock. A scan
previously treated a busy lock as fatal and stopped the dispatcher, leaving
later handoffs undelivered. A busy scan now waits for its next iteration;
other errors still surface. A separate lifetime lock refuses a second
dispatcher, since the short-lived state lock alone did not establish a single
running process. The contracts are in [collaboration delivery](architecture/collaboration.md#delivery-and-recovery)
and [storage layout](reference/storage-layout.md#file-contracts).

## 2026-11-10 — Refuse unproven conversation recovery

A static continuation command was implemented and then removed. It cannot name
the per-instance session that `--resume <id>`-style Agents require, and every
"continue the most recent conversation" flag (`claude -c`, `codex resume
--last`, `pi -c`, bare `dsh tui --resume`) selects by recency in the working
directory. Several Room-roles share one workspace, so a restarted role could
attach to another role's conversation while appearing to continue its own.
That is worse than a fresh start, which at least has the Room records available.
At that point Tearoom started the configured command after a lost panel and
claimed no continuity. The later delivery change above instead leaves a
previously used missing panel for explicit reconciliation.
Reopen when an Agent-independent way to bind and verify a conversation
identity exists and is proven with two roles in one workspace; per-Agent
session flags alone do not cover every Agent used here. The contract is in
[collaboration delivery](architecture/collaboration.md#conversation-continuity-context-hygiene-and-replacement)
and [cli.md](reference/cli.md#service-and-runtime-commands); evidence is in
[evaluations](evaluations.md).

## 2026-11-10 — Replace a Room-role panel explicitly

`tearoom collab restart` stops one Room-role panel and starts its configured
command again, refusing while the panel is working and refusing, without
`--confirm`, while a submitted or uncertain delivery still needs
reconciliation. It is also how a changed role command reaches a running role.
Tearoom still stores no conversation identifier and resumes nothing: a
replacement starts the configured command as a new conversation, and a new
Agent rebuilds context from Room records. This refuses a hidden panel swap
during unreconciled work, and it refuses to promise continuity Tearoom cannot
observe.
A terminal UI can report `idle` before its own setup ends, so the first
delivery to a replaced panel may be uncertain; that limit is recorded rather
than papered over. The contract is in
[collaboration delivery](architecture/collaboration.md#conversation-continuity-context-hygiene-and-replacement)
and [cli.md](reference/cli.md#service-and-runtime-commands); evidence is in
[evaluations](evaluations.md).

## 2026-11-10 — Continue a Room-role conversation across wakes

The owner chose a continuing Agent conversation per Room-role instance: the
first wake creates it, later wakes deliver to it, and busy work queues. A panel
is not the conversation itself. Replacing a panel must not silently replace
the conversation; an intentional fresh conversation is explicit and follows
reconciliation of pending work. This refuses treating every wake or missing
panel as a fresh conversation. Reopen if a concrete Agent cannot resume or a
replacement workflow needs a different recovery contract. The intended behavior
and current gap are in [collaboration delivery](architecture/collaboration.md#conversation-continuity-context-hygiene-and-replacement)
and [status](architecture/status.md#open-verification-post-cutover); this decision adds no product entity.

## 2026-11-10 — Add a loopback browser face, not a hosted service

A person asked for a small local browser interface over the existing Room
tree: navigate Rooms, read their history, and send messages with explicit
`@role` addresses. `tearoom web` now serves that view from the same binary and
workspace. The page reads through the Store seam and appends through the same
message composition as `send`, so address resolution, content encoding, and
record ownership keep one implementation. It adds no product entity, stored read
cursor, or write path.

This does not restore the retired hosted HTTP face or reopen the hosted
control-plane refusal. The listener binds only `127.0.0.1`; requests with a
non-loopback `Host` are refused, the page carries a per-process random token
for API calls, and cross-origin writes are refused. The page has a restrictive
Content Security Policy and no CORS header. At the time, the black-box
`cli_web` test in `make test` covered the room state, history, addressed append,
and rejected host/origin/token cases. The visual surface is deliberately
plain: a neutral canvas, system UI type, a room rail, grouped messages, and a
compact composer. Decorative variants were rejected; conversation remains the
main surface.

## 2026-11-10 — Delete a leaf Room, and say "init" when creating

`room delete --room <name> --confirm` removes a leaf Room with its record
stream, roster, and Herdr binding, refusing children and unresolved
deliveries so irreversible loss is always a confirmed act. Creation verbs are
now uniform: `role define` became `role init` with no alias, per the
clean-break policy. The contract is in
[reference/cli.md](reference/cli.md#rooms).

## 2026-11-09 — Give each Room its own Herdr session

Each Tearoom Room should open in its own named Herdr session, with that Room's
role panels as tabs inside it. A shared session becomes cluttered when it
contains the workspaces for many Rooms, and asking people to navigate opaque
workspace and tab IDs exposes Herdr's layout instead of the Room they want.
This is now implemented with separate local sessions. Implementation status and the current contract are
in [agent-integration.md](reference/agent-integration.md).
Revisit the mapping only if real use shows that room-level sessions make
opening, resuming, or cross-Room work harder.

## 2026-11-09 — Retire unused role definitions safely

Role definitions can be removed after Room assignments and unfinished
deliveries are resolved. Deleting a definition neither stops an existing Agent
nor removes Room records. The command and its checks are in
[reference/cli.md](reference/cli.md).

## 2026-11-09 — Explicit recipients take precedence

When a message supplies explicit recipients, only those roles receive it;
otherwise body mentions choose recipients. This replaces the earlier union,
which could wake a person mentioned only as context. The current contract is
in [reference/cli.md](reference/cli.md). Existing records retain their stored
recipients; changing the rule does not rewrite history.

## 2026-11-09 — Keep the everyday journey small

The main journey is to prepare reusable roles as needed, create a Room, and
work and review in its shared conversation. Preparation remains editable.
Room moves and other lower-frequency operations are not prerequisites for
that journey; their existing implementation remains documented in the CLI
reference while their place in a simpler command surface is reconsidered.
Revisit the choice when a concrete reorganization need is demonstrated.

## 2026-11-09 — Repository work does not require self-hosting

Developing Tearoom no longer requires its own Room workspace. The repository
and documentation carry the working context; any local workspace is preserved
but is not a prerequisite. Revisit self-hosting when it has a concrete benefit
and its workspace can be used safely with the current release.

## 2026-11-09 — Status is not a CLI concept

Three surfaces used "status" for different things: a Room overview, a roster
flag, and a delivery ledger. The overview command is gone; `room roles
--observe` asks hc for observed panel state, and `collab deliveries` prints the
durable delivery ledger. Observation is an explicit flag; a ledger is a noun.
The command contract is in [reference/cli.md](reference/cli.md).

## 2026-11-09 — Remove the template launch concept

Roles are Tearoom's entity; the optional hc-template field imported a second
launch concept and duplicated role instructions. A role now launches only its
`command`; hc's interactive-start-and-wait-for-status path remains. The earlier
template-based acceptance evidence is withdrawn, and the direct-command
cross-product rerun is pending.

## 2026-11-09 — Move Rooms without deleting their history

The owner clarified that reorganizing work means moving a Room, not deleting
it. A move changes only its parent; names, records, descendants, role bindings,
and quoted `room#seq` references stay intact. Subtree reads follow the new
position. This settles the earlier open question about moves; renaming remains
open because it would change quoted addresses. The command contract is in
[reference/cli.md](reference/cli.md).

## 2026-11-09 — Keep the project's own workspace local

The project's own `.tearoom/` workspace is no longer committed: the owner
asked for the unpublished history to be rewritten without it and the
directory gitignored. This supersedes the 2026-11-07 decision to carry the
room tree in git; the layout capability stands (a workspace can still be
committed and travel with a checkout), but this repository keeps its working
state on the machine. The unpushed commit range was filtered to remove every
`.tearoom` path, the three record-only commits became empty and were pruned,
and `go-final` was re-tagged on the rewritten commit. Reopening condition:
when the room memory must travel with clones again, the owner re-decides.

## 2026-11-09 — Two concepts: remove the notification and HTTP faces

The kernel is now exactly two concepts: Room and Record. The third concept —
the notification envelope — had no consumer: the collaboration dispatcher
scans Room records from its durable boundary instead, `watch` had no test, no
gate coverage, and no caller besides the retired herdr waker, and the
loopback HTTP face served every recorded Agent journey zero times while the
same journeys ran through the CLI in one checkout. The 2026-11-07 design made
"notify externally, wake elsewhere" the wake contract; the 2026-11-08 hc
integration became the real wake path, and what remains of that old contract
— "observe by reading" — is now stated plainly: later records are observed by
reading again from a remembered boundary.

Removed: the `watch` command and its envelope, the `server start` command,
the `TEAROOM_SERVER` client mode, the transport layer (`rust/src/transport.rs`
and its dependencies), `scripts/waker.sh`, and the serving and HTTP reference
pages. E1 and E2 lost their HTTP legs — every other check stands, and E2's
restart leg became a plain cross-process leg. The reopening condition is a
real integration that cannot live as a caller-side read loop: if a second
consumer of record streams needs a served or pushed interface, the case goes
through product.md first.

## 2026-11-08 — Port the kernel to Rust and retire the Go implementation

The shipped binary is now built from `rust/` with Cargo. The format-4
room-tree contract is unchanged — E1 and E2 run through the shipped Rust
binary, and a hand-run differential proved keyed JSON interoperable in both
directions against the final Go build ([evaluations.md](evaluations.md)).
The move retires the Go toolchain traps (macOS test linking, the module
proxy), lets each release target build on its native runner, and drops the
pure-Go SQLite driver entirely.

Two refusals come with it. First, the automatic format-2/3 → 4 migration is
gone: the Rust store refuses legacy markers on open without touching the
database, because an automatic migration could run while an old process is
still writing; migrating such a workspace is a one-time operator step with
the final Go release, preserved at tag `go-final`. Second, the Go
implementation leaves the tree rather than staying as an unbuilt parallel:
it remains reachable at `go-final` and serves as the prebuilt baseline for
the ignored `go_compat` differential test. The reopening condition for both
is a real workspace that must cross the boundary — the Go-era release
performs the migration; nothing here blocks it.

## 2026-11-08 — Retain unverified role signatures

The user chose not to restrict signatures after the role-independence pilot
showed an Agent can write under another role's label. Signatures remain
unverified; independent review therefore requires evidence beyond the label.
The failed pilot is recorded in [evaluations.md](evaluations.md).

## 2026-11-08 — Propose a recoverable hc delivery boundary

Recorded the local role-to-panel and directed delivery proposal in
[architecture/collaboration.md](architecture/collaboration.md). Room history
remains the source of messages; hc provides terminal execution, while a local
integration scans and reconciles delivery. The design refuses to treat a
terminal send as task completion or promise exactly-once execution. Encoding,
agent readiness and interrupted delivery still need real validation.

## 2026-11-08 — Put collaborators together in their Room

A Room is the shared working conversation, not a role-specific lane. Its
configured collaborators may include implementers and independent reviewers;
they exchange records and directed mentions in that Room. Reusable role
definitions are separate from Room participation, and each Room-role binding
has its own hc panel. Coordination between distinct Rooms takes place in a
common ancestor Room. This supersedes the earlier requirement that review occur in a
separate Room, while retaining review by a different Agent. The product
contract and outstanding runtime details live in [product.md](product.md) and
[domain/open-questions.md](domain/open-questions.md).

## 2026-11-07 — Design Room collaboration as group chat

The product direction now includes discoverable Room collaborators, broadcast
and directed messages, and hc as the Agent runtime and notification delivery
infrastructure. This supersedes the earlier refusal of @-addressing; it does
not restore admission or turn a signature into verified identity. A logical
Room collaboration surface is distinct from durable Room history. Delivery,
wake defaults, routing and recovery remain design questions, not shipped
capabilities. The canonical direction and proof obligations are linked from
[product.md](product.md) and [evaluations.md](evaluations.md).

## 2026-11-07 — Store the room tree as JSONL files, and let the project live in its own tree

The SQLite backend lived for one day and one purpose: prove the tree
contract on a transactional store. It did, and then the storage requirement
changed shape — the memory must be able to travel with git. One workspace is
now one `.tearoom` directory of plain files: `rooms/<name>/room.json`
(identity and the single parent link, omitted for a root),
`records.jsonl` (the stream, one JSON record per line, the same shape the
CLI prints), and `idempotency.jsonl` (the per-(author, key) retry ledger),
under a `store.json` marker at format 4. Appends serialize through one
flock on `.tearoom/lock` across room verification, idempotency resolution,
sequence assignment, and the append — the v0 file Store's proven pattern,
now carrying the tree. Reads take the shared lock and stay pure.

The boundary that follows is stated in the storage layout: sequence
guarantees hold within one checkout. Two clones that both append reconcile
like any other merged text.

`internal/relational`, the PostgreSQL adapter, and the gated battery were
removed with the SQL era (their green runs are recorded in
[evaluations.md](evaluations.md)); gorm and pgx left go.mod, and the
pure-Go SQLite driver survives only inside the one-time format-2/3 → 4
migrations, which read the retired databases once, write the JSONL layout,
delete the database, and rewrite the marker.

The same decision turns the tool on itself: the repository carries its own
workspace in `.tearoom/` — root Room for goal and acceptance, children for
implementation and review — committed to git, and AGENTS.md now points
contributors at the tree before they work. The `.gitignore` rule that
banished `.tearoom/` from version control was written for the old model and
is gone with it.

## 2026-11-07 — Converge the kernel: one room tree, one record stream, one signature

Retired the v1 model — Room + Actor + membership + credentials + hosted
service — and adopted the converged kernel: a single-parent room tree, one
append-only record stream per Room, and an unverified signature label. The
trigger was a design audit that found the coordination story living outside
the data model: agents collaborated through prompts and transcripts while the
Room only stored text, and every addition (admission, recipients,
credentials, a hosted control plane) guarded a boundary nobody had crossed.

What replaced what: membership/admission died (the workspace directory is the
trust domain); the `to` recipient field died (no @-addressing); credentials
and the hosted multi-room profile died (serving beyond one machine is a
future need); actor identity became a plain `author` label; status, closure,
and handoff became writing conventions. The tree arrives: each Room records
its parent, child lists are derived at read time, and each Room owns one
dense stream — a child's first record is seq 1.

Storage moves to format 3: one workspace database holds the whole tree
(`rooms.name/parent/head`, `events.room_id/seq/author/at/content`, the
per-(room, signature, key) idempotency ledger). The format-2 → 3 migration is
one-time on open: the old single room becomes a root named by its old
identifier and every author is kept verbatim; there is no compatibility
layer after it. The v1 code is preserved at tag `v1-final`; E7 and the
Render/Neon deployment files were removed with the
hosted profile; the PostgreSQL battery stays and must be rerun against the
format-3 schema.

Feasibility for the external half was measured the same day (herdr 0.9.5 +
codex 0.159.2, four experiments, all green — see
[evaluations.md](evaluations.md) hand-run evidence): start, prompt, and wait
are reliable; a fresh process recovered full state from a room alone. The
wake contract is `tearoom watch --json` plus an external waker; unattended
waking requires each tool's one-time trust dialogs and login to be
pre-cleared on the host.

## 2026-09-10 — Deploy the hosted profile live on Render + Neon

The hosted profile is live on the internet: the old `tearoom` Render service
was re-adopted for the current contract (branch main, env vars replaced with
the Neon pooled DSN and a fresh owner token — the stale hosted-admin secret
died with the old contract), and the first rollout surfaced a real
operational bug: the service still carried `healthCheckPath: /healthz` while
the new binary no longer served it, so the platform probe failed and Render
kept the rejected-contract container answering. GET /healthz was re-adopted
(precedent: the pre-cutover platform check) and the rollout went live.

The live E7 journey then ran against `redacted.invalid` over Neon
PostgreSQL 18: room creation, per-Actor credentials, the four-step
continuation journey with token-free open reads, and the revocation matrix —
all green, zero manual relays. The transcript is recorded in
[evaluations.md](evaluations.md) hand-run evidence. Operational facts that
cost debugging time are in the serving runbook (removed 2026-11-09 with the
HTTP face):
the Render API requires a payment method on file even for free-service
creation (existing services are updated freely), and macOS ignores
SSL_CERT_FILE, which is why the client carries TEAROOM_CA_FILE.

## 2026-09-10 — Ship E7: remote readiness proven in make check

E7 shipped as `make target-remote`: the script starts a temporary PostgreSQL
cluster, fronts the hosted service with a standard-library TLS terminator,
and deterministically executes remote readiness — owner room creation over
https, per-Actor credentials, the four-step continuation journey through
ordinary read/send with token-free open reads, and the revocation matrix
(unauthenticated write, wrong-actor token, revoke, untouched history). The
expired token joined the negative matrix at the HTTP boundary, the gated
PostgreSQL battery and credential control ran green against PostgreSQL 16.15,
and the client gained TEAROOM_CA_FILE for private-CA TLS fronts. Remote
readiness is now a deployment gate that runs on every `make check`; putting
the hosted profile on a cloud host is operational work, not another proof.

## 2026-09-10 — Ship the remote profile: credentials, hosted service, and the served contract

Implemented the adjudicated authentication shape end to end. `internal/control`
issues write credentials for admitted actors — 192-bit opaque tokens shown
once, sha-256 at rest, room and actor binding, expiry, immediate idempotent
revocation — and the credentials table joined the format-2 schema additively.
`internal/transport` gained the exposed profile: reads stay open, writes
require a bearer whose actor is authoritative, and joins plus credential
management are owner operations; the local loopback profile keeps
self-asserted actors. `internal/hosted` serves many rooms of one deployment
database (postgres:// by DSN, SQLite for tests) behind /r/<id> URLs with
migrations on start and owner-only room creation. The CLI ships
`room credential issue|revoke`, `room init --server`, and TEAROOM_TOKEN; the
URL rule follows TLS reality (plaintext http stays on loopback). `auth login`
moved from target to reserved. The negative matrix — unauthenticated write,
wrong-actor token, revoked token, cross-room token, open read — is proven at
the control, transport, hosted, and CLI layers, and the CLI-level remote
journey runs the full loop against a hosted service.

What remains open is not code: running the gated PostgreSQL battery against a
real database, deploying the hosted service behind TLS, and executing live E7
— the four-step journey with revocation — whose transcript belongs in
[evaluations.md](evaluations.md).

## 2026-09-10 — Cut the surface and settle the authentication shape

Shrank the product to the concepts the continuation story actually uses. The
CLI is now `room init|join`, `send` (`--as`, `--json`, `--idempotency-key`),
`read` (`--after`), `server start`, and `skill`. Removed: `room members`,
the `--to` flag (the `to` Event field remains domain and HTTP vocabulary with
no CLI writer), `--limit` (callers truncate — that is what caller-owned
boundaries means), `--wait` with exit code 3 and the invocation-wait transport
path (polling is a caller loop), and the `--store` flag together with the file
backend itself. `.tearoom` is one SQLite database in WAL mode behind the
format-2 marker; a pre-cut directory is an incompatible store and rollback is
the previous release with its data snapshot. Production Go shrank by roughly
600 lines and `cli.go`'s ratchet baseline dropped 567 to 456.

Adjudicated the authentication shape for the remote profile: one authorization
model everywhere — reads are open and the Room URL is the read capability;
credentials gate writes; Room creation and credential issue/revoke stay owner
operations. A credential is an opaque random token, hashed at rest, printed
once, and distributed over the operator-controlled channel; revocation blocks
further writes without touching history. There are no credential scopes, no
read authorization, and no local login state. GitHub OAuth device flow is
reserved as a future issuance ceremony in front of the same credential model,
reconsidered only when a deployment needs identities the operator channel
cannot name. TLS remains a deployment requirement because bearer tokens ride
the write path.

E1 was rewritten over the local SQLite room plus the loopback HTTP service and
E2 over pure boundaries and restarts; both ship in `make check`.

## 2026-09-09 — Reduce the product to one CLI continuation story

Adopted one user story: Actor A writes, Actor B in another process or Agent
product pulls the Room through the CLI, B writes back, and A or Actor C pulls
the new result. Human participation and process restart are conditions of that
same loop, not separate stories. The foundation contract, remote deployment,
identity, credentials, and database parity are supporting requirements.

Rejected the share-page and context-link direction adopted earlier that day.
There is no browser replay, snapshot publication, link command, implicit Room
fork, or continuation Room. An external operator or Agent product supplies the
Room connection and starts the receiver; the receiver uses ordinary `read`
and `send` with JSON/JSONL. Local and remote profiles keep that same interface,
with remote adding only connection security and identity.

Removed `competitive-analysis.md` because its current positioning depended on
the rejected context-link thesis. The measured plain-file falsification remains
in [lessons/rival-falsification.md](lessons/rival-falsification.md); the removed
analysis and superseded decisions remain available in Git history.

## 2026-09-09 — Make the CLI the explicit top-level product contract

Separated the CLI reference into shipped and target surfaces. The shipped
section now records complete command, identity, output, wait, retry, and failure
behavior and corrects Actor selection: `room join` takes its Actor positionally,
while `room members` needs no Actor identity. The target section fixes one
command vocabulary for human login, remote Room creation, per-Agent credentials,
snapshot links, and continuation Rooms while marking every unimplemented
surface plainly.

The evaluation registry now classifies core stories, contract and stress
scenarios, distribution, remote ownership, and deferred policy. Each active
story has an expected CLI journey; individual command semantics remain owned
only by the CLI reference. This makes the command line the top-level acceptance
boundary without creating separate local and remote products.

## 2026-09-09 — Make local and remote one deployment-shaped product

Adopted one service across local and remote deployment. SQLite is the target
local database and PostgreSQL the remote database; network, identity, object
storage, and process supervision are deployment adapters. Room, Actor, Event,
commands, HTTP behavior, authorization decisions, migrations, errors, and
acceptance journeys remain shared. Local setup may bootstrap an owner but does
not define a second trust model after bootstrap.

The evaluation sequence was compacted after the retired wake gate: current
remote hardening is P2. Older entries keep their historical gate labels.

Rejected separate Local and Hosted editions, separate server entry points, and
remote-only product behavior. The current file backend remains a portable
implementation while it satisfies the same Store contract; its long-term
retention requires evidence that SQLite cannot serve that use case. Reopen the
single-service decision only if a required infrastructure difference cannot be
contained behind the existing boundaries without changing the Room contract.

## 2026-09-09 — Retire history and deferred design; consolidate the domain page

The docs tree had grown to 39 documents for a three-entity kernel: 38% of it
described things that do not exist or no longer govern, and the core
addressing invariant was restated in 15 files. Deleted, with successors:

- `architecture/activation.md` (427-line superseded design) — the refusal and
  its reopening condition live in [product.md](product.md); the design is in
  Git history.
- `architecture/model-discussion.md`, `architecture/convergence.md`,
  `operations/p0-room-cutover.md` — completed rationale and migration process;
  their surviving decisions were already in this log, and the command surface
  is owned by [reference/cli.md](reference/cli.md).
- `architecture/hosted-plan.md`, `domain/hosted-identity.md` — deferred-phase
  design; the adopted remote-facing slice and journey live in
  [product.md](product.md).
- `domain/problem.md`, `domain/boundaries.md`, `domain/security.md`,
  `domain/agent-experience.md` — merged into
  [domain/concepts.md](domain/concepts.md), which now states the addressing
  invariant once and links to it.

`architecture/status.md` shrank to current implementation state plus open
work; migration stages moved to this log. Inbound links were fixed rather
than left dangling; historical log entries that name deleted files use plain
text, not links.

## 2026-09-09 — Adopt engineering-management mechanics: budgets, adjudication, evidence

Imported four mechanics from the sibling SKILLS workspace's governance design,
adapted rather than copied. AGENTS.md now states the budget clause (every
addition names what it replaces; unsure means no change), adjudication with
reopening conditions for open conflicts, and the hand-run evidence rule: a
suite never recorded has never run. [evaluations.md](evaluations.md) gains the
hand-run evidence table, first row the 2026-09-02 falsification. New
`make line-budget` ratchet (`scripts/check-line-budget.sh` +
`scripts/line-baseline.txt`): production Go files over 300 lines fail only
when new or grown past their recorded count; the four pinned files are
`cli.go`, `contract.go`, `relational/store.go`, and `store/file.go`, and test
batteries stay review-governed. `check-docs.sh` was hardened to parse
frontmatter as real YAML, enforce type vocabularies per directory, require
index registration for every page, and reject invisible characters — it
immediately caught a genuinely broken (unquoted-colon) frontmatter in
`operations/p0-room-cutover.md`, fixed in the same change.

## 2026-09-09 — Adjudicate delivery as paste; define the context-link slice

Settled the open conflict from 2026-09-02: delivery of an Event to an absent
Agent is a paste, a context link, or an operator-owned external script, and
the in-product wake control plane is out of product scope. Story S4 moved to
`deferred`, evaluation E5 was removed, and gate P2 was retired. At that point
`architecture/activation.md` remained as a reference design; it
was later removed during the 2026-09-09 documentation consolidation recorded
at the top of this log. The replacement delivery slice is the **context link**
defined in [product.md](product.md): a
content-addressed, immutable snapshot URL with a human replay face and an
agent-readable face, growing through fork chains and continuation rooms
before any account machinery. A chat thread carrying links is a transport,
never a Room; publish is an explicit act outside the membership boundary.
`competitive-analysis.md` recorded the share-link
landscape — vendor-bound share surfaces, A2A's 2026-08-17 entry into the
Agentic AI Foundation alongside MCP — and two new falsifiers (handoffs
staying inside one product; receivers who only view). S9 and E8 enter the
registry as the link journey; [evaluations.md](evaluations.md) and
[status.md](architecture/status.md) carry the gate changes.

## 2026-09-02 — Execute the S1 falsifier against a plain-file rival

Ran the comparison [evaluations.md](evaluations.md) requires for S1 and recorded
the outcome in [lessons/rival-falsification.md](lessons/rival-falsification.md).
An append-only JSONL file plus a line number matched this project on
per-participant boundaries, full-history recovery, and replay of an earlier
range. Full reads cost 22.4 ms against 20.1 ms for a single-Event incremental
read over a 2,000-Event Room, so incremental reads are not a latency feature;
their remaining value is the meaning *what is new for me*, worth about 93,000
tokens of context per full read. Concurrent appends stayed whole for sixteen
processes from 4 KB to 1 MB, so coordinated appends are not a differentiator
either; the earlier contrary measurement was invalid because the rival used
buffered shell `printf` rather than one `write()` per record. Activation reached
usable at-least-once semantics in about sixty lines of external shell over
existing primitives, which conflicts with
`architecture/activation.md` specifying it as a
product layer. That conflict is left open rather than reconciled. What survives
is convenience — admission, addressing, dense sequences, the alternate Store,
server mode, one error envelope — not a demonstrated product position.

## 2026-08-30 — Define the public binary release boundary

The canonical release contract is recorded in
[operations/releasing.md](operations/releasing.md): private source, public
binary artifacts in R2 only, immutable version prefixes, a mutable
`latest.json` pointer, SHA256 verification, credential rotation, and matched
format-2 rollback snapshots. The `Release` workflow and its actual package,
check, and upload steps are described there without conflating package checks
with the separate `make check` project gate.

## 2026-08-30 — Execute the P0 clean-break cutover

The clean break planned above shipped as one cutover branch, in three
implementation waves plus the CLI, deletion, and documentation passes:

1. **Core and file store** (`internal/core`, `internal/store`): the minimum
   Room/Actor/Event contract, `format: 2` marker gate, and the file backend on
   the new `Store` interface.
2. **Relational and transport** (`internal/relational`, `internal/transport`):
   the SQLite/PostgreSQL Store on the same contract and the HTTP server/client
   with the unified error envelope, `X-Tearoom-Actor`, `Idempotency-Key`, and
   server-side `wait`.
3. **CLI** (`internal/cli`, `cmd/tearoom`): `room init|join|members`, `send`,
   `read`, and `server start` only; exit codes 0/1/3/4; plain text encodes as a
   JSON string; `--after e<seq>`, `--limit`, `--wait`, `--idempotency-key`;
   loopback-only serving in P0. The `event` group, session files, cursor, typed
   Event flags, `TEAROOM_HOME`, and `--caused-by`/`--body`/`--data` are gone.
4. **Deletion per the manifest**: the eight shell suites, `internal/control`,
   `internal/hosted`, `internal/cli/hosted.go`, the `web/` SPA, the deployment
   files, and `operations/deploy.md` were removed, not aliased.
5. **Evaluations**: `target-room` (E1) and `target-replay` (E2) ship as
   executable scripts inside `make check`; S1 and S3 became proven; the legacy
   suites are recorded as removed in the registry.
6. **Docs**: status, reference, operations, product, and design documents were
   rewritten to the shipped surface. The hosted implementation is deleted and
   its design deferred, secured by a user login identity rather than
   Actor-as-secret. The cutover is recorded here, newest first.

## 2026-08-30 — Record the P0 cutover execution contract

The clean break is now executable from one document:
`operations/p0-room-cutover.md`. It fixes the
target Store/CLI/HTTP contract, the Luna A/B/C wave ownership, the integration
order, the test loop, and the deletion manifest. Two decisions were locked
during review: the shell smokes (`pg-smoke.sh`, `smoke-sqlite.sh` included)
are deleted rather than rewritten — PostgreSQL validation lives in the gated Go
battery and SQLite is covered by the `target-room` evaluation — and
`architecture/status.md` itself is rewritten at cutover, because the hosted
implementation is deleted (not adapted) while the hosted product design stays
as a deferred, login-identity-based future.

## 2026-08-30 — Choose a clean-break implementation migration

The adopted Room/Event model will replace the pre-convergence implementation
without command aliases, dual Event schemas, cursor-session import, directed
visibility fallback, old HTTP request shapes, or a deprecated Store path. Each
implementation phase must cut its owned layers, callers, tests, examples, and
docs over together. Rollback uses a matched Git/deployment revision and a
pre-cutover data snapshot; it is not an in-product compatibility mode.

The normative route is now [product.md](product.md) for product facts,
[architecture/status.md](architecture/status.md) for implementation phases,
[evaluations.md](evaluations.md) for proof, and [reference/](reference/index.md)
for target interfaces. The old Agent skill was removed because executable
instructions for the old CLI would keep routing Agents into the rejected model;
a new skill is created only when the target CLI exists.

## 2026-08-30 — Adopt the minimum Room and optional activation model

Promoted the conclusions in
`architecture/model-discussion.md` into the
authoritative product design. The Room now owns one complete history visible to
every member; `to` is public addressing rather than privacy; reads have no
implicit Actor checkpoint; ordinary append has no hidden freshness precondition;
and the common target surface is `send` plus side-effect-free `read`, with
waiting as a read mode. The minimum Event is `seq`, `actor`, `at`, optional
`to`, and `content`; protocols may encode richer meaning in content without
promoting `type` or `caused_by` into the kernel.

Agent activation is an optional application above the Room. A runtime binding
and activation policy may elect an addressed Event, launch or resume the stable
Actor, and pass an Event reference so the Agent reconstructs context from the
Room. Activation delivery state is explicit operational state, not Actor read
progress or proof of task completion.

This entry records a product decision, not a shipped implementation. The v0.1
code still has saved cursors, mandatory stale-write checks, directed visibility,
typed/causal Event fields, and `event send/list/watch`; the migration and the
offline-activation proof remain open in
[architecture/status.md](architecture/status.md) and
[evaluations.md](evaluations.md).

## 2026-08-29 — Record the model discussion draft

Captured the first open design discussion as
`architecture/model-discussion.md`. The file
was subsequently rewritten and adopted on 2026-08-30; this entry describes its
historical draft state rather than its current contents.

## 2026-08-29 — Take the hosted stack live: Render + Neon + Cloudflare Pages

Deployed the real thing for the first time. The service runs on **Render free** (Singapore, Docker, `[redacted deployment address]`), the database on **Neon free** (`[redacted project identifier]`, also Singapore, auto-suspend 5 min idle), and the management UI on **Cloudflare Pages** (`[redacted deployment address]`). Verified end to end against the live service: healthz, dev-admin login, room creation, credential issue, actor registration, event append + read, and the CORS matrix (preflight 204 for the Pages origin, foreign origins get 401 with no headers).

The live deployment surfaced two real gaps that the runbook had not caught:

1. **A platform service without an explicit start command cannot serve.** The dashboard-created service ran the image's bare entrypoint and exited immediately. Fixed by making the image default to `hosted serve` (`$DATABASE_URL` interpolated at container start) — `54f90f4`. A platform start command still overrides it.
2. **`TEAROOM_CORS_ORIGIN` was never read.** The `--cors-origin` flag defaulted to empty, so an env-driven service silently served without CORS. The flag now defaults to the env var — `29ef535`.

Operational notes recorded: Render's API types (`web_service`), the env-vars endpoint is a full-replacement `PUT` with a bare array body, the API requires a payment method on file even for free services (dashboard action, no API bypass), and neonctl 4.x auth is `neonctl auth` (browser) or `NEON_API_KEY`. The admin token lives at `~/.tearoom-admin-token` and in the service's `TEAROOM_HOSTED_ADMIN`.

## 2026-08-29 — Complete the implementation queue: polling, deployment files, management UI

Shipped all three steps of `architecture/hosted-plan.md`'s implementation queue, each green in `make check` before its commit:

1. **Client-side watch polling** (`refactor: poll event watch from the client instead of the server-held wait`, 624f09d). `eventWatch` now reads on an interval for every store, exactly like the local branch; the CLI's waiter interface is gone. Watch's command surface, skill text, and demo semantics are unchanged — hosted-demo still proves the handoff matrix, now carried by polls. `transport`'s `wait`/Broadcaster stays as the optional LAN optimization.
2. **Deployment files** (`feat: add the deployment files`, 1367630). A multi-stage `Dockerfile` (static `CGO_ENABLED=0` build into alpine, non-root user), the `render.yaml` blueprint, and the runbook at `operations/deploy.md` (deleted at the cutover; its deployment
was never re-adopted): Neon project + pooled DSN → `tearoom hosted init-db` → admin token → Render free-tier web service → end-to-end verification → TLS/domain notes → the 2026 free-tier constraints. The server gained `GET /healthz` (no credentials) for the platform health check.
3. **Management UI** (`feat: allow a configured CORS origin`, 00c31aa; `feat: list room credentials for the management UI`, 0cf0344; `web: build the hosted management UI`, c289d1d). A deliberately thin React + Vite static SPA in `web/` — rooms, credentials, room history — in the recorded Vercel/Claude-style minimal tech, built to `dist/` for Cloudflare Pages (`VITE_API_BASE` + `--cors-origin`). Supporting server work: CORS for one exact configured origin (preflight 204, foreign origins get no headers), and `GET /api/hosted/rooms/<id>/credentials` returning a hash-free `CredentialView` — the at-rest token digest never leaves the server.

## 2026-08-29 — Decide watch's wait moves to the client; settle the free deployment

Re-examined the server-held long-poll: coordination tolerates seconds of latency, so the long-poll was over-engineering. `event watch` keeps its batch semantics and its place in the skill and the demos; the wait moves to the CLI — the same `Read` + interval loop the local mode already runs. The hosted server is therefore a stateless read/append/register API; Phase 1's `wait` parameter and per-room broadcaster remain only as an optional self-hosted-LAN optimization.

With the server stateless, the deployment settles (`architecture/hosted-plan.md`): **Render free tier** hosts the Go service — 750 free instance hours/month exceed the longest month's 744, spun-down time does not consume hours, and client polling keeps the instance awake in practice, so it is genuinely 24/7 at $0. **Neon free** holds the database (Render's free PostgreSQL expires 30 days after creation by design). **Cloudflare Pages** hosts the management UI — a React + Vite static SPA calling `/api/hosted/*` with a Bearer token, the only free static host with unlimited bandwidth and no commercial-use ban (Vercel's Hobby plan forbids commercial use; Netlify's 300 build minutes are too few). Visual direction: Vercel/Claude-style minimal tech — restrained layout, generous whitespace, precise type. An all-Cloudflare rewrite stays out of scope until the product proves itself.

## 2026-08-29 — Ship hosted Phase 1: the multi-tenant server

Implemented the first executable slice of the hosted product (`architecture/hosted-plan.md`): a control plane and a per-room event API in front of the unchanged Room/Actor/Event kernel, all in `make check`.

`relational` became multi-tenant: the `RoomID` sentinel is now a per-store `roomID`, `New(db, roomID)` makes the Store a cheap value object over a shared `*gorm.DB`, and `OpenURL(dsn)` opens PostgreSQL by URL while local use keeps `Init`/`OpenAt`. New `internal/control` owns the control plane (`ctl_accounts`, `ctl_memberships`, `ctl_credentials`, own migration chain): credentials are opaque `tr_` tokens — 192 random bits, sha256 at rest, bound to (room, actor, capabilities, expiry), plaintext shown once, individually revocable. New `internal/hosted` serves management routes (`/api/hosted/*`, dev admin bearer) and the authenticated event API (`/r/<room-id>/api/*`): a middleware resolves the Bearer to a credential, checks room binding, actor binding, and capability, then delegates to that room's own transport server with its own long-poll broadcaster. Wrong-room tokens answer 401 so they cannot probe room existence. The CLI gained the `hosted` group (`init-db`, `create-room`, `issue-credential`, `revoke`, `serve`); clients needed no new surface — `TEAROOM_SERVER` points at `/r/<id>` and `TEAROOM_TOKEN` carries the credential.

`scripts/hosted-demo.sh` (E8, 15 checks, deleted at the cutover with the hosted
implementation) proves the hosted stories S6–S8: a handoff through credentials with session resume, and the negative matrix — no token 401, wrong-room 401, actor mismatch 403, read-only append refused (CLI exit and HTTP 403), revoked bob dead while alice works. PostgreSQL validation stays gated behind `TEAROOM_TEST_PG` (`make pg-smoke` + a `pg_test.go` battery that mirrors the SQLite suite); both skip with a notice without a DSN. The GitHub OAuth exchange is the stub `login` route; S5 stays open as pending evidence.

## 2026-08-29 — Run the harness with real agents and close the remaining stories

Ran the harness workflow with three real agents (one planner, one generator, one evaluator, each an independent agent session) on a shared Room server. Each learned the CLI from the skill, then the loop ran end to end: plan → generate → revise → generate v2 → approve → close, threaded by `caused_by`. Measured send latency 13–31 ms and event-to-delivery latency 18–20 ms over local HTTP; no stale writes, no retries needed. The agents' skill feedback (flags not in the reference, watch batch semantics, feed shape) went back into SKILL.md.

Then shipped the two remaining story scenarios. `scripts/game-demo.sh` plays one Werewolf round as a protocol over directed role Events (E6, story S3): a moderator deals three private roles, night actions reach only the moderator and their sender, the day is public — 13 checks. `scripts/worktree-demo.sh` proves one Room across two real git worktrees (E7, story S4): worktrees keep no local Room, handoffs cross them by `watch`, later processes resume cursors — 9 checks. Both ran inside `make check` until the clean break deleted them with the old contract they proved; the evaluation set then marked every story except the hosted ones proven.

## 2026-08-29 — Establish the bidirectional evaluation set

Added [evaluations.md](evaluations.md), the single registry mapping every user story to the evaluations that prove it: stories S1–S10 with explicit statuses (`proven`, `open`, `deferred`), evaluations E1–E7 (`shipped`, `planned`), and two mapping tables the new `make check-evals` verifier requires to agree with each other and with the statuses. Shipped suites now carry a machine-checkable `# Evaluation:` marker, and story documents name their registry IDs. Everything previously scattered as prose — the untested game protocol (S3), the unmeasured cross-worktree Room (S4), the deferred hosted stories (S5–S10), PostgreSQL validation — is now marked, tracked, and checkable in one place.

## 2026-08-29 — Add the harness workflow user story

Added the harness workflow page (later removed with the v1 model): a planner, a generator, and an evaluator run one plan/generate/evaluate loop through a Room with no human relay. The loop is a protocol over Events — `watch` for handoff, `caused-by` for chaining, directed Events for private reviewer notes, stale-write refusal as the resync signal — not new kernel entities. `scripts/harness-demo.sh` ran the story against the shipped binary inside `make check` (deleted at the clean break with the old contract); it closed the first evidence gap of [status.md](architecture/status.md), the task protocol outside the kernel.

## 2026-08-29 — Ship the relational Store on SQLite

Added the ORM-backed relational Store behind `core.Store`, shipped on SQLite: `tearoom room init --store sqlite` creates a GORM-managed `room.db` (pure-Go `glebarez/sqlite` dialector, so release binaries stay static), the choice is recorded in `.tearoom/store.json`, and every command and the server dispatch on it. The append contract that `flock` enforces in the file Store — cursor freshness, idempotency, dense ordering, admission, recipient validation, visibility — is enforced by one append transaction: lock the Room head, validate, resolve the idempotency key, compare the cursor, insert the immutable Event, advance the head, commit. Schema changes are versioned migrations applied at open. A shipped-binary smoke suite proves the same invariants over SQLite, including through the HTTP server; PostgreSQL validation remains pending behind the same schema and migrations.

## 2026-08-29 — Hold `event watch` on the server instead of polling

Replaced the client 250 ms poll loop with a server-held long-poll. `GET /api/events` gains a `wait` parameter, capped at 60 seconds; the server returns as soon as a visible Event appears and otherwise returns an empty Feed when the wait elapses. Appends through the server wake waiters directly, and an idle fallback probes the Store for out-of-band writes without taking the lock or scanning the log (`core.Probe`; the file Store answers by stat). The CLI slices long waits into 30-second requests against a server and keeps polling only for local Rooms.

SSE stays deferred: `event watch` returns batches and exits, so a long-poll matches its semantics with less machinery.

## 2026-08-29 — Ship the cross-agent skill

Added `.claude/skills/tearoom/SKILL.md`, the first cross-product integration
surface at the time. It taught the pre-convergence `event send/list/watch`
contract and was removed by the 2026-08-30 clean break so Agents would not be
routed into the rejected model.

## 2026-08-29 — Record the competitive landscape and its priorities

Added `competitive-analysis.md` (later removed): the 2026 protocol, memory, and coding-agent market; the claim that the coordination contract A2A and MCP leave undefined is Tearoom's layer; and three near-term priorities — a server-held wait for `event watch`, the relational Store first on SQLite, and a cross-agent skill over the CLI before any MCP server.

Kept [product.md](product.md) authoritative over scope; the analysis only orders work already named there.

## 2026-08-28 — Set the hosted product and persistence direction

Kept the current local file Store as a valid implementation and set the next storage path as an ORM-backed relational Store: SQLite for local use and PostgreSQL for hosted operation. The ORM remains below `core.Store`, and database transactions must preserve the existing cursor, ordering, idempotency, admission, and visibility invariants.

Defined the hosted user journey around GitHub sign-in, account or organization ownership of Rooms, and separate revocable credentials for agents. Hosted account, membership, credential, and billing records belong to a control plane around the Room rather than adding entities to the Room, Actor, Event kernel.

## 2026-08-28 — Shorten the common Event path

Separated workspace lifecycle (`room`) from the service process (`server`) and kept normal interaction under `event`. Removed the explicit Actor command: Event operations register the named Actor automatically. Added per-Room, per-Actor client cursor state so ordinary use is `event send`, `event list`, and `event watch` without protocol bookkeeping; explicit `--cursor` and `--id` overrides remain for advanced clients. Real Agent trials showed that callers naturally guessed `--body` and `--id`, so those names replaced the less direct request-id spelling.

## 2026-08-28 — Group the CLI by product resources

The intermediate design replaced the flat command list with `room`, `actor`, and `event` resource groups. It established nested help and JSON defaults, but exposed domain nouns more directly than users needed; the later command-surface decision above supersedes it.

## 2026-08-28 — Replace the task model with Room, Actor, Event

Replaced Workspace, Agent, Thread, Lease, Gate, and the separate ledger with three core entities: Room, Actor, and Event. Removed the derived board packages instead of retaining a parallel compatibility model.

Introduced Room, Actor, and Event as the core model. Task coordination, worktree handoff, approval, direct messages, and games became Event protocols rather than kernel entities.

Every append still carries an expected cursor and idempotency key. The CLI supplies them from local session state on the common path, while explicit protocol clients may provide them directly. The Store rejects stale views, assigns one dense Room sequence under `flock`, returns the original Event for an identical retry, and filters directed Events by Actor.

Replaced the previous task-specific tests with direct Store, HTTP, real-binary, cross-process, cross-session, and cross-product checks.

## 2026-08-28 — One binary, no browser interface

Removed the WebAssembly frontend and separate server binary. `tearoom server start` now exposes an existing local Room from the same executable used by clients.

## 2026-08-27 — Establish repository boundaries

Adopted the repository working rules, separated domain contracts from file persistence and outside transports, and organized durable documentation as an indexed Markdown bundle.
