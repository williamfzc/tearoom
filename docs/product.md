---
type: product
title: Product definition
description: Authoritative definition of Tearoom's Bots, Projects, Tasks, Workers, Record logs, push-hook delivery, and completion standard.
tags: [product, scope, authority]
timestamp: 2026-12-06
---

# Product definition

This document is the only authority for product scope. The implementation gap
is in [status.md](architecture/status.md#format-6-cutover), executable proof
in [evaluations.md](evaluations.md), machine-facing contracts under
[reference/](reference/index.md), and dated decisions in [log.md](log.md).
Historical behavior does not redefine this document.

## One sentence

**Tearoom is a local workspace where a person sets up a team of Bots — each
with persistent identity and memory — collaborates with them inside Projects,
organizes deliverables as Tasks, and lets Bots instantiate task-bound Workers
over `herdr core` that execute in isolation and call back when finished.**

## The four entities

| Entity | Sole responsibility |
|---|---|
| **Bot** | A long-lived collaborator with an immutable `id`, an editable display `name`, a global home directory (`bots/<id>/`) holding its identity (`SOUL.md`) and cross-project memory (`MEMORY.md`, `memory/`), and a `herdr core` launch command. A Bot is free-floating across the workspace and operates through the `tearoom` CLI. |
| **Project** | A top-level conversation space and Task container: an immutable `id`, a workspace-monotonic short `number` (`#1`, `#2`, ...), an editable title, a non-empty list of member Bots, a shared `files/` directory, and one append-only conversation Record stream. A 1-Bot Project is a direct chat; a multi-Bot Project is a group. |
| **Task** | One concrete deliverable belonging to a Project: an immutable `id`, a workspace-monotonic short `number`, an editable `title` and `description`, optional normalized `tags`, an explicit `status` (`todo`, `in_progress`, `waiting`, `delivered`, `canceled`) with `status_note`, a task-scoped `files/` directory, and one append-only audit Record stream. |
| **Worker** | A temporary, stateless, one-shot execution instance bound to one **Task**: instantiated from an Agent CLI command/preset, a `prompt`, an optional `cwd`, and a `caller` (`(project_id, bot_id)` or `owner`). Runs in its own `herdr core` session, never touches any Bot's `MEMORY.md`, writes its result to the Task, records a callback in `caller`'s inbox, and tears down cleanly on settlement. |

**Record** is the shared underlying storage primitive — one immutable,
append-only JSON entry with a dense sequence number, timestamp, and known
author inside a Project's conversation stream or a Task's audit stream.

Bot answers *who coordinates*, Project answers *which workstream and
conversation*, Task answers *which deliverable and state*, and Worker answers
*which isolated execution run is doing the job*. Fields and boundary rules live
in [domain concepts](domain/concepts.md); retired `Room`, `Direct Room`,
nested Room trees, Task rosters, `(Task, Bot)` panels, one-hop `child_progress`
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
  in a Project. There is no separate `Direct Room` entity: a direct chat with
  one Bot is simply a 1-Bot Project. Within one Project, each Bot has **at most
  one `herdr core` session** (`(project_id, bot_id)`), keeping project context
  isolated from other Projects while preventing unbounded cross-project context
  growth.
- **Tasks (shared work items):** a Task belongs to one Project and carries
  explicit `status` (`todo`, `in_progress`, `waiting`, `delivered`, `canceled`)
  and `status_note` stored directly on the `tasks` row and audited atomically
  in `task_records`. Tasks have no Bot `roster` and never spawn persistent
  `(Task, Bot)` conversation panels. Each Task owns `tasks/<id>/files/` for
  deliverables, logs, screenshots, and walkthrough reports.
- **Workers (execution plane):** when a Bot (or the owner) needs concrete work
  done on a Task — coding, research, testing, independent code review, or
  parallel shards — it instantiates one or more **Workers** bound to that Task
  (`tearoom worker spawn`) and ends its turn. A Worker is a one-shot instance
  of an Agent CLI command, not a Bot: it runs in a clean `herdr core` terminal
  (default `cwd` is `tasks/<id>/files/`, or an explicit `--cwd`), has no
  persistent Bot home, writes results to the Task, enqueues a callback into
  `caller`'s inbox when it settles, and tears down cleanly. Follow-ups or fixes
  spawn a fresh Worker that reads Task history and `tasks/<id>/files/`.

Tearoom never binds a Project or Task to a Git repository at the workspace
schema level: Bots run in `bots/<id>/`, Workers default to `tasks/<id>/files/`
or accept an explicit `--cwd`, and either may navigate to any repository named
by the task.

## Everyday use

**Set up Bots first.** Before creating Projects, the owner creates at least one
Bot. On first launch the desktop shows one setup step prefilled from locally
detected Agents; a single explicit confirmation creates that Bot and the first
Project together and lands in the Project Thread with the composer ready for the
first request. That Project is the direct chat with the Bot; no Bot or Project
is saved before the confirmation, and creating a later Bot creates no hidden
Project.

**Talk in Projects; delegate through Tasks and Workers.** The owner talks to a
Bot (or `@`-addresses a specific Bot in a multi-Bot Project) inside a Project's
thread. That Bot uses the `tearoom` CLI to create or update Tasks, spawn one or
more Workers bound to those Tasks, and end its turn. When Workers settle,
Tearoom records their callbacks in the spawning `(Project, Bot)` inbox and
knocks once on its `hc` session with a lightweight push hook. The Bot reads all
unread updates via `tearoom project inbox`, handles them (spawning a fix or
independent review Worker if needed), explicitly acknowledges the batch, marks
the Task `delivered`, and reports back to the owner.

**Pick work back up.** Reopening any Project or Task shows its durable
conversation, Task status, deliverables, and Worker history. Even after idle
release, restart, or swapping an Agent CLI, a fresh Bot session resumes from
Project history, active Tasks, and the latest `## Plan` Record.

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
  flags and model flags — and appends nothing silently.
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
  `tearoom` (runtime-only system events). Local execution is implicit today;
  remote execution waits for a future remote trust model
  ([open-questions.md](domain/open-questions.md#serving-beyond-one-machine)).

## Desktop workspace

This section defines the design target (see [app.md](reference/app.md) and
[implementation status](architecture/status.md#format-6-cutover)). Tearoom is
one work window that starts with the conversation: a 1-Bot Project is the direct
chat with that Bot, and the owner can type as soon as setup confirms. Three
details keep that flow legible: use system typography with warm neutral surfaces
and fine separators; reserve amber for `Needs you` and pair it with a readable
label; keep one primary action per surface and put management behind a menu.

- **Start in the conversation.** First-run setup is one screen; one explicit
  confirmation saves the Bot and its first Project, lands in the Thread, and
  focuses the composer. A Project with one Bot names that Bot in its header and
  says **Direct chat**; an empty Thread states who the conversation is with.
- **Place actions where their effect lands.** Add a Project beside the Projects
  heading and add a Task from its Task board or the Project menu. Group Project
  management in the header menu. Keep the composer recipient and **Send** in one
  docked row, with **Send** the filled action when the draft can be sent.
- **Keep decisions with their context.** Put answer choices beside the question
  with equal visual weight. Put Worker controls beside the Worker. Keep close and
  expand at the edge of the peek header, and group **Workers** and **Activity**
  behind clean bottom tabs. Dismissing a peek restores focus to the Task row,
  chat chip, or triage item that opened it and preserves the reader's place.
- **Progressive Side Peek (three-layer drill-down):** the workspace stays one
  work window. The left rail stays calm macro navigation (`Needs you`,
  **Projects**, **Bots**), the center is the active Project with a first-class
  **Tasks | Chat** switcher (**Layer 0**), selecting a Task slides a floating
  **Task Side Peek** out from the right (**Layer 1**, `⤢` promotes to full
  screen; `Esc`/`×` dismisses), and clicking a Bot avatar or Worker opens its
  live **Terminal Side Peek** (**Layer 2**, `Esc` detaches without stopping the
  process). There is no permanent second sidebar and no step-by-step tutorial
  prose.
- **Navigation rail:** global search (`Cmd/Ctrl+K`, revealing matching Tasks
  under their Projects), a live **Needs you** triage section at the top when any
  Project or Task needs attention, a flat **Projects** list with its add action
  beside the heading, and a quiet **Bots** group (name, attention dot,
  configuration).
- **Project view (Layer 0):** a first-class **Tasks | Chat** segmented switcher
  in the Project header. Projects with Tasks open on the card-grouped **Tasks**
  overview (`Needs you`, `In progress`, `Waiting` with `status_note`, `To do`,
  `Delivered` with `Show N more`, `Canceled`, plus `All`/`Active`/`Needs
  you`/`Delivered` filters, search, relative timestamps, and **New task**);
  zero-task Projects open directly into **Chat**. In **Chat**, each Record
  carries its author's avatar and name, structured owner asks, `## Plan`
  records, Wake cards, and slim inline Task chips (`#number`), with a flush
  bottom composer (`Enter` sends, `Shift+Enter` newline).
- **Task view (Layer 1 Side Peek or full screen):** ordered around three calm
  zones — a single-line header (`#number`, `1 of N` prev/next stepping, `⤢`,
  `⋯` menu with **Edit details** / **Open Task files** / **Copy CLI link** /
  **Delete Task**, `×`) + title/description hero; a live `Needs you` strip +
  2-row **Status** and **Chat** source back-link card + focused **Outcome**
  (`status_note`, latest Worker report, deliverable previews); and bottom
  **Workers** (Agent provenance, duration, spawn, stop, terminal attach,
  diagnostic tail) and **Activity** tabs with a docked bottom note composer.
- **Bot page:** Bot configuration and persistent files (`name`, `command` argv,
  `SOUL.md`, `MEMORY.md`, `memory/`), member Projects, and active attention
  summary. No duplicate standalone Chat view is needed because a 1-Bot Project
  serves direct chat natively.
- **Needs you:** an amber owner-facing indicator derived live (never stored as
  a stale flag) from three separately named and separately cleared sources:
  **Needs your answer** (`ask`: unresolved `--to @owner` ask), **Blocked
  terminal** (`blocked`: live `blocked`/`error` Bot or Worker `hc` terminal,
  cleared only in the terminal), and **Runtime attention** (`attention`: a Bot
  session that repeatedly failed to launch or acknowledge its inbox past retry
  budget, or an `unconfirmed`/`lost` Worker run awaiting review).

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
- **One `hc` session per `(Project, Bot)`.** A Bot in two Projects has two
  isolated `hc` sessions sharing one Bot home (`bots/<id>/`). Tasks never host
  persistent Bot sessions.
- **One `hc` session per `Worker`, bound to one `Task`.** A Worker never writes
  to another Task and never shares or mutates any Bot's `MEMORY.md`.
- **Every Project is staffed.** A Project holds at least one Bot from creation
  onward; removing its final Bot is refused.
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
  Project mention, Worker callback, and Wake firing targeting `(Project, Bot)`
  is recorded atomically in `bot_inbox`. While unread items exist and the Bot's
  session is ready, Tearoom sends **at most one** lightweight doorbell push
  hook (`[TEAROOM HOOK]`) into the PTY instead of replaying events one by one.
  `project inbox` is strictly read-only; the Bot explicitly acknowledges
  handled items via `project inbox ack --up-to <inbox_seq>`. *PTY writes prove
  handoff, not consumption.*
- **Explicit `@Bot` addressing in Projects:** only explicitly addressed Bots
  (`mentions` persisted at write time) are added to `bot_inbox`. In a 1-Bot
  Project, the desktop composer and CLI visibly resolve the default recipient
  to that sole Bot on write (unless `--quiet` is passed) so adding a second Bot
  never silently alters past semantics. Explicit `--to @owner` starts no Bot
  session and raises `Needs you` (`ask`).
- **Workers pull Task context:** the launch prompt supplies the Task address
  and the assignment for that run. The Worker reads the brief, relevant Records,
  and files through the CLI. A successful read only proves retrieval. If a
  real workflow needs to distinguish waiting from reassigning work, add an
  explicit acknowledgment of the relevant instruction. The Worker reports its
  result through the existing Task write path.
- **One-shot Workers and callback:** when a Worker finishes, Tearoom freezes
  its `worker report` (or settles honestly as `empty` with a raw diagnostic
  tail for troubleshooting if no report was written), appends a `worker_done`
  Record on the Task, inserts a callback item into `caller`'s `bot_inbox` in
  the same transaction, and destroys the Worker terminal. Follow-up or review
  work spawns a fresh Worker reading Task history and `tasks/<id>/files/`.
- **Worker escalation boundary:** terminal blockers (`blocked`/`error`) surface
  directly to the owner as `Needs you`; business/design questions are returned
  via `worker report` to `caller` so the Bot decides (and spawns a follow-up
  Worker) or escalates cleanly to the owner.
- **Idle Bot session release & Plan takeover:** any `(Project, Bot)` session
  idle with nothing in flight for `TEAROOM_IDLE_SECS` (`1800s` default) is
  released cleanly without becoming `unknown`. The next push hook starts a
  fresh process that resumes from Project history, active Tasks, and the latest
  `## Plan` Record
  ([collaboration.md](architecture/collaboration.md#the-plan-record)).
- **Wakes (timers & long commands):** a Bot may park on a command or time via a
  standing **wake** Record without holding its `hc` session open; when the
  wake fires, Tearoom pushes a hook into the `(Project, Bot)` session and
  resumes any linked `waiting` Task ([wakes.md](architecture/wakes.md)).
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
  `service`, `hc`, and `skill` ([cli.md](reference/cli.md));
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
- **Interactive owner asks (design target):** a Bot can include choices and
  supporting evidence in a structured ask. The App presents it with its own
  controls and submits the owner's choice and any added constraints as a
  reply to the original Record. The question and answer stay readable through
  the CLI. Revisit A2UI compatibility when actual use requires dynamic card
  composition or interoperability with an Agent that emits A2UI.

## What it refuses

- No fifth entity: no separate `Direct Room`, `Room` tree, `Tag`/`Label`
  catalog CRUD, sprints/cycles, or persisted custom-view tables.
- No persistent `(Task, Bot)` conversation panels and no Task `roster` or
  `Project.coordinator` routing table.
- No Worker access to any Bot's `MEMORY.md` or Bot session.
- No permission-based membership, admission, credentials, or cryptographic
  author authentication.
- No repository or worktree binding required by the workspace schema.
- No silent compatibility layer or dual Format-5/Format-6 schema.
- No hosted control plane or remote bearer tokens until a remote trust model
  is designed ([open-questions.md](domain/open-questions.md#serving-beyond-one-machine)).

## Completion standard

The product is proven only when journeys S1–S10 hold with real Agents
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
4. **High-volume orchestration, Wakes, and Plan takeover (S8, S9, S10).** A Bot
   fans out dozens of parallel Tasks and Workers without leaking idle sessions,
   parks on long commands or timers via Wakes, and takes over a multi-step Plan
   in a fresh session after idle release or restart.

**Tearoom develops Tearoom.** From a single owner brief in the App, real Agents
use Tearoom's CLI and diagnostics to investigate a Tearoom failure, coordinate
the fix and verification, commit the change, and write the commit reference and
verification evidence to the Task. This acceptance journey uses the same
interfaces as ordinary work and requires no manual relay of context or results.

## Clean-break policy

No release carries command aliases, dual schemas, a compatibility layer, or a
second Store beside the single user workspace. Format 6 refuses Format-5 and
older workspaces on open, never migrating in place. Rollback uses a matched
release together with a data backup.
