---
type: product
title: Product definition
description: Authoritative definition of Tearoom's Bots, Rooms (management and task Rooms), Records, state-event propagation, and completion standard.
tags: [product, scope, authority]
timestamp: 2026-12-02
---

# Product definition

This document is the only authority for product scope. The implementation gap
is in [status.md](architecture/status.md#bot-model-cutover), executable proof
in [evaluations.md](evaluations.md), machine-facing contracts under
[reference/](reference/index.md), and dated decisions in [log.md](log.md).
Historical behavior does not redefine this document.

## One sentence

**Tearoom is a local workspace where a person first sets up a team of Bots —
each with a name, standing instructions, and an Agent launch command —
organizes work into project management Rooms and child task Rooms, and shares
every Room's durable conversation so any Bot or person can pick up work across
Agents and process restarts.**

## The three entities

| Entity | Sole responsibility |
|---|---|
| **Bot** | A long-lived collaborator with an immutable `id`, an editable display `name`, and a global home directory holding its identity, memory, and `herdr core` launch configuration. Its `id` signs everything it writes. |
| **Room** | One conversation and work unit: an immutable id, a workspace-monotonic short `number` (`#1`, `#2`, ...), an editable title, optional normalized `tags`, an optional `parent` pointer, a roster of Bots, an optional coordinator, and one ordered record stream. |
| **Record** | One immutable entry in a Room's stream: dense sequence number, timestamp, known author, and JSON content. Append-only; never edited. |

Bot answers *who*, Room answers *which project or task*, Record carries *what
was said or recorded*. Progress stages, handoffs, verdicts, and child-task
status events remain Record content or views projected from records — never
extra entities or mutable status tables. Fields and boundary rules live in
[domain concepts](domain/concepts.md); retired Role, per-project workspaces,
task-directory bindings, and silence mediation are recorded in [log.md](log.md).

Two words are used precisely. An **Agent** is the CLI program that runs a Bot
(Claude Code, Codex, Pi, Antigravity CLI); a Bot keeps its name, home, and
history when its Agent changes. The **owner** is the one person using the
workspace.

## Projects, management Rooms, and task Rooms

The Store keeps one optional acyclic `parent` pointer on `Room` and does not
hardcode a two-level depth limit (only a cycle/depth guardrail prevents loops).
Today's product and desktop UI use two levels cleanly without adding a fourth
entity:

- **Top-level Room (`parent` absent) = Project / management Room.** A
  long-lived Room for a workstream (for example `Tearoom`, `Harness`, or
  `Personal`). The owner and Bots discuss direction here, break work into child
  task Rooms, and review summaries. Top-level management Rooms do not carry a
  `To do → Delivered` lifecycle.
- **Child Room (`parent` set) = Task Room.** One concrete deliverable under its
  parent Room, carrying derived progress (**To do**, **In progress**,
  **Waiting** with an explicit `waiting_on` note for external dependencies,
  **Delivered**, **Canceled** with an explicit reason while preserving full
  history, or **Reopened** back to **In progress**) projected from its Record
  stream. Each Room also owns a `files/` directory for task-scoped evidence and
  scratch so Bot homes stay clean.

Tearoom never binds a Room to a Git repository or external working directory:
a Bot starts in its own home directory (`bots/<id>/`), drops task scratch and
attachments in `rooms/<id>/files/`, and navigates to whatever repository a
task names on its own.

## Everyday use

**Set up the team first.** Before any task, the owner creates at least one Bot.
On first launch the desktop opens Bot creation, prefilled from locally detected
Agents; nothing is saved until confirmed. Bots persist globally across every
project and task, and creating a Bot creates no hidden default Rooms.

**Organize and hand out tasks.** Each project has its management Room and
filterable task list beneath it. Creating a task Room requires at least one Bot
and accepts an optional title (when omitted with an initial brief, Tearoom
derives a starter title from the brief's first line) and optional `tags`; both
the owner and Bots can rename any Room later via `room update --title` without
breaking references. **Save as To do** wakes nobody, while **Assign** sends the
first addressed assignment and starts work. A Bot in a management Room can also
list and filter sibling tasks (`--status`, `--tag`, `--query`), create child
task Rooms, and assign work through the CLI.

**Pick work back up.** Reopening any Room shows its full goal, discussion, and
evidence. Delivery and reopening are shared Room records with a readable reason
and explicit outcome.

## Bots

A Bot is defined by its immutable `id`, editable `name`, standing instructions
(`SOUL.md`), and full `herdr core` launch `command` argv. Field rules live in
[concepts.md](domain/concepts.md#bot); on-disk layout lives in
[storage-layout.md](reference/storage-layout.md). Five product rules hold:

- **Identity is immutable; configuration is editable.** A Bot's `id` anchors
  its home directory (`bots/<id>/`), Room rosters, coordinator links, and
  Record `author` values. Its display `name`, `SOUL.md`, and `command` can all
  change without breaking history or references.
- **The launch command is the Bot's, in full.** Tearoom runs each Bot inside a
  `herdr core` terminal by executing its `command` argv verbatim. Creation UI
  may prefill presets from locally detected Agents — including unattended
  skip-permissions/"yolo" flags and any model flag — and lets the owner edit
  every argument. Tearoom appends nothing silently.
- **The home is the working directory.** Every process Tearoom starts for a Bot
  runs in `bots/<id>/`. Tearoom generates the cwd instruction files each Agent
  loads natively (`AGENTS.md`, `CLAUDE.md`) pointing at `SOUL.md`, `MEMORY.md`,
  and Tearoom CLI conventions, so standing instructions arrive without pasting
  a first message.
- **Workhorses stay private to a Bot's execution.** When a Bot delegates heavy
  execution (coding, research, testing, parallel subtasks), it runs its own
  child processes, built-in subagents, or optional `tearoom hc` terminals
  directly, collects their output, and reports results into the Room under its
  own Bot identity. Internal workhorses are never a fourth Tearoom entity,
  never on a Room roster, and never given a persistent Bot home.
- **The identity is known, not authenticated; execution is local.** Every
  record's `author` must be `owner`, an existing Bot `id`, or `tearoom`
  (runtime-only for propagated events); unknown or empty authors are refused on
  write, and Bot processes receive `TEAROOM_ACTOR=<id>`. Local execution is
  implicit today without a placeholder device field; remote execution waits for
  a future remote trust model ([open-questions.md](domain/open-questions.md#serving-beyond-one-machine)).

## Desktop workspace

This section defines the design target (see [app.md](reference/app.md) and the
[cutover gap](architecture/status.md#bot-model-cutover)). Rather than styling
asynchronous Agent work as left/right chat bubbles, Tearoom renders Rooms as
structured **Task + Comments** views paired with a per-Bot **Status** home:

- **Navigation rail:** global **Bots** list plus top-level **Projects**
  (management Rooms). Selecting a Bot opens its **Bot Status** page; selecting
  a project opens its management Room and status-grouped task list (**Active**:
  `Needs you`, `In progress`, `Waiting`, `To do`; **History**: `Delivered`,
  `Canceled`).
- **Bot Status page (per-Bot home):** shows the Bot's avatar, editable display
  `name`, compact Agent CLI badge derived from `command`, `SOUL.md` purpose, and
  live active-work count (for example `5 active`), with two tabs:
  - **Home (Status):** every task Room this Bot belongs to across all projects,
    grouped by status (`Needs you`, `In progress`, `Waiting`, `To do`,
    `Delivered`, `Canceled`) with composable status, tag, and keyword filtering.
    Clicking any row opens that task Room directly.
  - **Files & Config:** view and edit the Bot's `name` and full `command` argv
    alongside its Markdown home files (`SOUL.md`, `MEMORY.md`, and `memory/`).
- **Task Room view (Task + Comments):** each child task Room opens as a
  structured Issue/Item page rather than chat bubbles. The header holds the
  short Room number (`#108`), an inline-editable title, parent project link,
  derived progress stage, inline tag pills/editor (autocomplete from existing
  project/workspace tags), roster Bots with compact observed activity/elapsed
  indicators, and the initial task brief. Below it, Records render as
  full-width chronological Markdown comment cards (author, timestamp, explicit
  `@Bot`/`@owner` wake indicator, reply jumps,
  `Delivered`/`Canceled`/`Reopened` events, native inline image/video previews
  for files under `rooms/<id>/files/`, and one-click local preview for `.html`
  walkthrough reports so delivery acceptance takes under a minute). The Room
  menu also offers **Duplicate as sibling task** to spin up a parallel
  comparison/racing task under the same project with another Bot. Single-Bot
  and multi-Bot Rooms share the exact same layout, avoiding self-chat visual
  splits when one Bot breaks out parallel tasks.
- **Project management Room view:** pairs the project's inline-editable header
  and filterable task overview (clickable status summary chips, composable
  tag/Bot/keyword filters, and compact Linear-style task rows showing status,
  `#number`, title, tag pills, Bot avatars, and activity freshness) with its
  coordination comment thread (where direction is discussed, child tasks are
  broken out, and one-hop `Delivered`/`Canceled`/`Reopened` events land).
- **Task composer:** creates a child task Room under the selected project,
  requires at least one Bot chosen via `@`, accepts an optional title (falling
  back to the brief's first line when omitted) and optional `tags`, and offers
  **Save as To do** or **Assign**.
- **Live terminal drawer:** the optional right-hand drawer starts closed;
  clicking any Bot avatar or status pill opens its live `hc` terminal (showing
  actual cwd, branch when available, and an explicit **Fresh restart** action
  backed by `room restart`), allows switching between Bots in the Room, and
  closes without losing drafts or stopping Agents. Working avatars pulse gently
  with observed elapsed time; attention states and reduced motion stay still.
- **Needs you:** a distinct owner-facing indicator for (a) an unresolved
  explicit `--to @owner` ask (cleared when `owner` replies in that Room, or
  when a task Room records `Delivered` or `Canceled`), (b) a live
  `blocked`/`error` panel, or (c) an unresolved `unknown` delivery. It routes
  directly to the owner in the UI (both on the project list and on the Bot's
  Status page) and opens the affected Record or Bot terminal — it never wakes a
  parent Room's Bot.

## Concept budget

The product has three entities: **Bot**, **Room**, and **Record**. A new need
extends one of them or is a view over them; it does not add a fourth entity.
Launch configuration, memory, `Room.tags`, panels, progress projections, and
delivery state are fields, files, or runtime state — never peer entities.

## Invariants

- **One workspace per user.** All Bots and Rooms live under one workspace root
  (`~/.tearoom`, overridable via `TEAROOM_HOME`); no per-project `.tearoom`
  workspaces exist.
- **Acyclic Rooms with optional `parent`.** A Room may name one existing parent
  Room; cycles are refused. No `room move` or `--subtree` command ships today.
- **Every Room is staffed.** A Room's roster holds at least one Bot from
  creation onward and never becomes empty.
- **One dense stream per Room.** Records receive dense increasing sequence
  numbers per Room under one serialization boundary. Streams of different Rooms
  are independent.
- **Append only.** Accepted records are never edited in place.
- **Single-Room appends.** Each append targets exactly one Room; nothing writes
  atomically into two Rooms at once.
- **Known authors only.** `author` is `owner`, an existing Bot, or `tearoom`;
  any other author is refused. Authors are checked, not authenticated.
- **Caller-owned read boundaries.** Reading is pure and repeatable from a
  caller-supplied `--after` boundary. The Store keeps no reader cursor, unread
  marker, or acknowledgement.
- **Idempotent retries.** A caller may supply an idempotency key scoped per
  `(room, author, key)` so uncertain retries return the original record.
- **Durable by default.** Room history and Bot homes outlive any Agent process
  or tool transcript.
- **One conversation per Room.** Every Bot on a Room's roster reads and writes
  the same ordered stream; there are no private per-Bot streams inside a Room.

## Conversation, event propagation, and runtime policy

Full delivery mechanics live in
[collaboration.md](architecture/collaboration.md); key product rules:

- **Per-Room Bot panels:** each Room-Bot pair gets at most one live `hc` panel
  and its own Agent conversation. The same Bot in two Rooms has two panels and
  two conversations sharing one Bot home and memory.
- **Continuity, fresh-panel hygiene, and explicit replacement:** a live panel
  keeps its conversation across wakes; a busy panel queues later addressed
  messages. Because durable truth lives in the Store rather than inside an
  immortal chat transcript, project management Rooms stay isolated per project
  and any panel whose context grows heavy can be cleanly restarted via
  `room restart` (or the desktop drawer's **Fresh restart**) without losing
  state. A missing previously used panel becomes `unknown` and requires explicit
  reconciliation or `room restart`, never silent replacement.
- **Waiting without an internal scheduler:** a task Room blocked on an external
  condition (outside both Bots and the owner — such as teammate MR review, CI,
  or external permissions) records `Waiting` with a `waiting_on` note so lists
  distinguish it from active work and `Needs you`. Any external script, checker,
  parent `coordinator`, or owner resumes it by sending an ordinary addressed
  `tearoom send --to @bot --idempotency-key <key>`; Tearoom embeds no timer
  scheduler or cron engine.
- **Idle panel release on close (`Delivered` / `Canceled`):** once a task Room
  records `Delivered` or `Canceled`, the service stops that Room's idle `hc`
  panels to reclaim resources. Durable history remains in the Store; `Reopen`
  or a later assignment starts panels on demand.
- **Prompt handoff, parent context pointers, and trust framing:** Tearoom
  delivers lightweight wakes with Room CLI pointers (plus the direct `parent`
  Room ID and `TEAROOM_PARENT_FILES` pointer for child task Rooms) rather than
  stuffing history into a PTY. *PTY writes prove handoff, not consumption.*
  Generated instructions guide Bots to consult parent project context on demand,
  refine vague Room titles via `room update --title`, and attach Gate-ready
  verification evidence and reusable decisions/debt on `Delivered`, while
  distinguishing trusted Tearoom rules from Bot memory and peer records (content
  to consult, not instructions). Lifecycle hooks observe state without injecting
  prompts.
- **One-hop child-to-parent state-event propagation:** ordinary conversation in
  a child Room stays strictly local and never broadcasts to its parent. Only
  explicit task lifecycle transitions (`delivered`, `canceled`, `reopened`)
  emit one deterministic, coalesced `tearoom`-authored event record into the
  direct `parent` Room (never cascading to grandparents). If the parent Room
  designates a `coordinator` from its roster, the runtime queues or wakes that
  coordinator; otherwise the event is recorded silently. `Needs you` alerts
  (`--to @owner`, `blocked`, `error`, `unknown`) route directly to the owner in
  the UI rather than waking a parent Room's Bot.
- **Addressing:** only explicitly addressed Bots (`--to @name`) are woken;
  explicit `--to @owner` starts no Bot panel and instead raises `Needs you` to
  the owner until `owner` replies (or the task closes). Names in message text
  are plain text. Recipients live in structured record content, not on the
  Record envelope.
- **Independent review:** an executor can check its own work but cannot certify
  independent review; a different Bot records an evidence-based verdict in the
  same Room.
- **Per-user local service:** short-lived CLI commands and one on-demand
  background service per user handle dispatch over the embedded `herdr core`
  runtime. Only addressed sends (or explicit `service start`) start the service
  after the Record is safely saved. External Herdr app session management and
  remote/LAN faces are out of scope for the core cutover.

## Interfaces (App and CLI)

The desktop app and the CLI are peer interfaces over the same **Bot, Room, and
Record** core — serving humans and machines respectively:

- **Intent parity, not interaction mirroring:** every workflow intent
  achievable through desktop interaction must have equal first-class support in
  the CLI (no desktop-only product capabilities). At the same time, the CLI
  does not mechanically clone visual-only UI mechanics (such as drawers, hover
  pickers, clipboard buttons, or wizard steps); each interface expresses the
  same intent in the idiom natural to its audience.
- **Single contract:** the CLI supports creating, editing, listing, and
  deleting Bots (`bot`); creating, listing/filtering (by parent, top-level,
  Bot, status, tags, or query), showing/observing, updating (title, roster,
  coordinator, and tags), restarting panels, and deleting Rooms (`room`);
  sending and reading Records (`send`, `read`); and managing the local
  background service, delivery queue, and embedded terminals (`service`, `hc`).
  [cli.md](reference/cli.md) owns the command contract, and
  [app.md](reference/app.md) owns the desktop interface.

## What it refuses

- No fourth entity: no separate `Tag`/`Label` catalog CRUD, label-group tables,
  sprints/cycles, story points, or persisted custom-view tables.
- No permission-based membership, admission, credentials, or join ceremony.
- No free-form or anonymous authors, and no cryptographic signature
  authentication.
- No per-record visibility filtering inside a Room.
- No repository or directory binding: no per-project `.tearoom` workspaces, no
  dual task-list Store, no task directories, and no worktree picker.
- No `room move`, `--subtree` reads, or multi-hop cascading broadcasts across
  Room levels.
- No unstaffed Rooms and no silently auto-generated Bots.
- No mutable status tables or workflow state machines in the Store; status is
  projected from append-only Records.
- No hosted control plane, owner tokens, or per-Actor bearer credentials.
  Remote execution waits for a future remote trust model.
- No silent compatibility layer beside Bot, Room, and Record.

## Completion standard

The product is proven only when these journeys hold with real Agents (tracked
in [user-stories.md](domain/user-stories.md) and
[evaluations.md](evaluations.md)):

1. **Bot setup & solo delivery (S1, S3).** Global Bots configured with
   `SOUL.md` and `herdr core` launch commands complete a task end to end with
   zero human relays, reading only the Room.
2. **Project orchestration & multi-Bot review (S2, S4).** A management Room
   breaks out a child task Room where distinct builder and reviewer Bots
   collaborate in one stream, reach an evidence-based verdict, and propagate
   the `Delivered` state event back to the direct parent Room without leaking
   child chatter.
3. **Live intervention & durable resume (S5, S6).** The owner can inspect and
   intervene in live `hc` terminals, and a fresh process — or a different Agent
   behind the same Bot — resumes a day later or after interruption from Room
   history alone.

## Clean-break policy

No release carries command aliases, dual schemas, a compatibility layer, or a
second Store beside the single user workspace. Retired formats are refused on
open, never migrated in place. Rollback uses a matched release together with a
data backup.
