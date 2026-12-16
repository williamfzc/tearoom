---
type: product
title: Product definition
description: Authoritative definition of Tearoom's Bots, Projects, Tasks, Workers, Record logs, push-hook delivery, and completion standard.
tags: [product, scope, authority]
timestamp: 2026-12-12
---

# Product definition

This document is the only authority for product scope. The implementation gap
is in [status.md](architecture/status.md#format-6-cutover), executable proof
in [evaluations.md](evaluations.md), machine-facing contracts under
[reference/](reference/index.md), and dated decisions in [log.md](log.md).
Historical behavior does not redefine this document.

## One sentence

**Tearoom is a collaboration system where a person sets up a team of Bots — each
with persistent identity and memory — collaborates with them inside Projects,
organizes deliverables as Tasks, and lets Bots instantiate task-bound Workers
over `herdr core` that execute in isolation and call back when finished.**

## Deployment and access

A single deployment works on its own. The design target is a mesh of
deployments that can connect to one another and exchange messages in both
directions, even when no user interface is open. Phones and computers are
access points to the same system. A computer can also run a deployment.
Clients pair directly with each deployment they use. Deployments exchange
messages directly over an existing network. Neither path requires a central
server, an intermediate Tearoom client or a hosted relay.

The primary case is an always-on server and a laptop, each running Tearoom.
Phone and laptop clients show Bots and Projects from paired deployments
together. Opening an item routes the action to its home without a separate
server-selection step. Putting the laptop to sleep leaves server-hosted work
accessible from the phone. See the
[two-deployment journey](architecture/remote-servers.md#proof-plan).

Each Project and each Bot has exactly one **home deployment** at a time.
The Project's home decides membership and orders its conversation and Task
history. The Bot's home manages its identity, memory and sessions. Their
homes can differ. Task state and deliverables follow the Project. A Bot can
participate in a Project without moving either one. Opening the Project on
another device does not transfer ownership.
The term **owner** still refers to the person using Tearoom.

A deployment is where a workspace runs. Connecting two deployments does
not by itself merge their data or grant either authority to execute on the
other. See [deployment boundaries](architecture/remote-servers.md) and
[current support](architecture/status.md#known-open-gaps).

## The four entities

| Entity | Sole responsibility |
|---|---|
| **Bot** | A long-lived collaborator with an immutable `id`, an editable display `name`, a global home directory (`bots/<id>/`) holding its identity (`SOUL.md`) and cross-project memory (`MEMORY.md`, `memory/`), and a `herdr core` launch command. A Bot is free-floating across the workspace and operates through the `tearoom` CLI. |
| **Project** | A top-level conversation space and Task container: an immutable `id`, a workspace-monotonic short `number` (`#1`, `#2`, ...), an editable title and optional description, an optional list of member Bots, a [shared folder](reference/storage-layout.md#file-contracts) organized by the owner and Agents, and one append-only conversation Record stream. A zero-Bot user Project is a pure Task workspace; each Bot's implicit 1-Bot Project backs Direct Chat; a multi-Bot user Project is a group. |
| **Task** | One concrete deliverable belonging to a Project: an immutable `id`, a workspace-monotonic short `number`, an editable `title` and `description`, optional normalized `tags`, an explicit `status` (`todo`, `in_progress`, `waiting`, `delivered`, `canceled`) with `status_note`, a task-scoped `files/` directory, and one append-only audit Record stream. |
| **Worker** | A temporary, stateless, one-shot execution instance bound to one **Task**: instantiated from an Agent CLI command/preset, a `prompt`, an optional `cwd`, and a `caller` (`(project_id, bot_id)`, `(task_id, bot_id)`, or `owner`). Runs in its own `herdr core` session, has no Bot home, writes its result to the Task, notifies an eligible Bot caller, and tears down cleanly on settlement. |

**Record** is the shared underlying storage primitive — one immutable,
append-only JSON entry with a dense sequence number, timestamp, and known
author inside a Project's conversation stream or a Task's audit stream.

Bot answers *who coordinates*, Project answers *which workstream and
conversation*, Task answers *which deliverable and state*, and Worker answers
*which isolated execution run is doing the job*. Fields and boundary rules live
in [domain concepts](domain/concepts.md); retired `Room`, `Direct Room`,
nested Room trees, Task rosters, one-hop `child_progress`
propagation, and Bot-aliased `dispatch` drafts are recorded in
[log.md](log.md).

Two words are used precisely. An **Agent** is the CLI program that runs a Bot
or Worker (Claude Code, Codex, Pi, Antigravity CLI); a Bot keeps its name,
home, and history when its Agent changes. The **owner** is the one person using
the workspace.

## Projects, Tasks, and Workers

Tearoom replaces overloaded multi-purpose Rooms with clean separation between
**control-plane conversation** and **execution-plane work**:

- **Projects (control plane):** every conversation with one or more Bots lives
  in a Project, while a user can also create a pure Task Project with no Bot
  members. There is no separate `Direct Room` entity: a direct chat with one
  Bot is simply a 1-Bot Project. Within one Project, each Bot has **at most one
  `herdr core` session** (`(project_id, bot_id)`), keeping project context
  isolated from other Projects while preventing unbounded cross-project context
  growth.
- **Tasks (shared work items):** a Task belongs to one Project and carries
  explicit `status` (`todo`, `in_progress`, `waiting`, `delivered`, `canceled`)
  and `status_note` stored directly on the `tasks` row and audited atomically
  in `task_records`. Tasks have no Bot `roster`; under Model B, Task comments,
  handoffs, Task-bound wakes, and Worker callbacks all route into each target
  Bot's unified Direct Project mailbox (`bot_inbox`) rather than launching
  separate per-Task Bot terminals
  ([collaboration.md](architecture/collaboration.md#one-warm-hc-session-per-bot-model-b)).
  Each Task owns `tasks/<id>/files/` for deliverables, logs, screenshots, and
  walkthrough reports.
- **Workers (execution plane):** when a Bot (or the owner) needs concrete work
  done on a Task — coding, research, testing, independent code review, or
  parallel shards — it instantiates one or more **Workers** bound to that Task
  (`tearoom worker spawn`) and ends its turn. A Worker is a one-shot instance
  of an Agent CLI command, not a Bot: it runs in a clean `herdr core` terminal
  (see [Worker working directory](domain/concepts.md#worker)), has no
  persistent Bot home, writes results to the Task, notifies an eligible Bot caller
  when it settles, and tears down cleanly. Follow-ups or fixes
  spawn a fresh Worker that reads Task history and `tasks/<id>/files/`.

A [Task workspace](domain/concepts.md#task) can point to a local directory,
including a Git worktree. Neither a Project nor a Task requires a repository.

## Everyday use

**Create Bots and Projects on demand.** The desktop opens directly into an
empty workspace rather than forcing a first-run gate; the owner creates Bots
and Projects from the empty workspace or left rail whenever ready, with locally
detected Agent launch commands prefilled in the Bot modal. Projects and Bots stay
decoupled in the interface — a Project needs no explicit Bot list up front.

**Direct Bots; track work in Projects and Tasks.** The owner talks directly with
any **Bot** in that Bot's conversation view to dispatch work across Projects.
That Bot uses the `tearoom` CLI to create or update **Tasks** inside a
**Project**, automatically becoming an assignee on Tasks it creates or spawns
**Workers** for, and ends its turn. When Workers settle, Tearoom wakes the
calling Bot with a push hook. On any **Task**, the owner sees a unified
progress timeline, answers embedded decision asks, or posts a comment that wakes
the Task's assigned Bots (`assignees`) plus any `@`-mentioned Bot.

**Pick work back up.** Reopening any Project, Task, or Bot shows durable state,
deliverables, Task timelines, and Bot memory. Even after idle release, restart,
or swapping an Agent CLI or model, a fresh Bot session resumes from conversation
history and active Tasks.

## Bots

A Bot is defined by its immutable `id`, editable `name`, standing instructions
(`SOUL.md`), cross-project memory (`MEMORY.md`, `memory/`), and full
`herdr core` launch `command` argv. Field rules live in
[concepts.md](domain/concepts.md#bot); on-disk layout lives in
[storage-layout.md](reference/storage-layout.md). Five product rules hold:

- **Identity is immutable; configuration is editable.** A Bot's `id` anchors
  its home directory (`bots/<id>/`), Project membership, Worker `caller` links,
  Record `author` values, and `TEAROOM_ACTOR`. Its display `name`, `SOUL.md`,
  and `command` can all change without breaking history.
- **The launch command is the Bot's, in full.** Tearoom runs each Bot inside a
  `herdr core` terminal by executing its `command` argv verbatim. Creation UI
  prefills editable presets from locally detected Agents — including unattended
  flags — and appends nothing silently. Model flags belong in the command.
- **The home is the working directory.** Every `hc` session started for a Bot
  runs in `bots/<id>/`. Tearoom generates cwd instruction files (`AGENTS.md`,
  `CLAUDE.md`) pointing at `SOUL.md`, `MEMORY.md`, and Tearoom CLI conventions,
  without overwriting owner- or Bot-owned Markdown files.
- **Free-floating CLI capability; scope by prompt.** A Bot can read and manage
  Projects, Tasks, and Workers across the workspace via the `tearoom` CLI;
  project-specific boundaries are expressed in its `SOUL.md` or Project thread
  rather than rigid permission matrices.
- **Known identity, local trust.** Every Record's `author` must be `owner`, an
  existing Bot `id`, an existing Worker `id` (on its bound Task only), or
  `tearoom` (runtime-only system events). Execution is local to the deployment.
  Cross-deployment execution requires a separate trust decision
  ([open-questions.md](domain/open-questions.md#serving-beyond-one-machine)).

## Desktop workspace

This section defines the design target (see [app.md](reference/app.md) and
[implementation status](architecture/status.md#format-6-cutover)). Tearoom is
one restrained work window that decouples **Projects** (pure Task progress)
from **Bots** (direct chat and cross-project dispatch), with `Needs you`
reserved in amber and CLI/admin mechanics kept beneath the UI.

- **Start directly in the workspace.** With zero Bots or zero Projects, the
  desktop enters an empty workspace inviting **New Bot** or **New Project**
  without a blocking setup gate.
- **Keep Projects and Bots decoupled on the surface.** The left rail holds two
  clean lists: **Bots** above (`+`) and **Projects** below (`+`). Selecting a
  Bot opens Direct Chat with that Bot and a decoupled **Settings** modal
  (Agent, launch command, role — zero Project lists). Selecting a Project opens its pure
  Task Board with no Chat tab and no Bot badges in the header.
- **High-signal Task Side Peek & assignee wakeups:** selecting a Task from any
  Project board or Bot chat chip slides open a focused **Task Side Peek**
  (**Layer 1**) showing title + completion criteria, a compact single-row
  **Status + Assignees** strip, a **Workers** tab with terminal and stop
  controls, a blocked-terminal callout, any embedded **Decision card** (`ask.options`), a unified
  chronological **Timeline** (Worker runs, deliverables, Bot reasoning, owner
  comments), and
  a docked bottom comment box (`Comment · wakes @assignee…`) that wakes all
  assigned Bots (plus any explicit `@Bot`). Dismissing a peek restores focus
  to the Task row or chat chip that opened it.
- **Terminal overlay (Layer 2).** Opening a Bot or Worker terminal attaches
  to its live `hc` session. Dismissing the drawer detaches the viewer and
  leaves the process running. See [overlay behavior](reference/app.md#desktop-behavior).
- **Needs you:** an amber owner-facing indicator derived live (never stored as
  a stale flag) from three separately named and separately cleared sources:
  **Needs your answer** (`ask`: unresolved owner decision), **Blocked
  terminal** (`blocked`: live `blocked`/`error` Bot or Worker `hc` terminal,
  cleared only in the terminal), and **Runtime attention** (`attention`: a Bot
  session that repeatedly failed to launch or acknowledge its inbox past retry
  budget). Historical `unconfirmed` or `lost` Workers remain inspectable but
  do not themselves require owner attention.

## Concept budget

The product has four entities: **Bot**, **Project**, **Task**, and **Worker**,
persisted over append-only **Record** streams (and optional **Wake** command /
timer triggers). A new need extends one of them or is a view over them; it does
not add a fifth entity. Launch presets, `Task.tags`, `Task.status`, open asks,
`Needs you` reasons, and `hc` session state are fields, projections, or runtime
bookkeeping — never peer entities.

## Invariants

- **One workspace per user.** Everything lives under `~/.tearoom` (overridable
  via `TEAROOM_HOME`); no per-project `.tearoom` workspaces exist.
- **One warm `hc` session per Bot (Model B).** Each Bot keeps one continuous
  warm `hc` session on its implicit direct-chat Project (plus one isolated
  session per explicit roster Project or side session), all sharing one Bot
  home (`bots/<id>/`). Task events route into the Bot's Direct Project
  `bot_inbox` without spawning separate per-Task Bot terminals
  ([collaboration.md](architecture/collaboration.md#one-warm-hc-session-per-bot-model-b)).
- **One `hc` session per `Worker`, bound to one `Task`.** Tearoom restricts
  Worker writes to the bound Task. [Session isolation](architecture/workers.md#worker-prompt-envelope-and-write-rules)
  does not sandbox the Agent process.
- **Decoupled Projects and implicit Bot direct chats.** User Projects
  (`direct_bot_id IS NULL`) are pure Task workspaces that require zero Bot
  members; each Bot owns one implicit direct Project (`direct_bot_id`) that
  keeps its sole Bot.
- **Explicit Task status with atomic audit.** Every change to `tasks.status`
  commits together with an immutable `task_status` Record in one SQLite
  transaction, so fast indexed status queries and full audit history never
  drift.
- **Append-only Record streams.** Project and Task Record streams assign dense
  increasing sequence numbers under one SQLite serialization boundary; accepted
  records are never edited in place.
- **Caller-owned read boundaries.** Reading is pure and repeatable from a
  caller-supplied `--after` boundary. The Store keeps no reader cursor.
- **Idempotent retries.** Callers may supply an idempotency key scoped per
  `(scope, author, key)` so uncertain retries return the original record.
- **Known authors only.** `author` is `owner`, an existing Bot `id`, the bound
  Worker `id` (on its Task), or `tearoom` (runtime-only).
- **Durable by default.** Bot homes, Projects, Tasks, files, and Record streams
  outlive any Agent process or terminal restart.

## Conversation, push-hook delivery, and runtime policy

Full delivery mechanics live in
[collaboration.md](architecture/collaboration.md) and
[workers.md](architecture/workers.md); key product rules:

- **Mailbox & aggregated push-hook delivery into Bot `hc` sessions:** every
  Project or Task event targeting a Bot commits atomically to its `bot_inbox`
  (Direct Project mailbox for Direct Chat and Task events, or the invoking
  Project mailbox for multi-Bot Projects), and Tearoom sends **at most one**
  lightweight doorbell push hook (`[TEAROOM HOOK]`) per ready session instead
  of replaying events one by one. Inbox reads are strictly read-only until
  explicit acknowledgment
  ([collaboration.md](architecture/collaboration.md#mailbox-bot_inbox-and-doorbell-hooks)).
  *PTY writes prove handoff, not consumption.*
- **Explicit `@Bot` addressing and Task comment wakeups:** only explicitly
  addressed Bots (`mentions` persisted at write time) enter `bot_inbox` on
  shared Projects. On a Task, unflagged comments wake every Bot in
  `Task.assignees` plus any explicitly `@`-mentioned Bot (excluding the
  author) in their Direct Project `bot_inbox`
  ([collaboration.md](architecture/collaboration.md#one-warm-hc-session-per-bot-model-b)).
  See [the CLI reference](reference/cli.md) for Project and Task decision
  syntax.
- **Workers pull Task context:** the launch prompt supplies the Task address
  and the assignment for that run. The Worker reads the brief, relevant Records,
  and files through the CLI. A successful read only proves retrieval. If a
  real workflow needs to distinguish waiting from reassigning work, add an
  explicit acknowledgment of the relevant instruction. The Worker reports its
  result through the existing Task write path.
- **One-shot Workers and callback:** when a Worker finishes, Tearoom freezes
  its `worker report` (or settles honestly as `empty` with a diagnostic tail
  when available), appends a `worker_done` Record on the Task, and inserts a
  callback into an eligible caller's scoped inbox in the same transaction.
  Terminal cleanup follows the [Worker lifecycle](architecture/workers.md#lifecycle-and-settlement).
  Follow-up or review
  work spawns a fresh Worker reading Task history and `tasks/<id>/files/`.
- **Worker escalation boundary:** terminal blockers (`blocked`/`error`) surface
  to the owner as `Needs you` (`blocked`) and also enqueue a deduplicated
  `worker_blocked` item into the calling Bot's `bot_inbox` so the Bot can
  inspect the terminal (`worker read`), send input or keys (`worker input`),
  stop the Worker (`worker stop`), or escalate to `@owner` when human login or
  high-risk approval is required; business/design questions return via
  `worker report` to `caller`.
- **Idle Bot session release and recovery:** a quiet `(Project, Bot)` session
  is released after its idle limit; closing a Task stops its active Workers and
  bound one-shot wakes without tearing down any Bot's shared Direct Chat
  terminal. The next session
  [resumes from Tasks and relevant conversation history](architecture/collaboration.md#resume-from-tasks).
- **Wakes (timers, `cron`, & long commands):** a Project or Bot may park on a
  command, one-shot time, interval, or IANA-timezone `cron` schedule via a
  standing **wake** Record without holding any `hc` session open; when the wake
  fires (and passes any zero-LLM `run` precheck), Tearoom either pushes a hook
  into the target Bot session or spawns an isolated one-shot Worker with
  quiet-by-default routine notification (`notify: on_failure`) and resumes any
  linked `waiting` Task ([wakes.md](architecture/wakes.md)).
- **Independent review:** an executor cannot certify independent review; a Bot
  spawns a second Worker backed by a distinct Agent CLI on the same Task to
  evaluate shared evidence in `tasks/<id>/files/` and record a verdict.
- **Per-user local service:** one on-demand background service per workspace
  drives Bot deliveries, Worker lifecycles, and Wakes over embedded
  `herdr core`, exiting automatically once no sessions, Workers, or active
  Wakes remain in flight for the idle limit.

## Interfaces (App and CLI)

The desktop app and the CLI are peer interfaces over the same **Bot, Project,
Task, and Worker** core:

- **Intent parity, not interaction mirroring:** every workflow intent
  achievable in the desktop has first-class CLI support, expressed in the idiom
  natural to its audience.
- **Single contract:** the CLI exposes `bot`, `project`, `task`, `worker`,
  `wake`, `agent`, `service`, `hc`, and `skill` ([cli.md](reference/cli.md));
  [app.md](reference/app.md) owns the desktop interface.
- **Agents choose how to work:** Bots use CLI reads and writes to coordinate,
  diagnose failures, and decide when to ask for help. Tearoom owns durable
  writes, delivery, and recovery. Add a structured event when a consumer needs
  it to drive a defined action or state transition. Use Records and diagnostic
  output to provide evidence the Agent can interpret.
- **Agent-readable diagnostics (design target):** from a Task or Worker ID, an
  Agent can trace the assignment, launch, observed delivery milestones, report,
  and callback. A failure exposes the last confirmed state and points to the
  relevant Record or available diagnostic output.
- **Interactive owner asks:** a Bot can include choices and
  supporting evidence in a structured ask. The App presents it with its own
  controls and submits the owner's choice and any added constraints as a
  reply to the original Record. The question and answer stay readable through
  the CLI. Revisit A2UI compatibility when actual use requires dynamic card
  composition or interoperability with an Agent that emits A2UI.

## What it refuses

- No fifth entity: no separate `Direct Room`, `Room` tree, `Tag`/`Label`
  catalog CRUD, sprints/cycles, or persisted custom-view tables.
- No Task `roster` or `Project.coordinator` routing table.
- Workers must not use a Bot's memory or session.
- No permission-based Project membership or cryptographic Record author
  authentication. Device pairing controls access to the workspace.
- No repository or worktree binding required by the workspace schema.
- No silent compatibility layer or dual Format-5/Format-6 schema.
- No required hosted control plane or implicit cross-deployment execution.

## Completion standard

Single-deployment collaboration requires journeys S1–S10 with real Agents
([user-stories.md](domain/user-stories.md), [evaluations.md](evaluations.md)):

1. **Bot setup & Project direct/group chat (S1, S2).** Global Bots with
   `SOUL.md` and `herdr core` launch commands converse in 1-Bot and multi-Bot
   Projects via lightweight push-hook wakes.
2. **Task orchestration, Workers, and independent review (S3, S4).** A Bot
   creates Tasks, spawns isolated one-shot Workers, receives aggregated
   callbacks in its inbox, spawns a distinct-Agent review Worker on the same
   Task, and delivers verified outcomes with zero human relays.
3. **Live intervention & durable resume (S5, S6, S7).** The owner inspects and
   unblocks live Bot and Worker terminals via `Needs you`, resumes across
   restarts or Agent swaps from durable history, and drives the same workspace
   from an external CLI assistant.
4. **High-volume orchestration, Wakes, and Task recovery (S8, S9, S10).** A Bot
   fans out dozens of parallel Tasks and Workers without leaking idle sessions,
   parks on long commands or timers via Wakes, and resumes a waiting Task
   in a fresh session after idle release or restart.

Cross-deployment operation and peer communication require journeys S11 and S12
([user-stories.md](domain/user-stories.md#s11-operate-a-remote-tearoom-runtime-alongside-local-from-desktop-browser-or-cli),
[remote-servers.md](architecture/remote-servers.md#proof-plan)).

**Tearoom develops Tearoom.** From a single owner brief in the App, real Agents
use Tearoom's CLI and diagnostics to investigate a Tearoom failure, coordinate
the fix and verification, commit the change, and write the commit reference and
verification evidence to the Task. This acceptance journey uses the same
interfaces as ordinary work and requires no manual relay of context or results.

## Clean-break policy

No release carries command aliases, dual schemas, a compatibility layer, or a
second Store for the same workspace. Format 6 refuses Format-5 and
older workspaces on open, never migrating in place. Rollback uses a matched
release together with a data backup.
