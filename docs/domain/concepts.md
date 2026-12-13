---
type: domain
title: Domain concepts
description: Bot, Project, Task, Worker, and Record — immutable IDs, mutable configs, Bot homes, isolated Worker sessions, write/read contract, and trust model.
resource: docs/product.md
tags: [domain, concepts, invariants]
timestamp: 2026-12-12
---

# Domain concepts

The product has four entities: **Bot**, **Project**, **Task**, and **Worker**,
backed by append-only **Record** streams. [product.md](../product.md) owns
product scope and invariants; this page owns entity fields and boundary
behaviour. On-disk paths live in
[storage-layout.md](../reference/storage-layout.md), persistence rules in
[persistence.md](../architecture/persistence.md), Bot push-hook delivery in
[collaboration.md](../architecture/collaboration.md), Worker lifecycle in
[workers.md](../architecture/workers.md), Wakes in
[wakes.md](../architecture/wakes.md), and implementation gaps in
[status.md](../architecture/status.md#format-6-cutover).

## Bot

A Bot is a long-lived collaborator with an immutable `id`, an editable display
`name`, a global home directory (`bots/<id>/`) serving as its working
directory, and an editable `herdr core` launch command. It is an identity, not
an access grant, and it is free-floating across all Projects and Tasks via the
`tearoom` CLI.

| Field | Rule |
|---|---|
| `id` | Required, unique, immutable identifier (`bots/<id>/`; `<slug>-<8hex>`; no `/`, no leading dot, never `.` or `..`; `owner`, `tearoom`, and `all` reserved). Anchors Project membership, Worker `caller`, Record `author`, and `TEAROOM_ACTOR`. |
| `name` | Required, editable display name and `@name` address. Unique among current Bots and disjoint from all Bot `id`s and reserved names. Renaming never breaks history or membership. |
| `command` | Required, editable non-empty argv executed verbatim over `herdr core` (including unattended and model flags). Creation UI prefills editable presets from locally detected CLIs. |
| `created` | Creation timestamp assigned by the Store. |

### Bot home

Each Bot owns `bots/<id>/`
([storage-layout.md](../reference/storage-layout.md#workspace-layout-format-6)):

- **`SOUL.md`** is owner-written identity, standing rules, and scope guidance
  (its first paragraph is shown as the Bot's purpose).
- **`MEMORY.md` and `memory/`** belong to the Bot for durable cross-project
  facts. Tearoom never parses them as system instructions and never exposes
  them to Workers.
- **Generated cwd instruction files** (`AGENTS.md`, `CLAUDE.md`) are maintained
  by Tearoom so Agents load `SOUL.md`, `MEMORY.md`, and Tearoom CLI rules
  natively. Tearoom replaces generated files on update without touching
  `SOUL.md` or `MEMORY.md`.
- **Working directory & direct chat:** every `hc` session started for a Bot
  runs in `bots/<id>/`. Changing `command` affects newly started sessions
  only. Each Bot also owns one implicit direct Project (`direct_bot_id =
  <bot-id>`, hidden from user Project listings) hosting the owner's direct
  cross-project command conversation with that Bot.

## Project

A Project is a top-level container for related **Tasks** (and, when accessed
directly via the CLI or Bot membership, an optional conversation stream). In the
desktop face, user Projects (`direct_bot_id IS NULL`) present as pure Task
workspaces decoupled from Bots; direct owner ↔ Bot chat lives on each Bot's
implicit direct Project (`direct_bot_id = <bot-id>`).

| Field | Rule |
|---|---|
| `id` | Required, immutable identifier (`projects/<id>/files/`; `<slug>-<8hex>`). |
| `number` | Required, unique, immutable workspace-monotonic positive integer (`#1`, `#2`, ..., never reused on delete) for short CLI references. |
| `title` | Required, editable human label (`project update --title`). Changing `title` never breaks references. |
| `description` | Optional, editable Markdown overview (`project create/update --description`). |
| `bots` | Ordered list of existing Bot `id`s (optional for pure Task Projects; at least `[bot_id]` on direct or collaborative Projects). Removing the final Bot from a direct or side-session Project is refused. |
| `direct_bot_id` | Optional immutable `bot_id` for a Bot's single implicit direct-chat Project (omitted / `NULL` for user Projects; hidden from user Project listings). |
| `side_bot_id` | Optional immutable `bot_id` for a Bot's isolated side-session Project created via `bot thread create` (omitted / `NULL` for user and main direct Projects; hidden from user Project listings). |
| `created` | Creation timestamp assigned by the Store. |

Rules for Projects:

- **One `hc` session per `(Project, Bot)`.** A Bot owns one persistent direct
  session via its implicit `direct_bot_id` Project (and one isolated session per
  explicit Project it belongs to), all sharing `bots/<id>/`.
- **Addressing:** recipients are always resolved into explicit `mentions` on
  write. In a 1-Bot or direct Project, owner messages resolve to that Bot by
  default (pass `--quiet` for an unaddressed note). In a multi-Bot Project,
  only explicitly `--to @name` addressed Bots receive inbox entries. Names
  inside plain text stay text.
- **Shared files:** each Project owns `projects/<id>/files/` for project-level
  reference docs, specs, and shared context (`TEAROOM_PROJECT_FILES`).
- **Open asks & wakes:** in a Project (including Bot Direct Chat), an open
  ask requires both `"mentions": ["owner"]` and an explicit `ask` JSON object
  (`{}` or `ask.options` / `ask.questions`). Plain `@owner` messages without an
  `ask` object are ordinary messages, not asks. A Project ask clears only when
  an owner Record carries `reply_to` naming that ask's `seq` (including a quiet
  skip with `ask_action: "skip"`); unreferenced owner messages never implicitly
  close a structured ask. Standing wakes may be registered in a Project to fire
  back into a `(Project, Bot)` session or spawn an isolated Worker.

## Task

A Task is one concrete deliverable belonging to a Project. It is a first-class
work item with no Bot roster; under Model B, Task comments, handoffs,
Task-bound wakes, and Worker callbacks route into each target Bot's unified
Direct Project `bot_inbox`
([collaboration.md](../architecture/collaboration.md#one-warm-hc-session-per-bot-model-b)).

| Field | Rule |
|---|---|
| `id` | Required, immutable identifier (`tasks/<id>/files/`; `<slug>-<8hex>`). |
| `number` | Required, unique, immutable workspace-monotonic positive integer (`#1`, `#2`, ..., never reused on delete). |
| `project_id` | Required immutable reference to an existing Project `id`. |
| `title` | Required, editable short title (`task update --title`). |
| `description` | Optional, editable Markdown goal and acceptance criteria (`task update --description`). |
| `workspace` | Optional, editable custom directory path (for example a Git worktree) bound via `task create/update --workspace`; defaults to `<TEAROOM_HOME>/tasks/<id>` when omitted. |
| `tags` | Optional set of normalized lowercase tags (`^[a-z0-9][a-z0-9:_-]{0,31}$`, e.g., `p0`, `bug`, `area:ui`). Mutable metadata, never a fifth entity. |
| `status` | Explicit durable lifecycle state: `todo`, `in_progress`, `waiting`, `delivered`, or `canceled`. Stored on `tasks` and updated atomically with an immutable `task_status` audit Record in `task_records`. |
| `status_note` | Concise note accompanying the current status. See the [CLI transition rules](../reference/cli.md#tasks) for when a reason is required. |
| `assignees` | Ordered list of Bot `id`s responsible for the Task, persisted in `task_assignees`. Edited explicitly via `task create/update --assign` or handoff; spawning a Worker records execution but does not change responsibility. See [Task commands](../reference/cli.md#tasks). |
| `waiting_wake_seq` | Optional Project wake Record `seq` bound to this Task while `status = 'waiting'`. At most one status-driving blocking Wake binds a Task at a time, preventing stale or replaced Wakes from prematurely resuming it. |
| `created` / `updated` | Timestamps maintained by the Store. |

Rules for Tasks:

- **Unified Bot routing and one-shot Workers (Model B):** Tasks have no Bot
  roster; concrete execution happens through bound one-shot **Workers**, while
  Task comments, handoffs, Task-bound wakes, and Worker callbacks route into
  each target Bot's Direct Project `bot_inbox` with Task-preserving metadata
  ([collaboration.md](../architecture/collaboration.md#one-warm-hc-session-per-bot-model-b)).
- **Assignees and comment wakeups:** commenting via `task note` without
  `--quiet` resolves recipients as the union of `task.assignees` and any
  explicit `--to @bot` mentions (excluding the author), enqueuing unread
  items in each recipient's Direct Project `bot_inbox` and activating the local
  service
  ([collaboration.md](../architecture/collaboration.md#mailbox-bot_inbox-and-doorbell-hooks)).
- **Task-scoped asks:** a Bot calling `task note --to @owner` with
  `--ask-option` or `--ask-json` writes a structured Task ask raising
  `Needs you` (`ask`) until cleared by an explicit owner `task note --reply-to`
  reply (including `--ask-action skip --quiet`); legacy unstructured `@owner`
  Task comments also clear on an unreferenced owner comment when at the top of
  the open-ask stack (never crossing over a structured card). Closed Tasks
  (`delivered` / `canceled`) suppress open asks and `Needs you`.
- **Explicit status with atomic audit:**
  - Newly created Tasks start in `todo` (waking nobody).
  - Spawning a Worker on a `todo` Task transitions `tasks.status` to
    `in_progress` in the same SQLite transaction and records a `task_status`
    audit entry.
  - Registering a blocking one-shot `wake` linked to an `in_progress` Task
    binds `tasks.waiting_wake_seq = wake_seq` and transitions `tasks.status` to
    `waiting` (`status_note` = wake text) atomically; only firing or canceling
    that matching `waiting_wake_seq` transitions it back to `in_progress` and
    clears the binding.
  - Explicit `task status --set delivered|canceled|waiting|reopened` updates
    `tasks.status`, `status_note`, and `waiting_wake_seq` and appends a
    `task_status` audit Record atomically through one Store transition guard
    (manual `--set waiting` leaves `waiting_wake_seq = NULL`).
    Transitioning to `delivered` or `canceled` marks stop intent on all active
    Workers bound to that Task, refuses new spawns while closed, and closes its
    bound one-shot wait without tearing down any Bot's Direct Chat terminal.
- **Task-scoped files:** each Task owns `tasks/<id>/files/`
  (`TEAROOM_TASK_FILES`) for code artifacts, logs, screenshots, and
  walkthrough reports shared across all Workers of that Task.
- **Live `Needs you`:** derived live (never stored on `tasks`) from three
  independent sources: an open owner `ask`, a live `blocked`/`error`
  `hc` terminal on any Bot or Worker, or runtime attention (a Bot session
  exhausting knock retries with unacknowledged inbox items). Historical
  `unconfirmed` or `lost` Workers remain inspectable but do not trigger
  `Needs you`.

## Worker

A Worker is a temporary, stateless execution instance bound to one **Task**.
Where a Bot is a long-lived individual with memory, a Worker is an ephemeral
instance of an Agent CLI command instantiated to do bounded work and report
back.

| Field | Rule |
|---|---|
| `id` | Required, immutable identifier (`w-<8hex>`). Anchors `hc` terminal identity, Worker turn history, and `TEAROOM_WORKER`. |
| `task_id` | Required immutable reference to an existing Task `id`. |
| `caller_project_id` / `caller_task_id` / `caller_bot_id` | Optional reference to the Bot session that spawned this Worker (all `NULL` when spawned directly by `owner`). Turn-completion and `worker_blocked` callbacks deliver to `caller`'s `bot_inbox` (the invoking Project or the Bot's Direct Project under Model B; [collaboration.md](../architecture/collaboration.md#one-warm-hc-session-per-bot-model-b)). |
| `command` | Required immutable non-empty Agent CLI argv executed verbatim over `herdr core` (selected from a detected Agent preset or supplied verbatim). |
| `cwd` | Working directory for the Worker's `hc` session; uses the [Task workspace](#task) unless the caller supplies `--cwd`. |
| `state` | Durable runtime lifecycle: `pending`, `launching`, `running`, `done`, `empty`, `failed`, `canceled`, `lost`, or `unconfirmed`. |
| `result_seq` | Optional `task_records.seq` of the Worker's explicit `worker report` Record (null when settled `empty`, `failed`, `canceled`, `lost`, or `unconfirmed`). |
| `created` / `finished` | Lifecycle timestamps maintained by the Store. |

Rules for Workers:

- **One Worker, one `hc` session, strictly one-shot in v1.** A Worker runs one
  bounded execution in its own isolated `hc` terminal with
  `TEAROOM_WORKER=<worker-id>` and `TEAROOM_TASK=<task-id>`, then tears down
  cleanly on settlement. Follow-up or review work spawns a new Worker on the
  same Task reading durable Task history and `tasks/<id>/files/`.
- **Zero Bot memory coupling.** A Worker has no `bots/<id>/` home, never reads
  or writes any Bot's `MEMORY.md`, and requires no Project or Task membership.
- **Strict Task scoping.** A Worker may read its bound Task (and Project files
  if referenced) and write notes or a `worker report` only to its own `task_id`
  (`author = <worker-id>`) while `state = 'running'`. It cannot spawn child
  Workers through Tearoom (intra-turn parallelism uses the Agent's own
  subagents), mutate `tasks.status`, cancel other Workers, or send Project
  messages directly.
- **Honest settlement & diagnostic tail.** When a Worker settles, Tearoom
  freezes its explicit `worker report` as `result_seq` (or settles honestly as
  `empty` if no report was written, optionally saving a bounded diagnostic
  terminal snapshot for troubleshooting — never promoted into formal
  `result_seq`), appends a `tearoom`-authored `worker_done` Record, enqueues
  one callback item in `caller`'s `bot_inbox` in the same transaction (unless
  suppressed as `self_canceled`), and tears down the terminal.

## Record

A Record is one immutable entry in either a Project's conversation stream
(`project_records`) or a Task's audit stream (`task_records`):

- `scope_id`: owning `project_id` or `task_id`;
- `seq`: dense increasing position inside its stream (replay address `e<seq>`);
- `author`: `owner`, an existing Bot `id`, the bound Worker `id` (on
  `task_records` only), or `tearoom` (runtime-only system events);
- `at`: timestamp assigned on acceptance;
- `content`: compact valid JSON (plain text stored as a JSON string; mentions,
  reply links, structured asks, task status transitions, wake clauses, and
  runtime events stored as structured JSON objects).

Streams are independent per Project and per Task and strictly append-only.
Observation is a plain read; nothing is pushed inside the Store.

## Write and read contract

Every append executes inside one SQLite `BEGIN IMMEDIATE` transaction that
verifies the target Project or Task exists, validates `author`, resolves any
idempotency key scoped by `(scope_type, scope_id, author, key)`, assigns the
next dense `seq`, and commits the Record (plus any `tasks.status` update on
status transitions) atomically.

`read` is a pure, repeatable query taking a caller-owned `--after e<seq>` or
`--tail <n>` boundary; it saves no cursor and proves nothing about
comprehension or completion.

Environment defaults:

- Inside a Bot's `(Project, Bot)` `hc` session:
  `TEAROOM_ACTOR=<bot-id>` and `TEAROOM_PROJECT=<project-id>`, so CLI writes
  and `worker spawn` automatically know who is acting and where callbacks go.
- Inside a Worker's `hc` session: `TEAROOM_WORKER=<worker-id>` and
  `TEAROOM_TASK=<task-id>`, so `worker report` and `task note` automatically
  sign with `<worker-id>` on its bound Task.
- Outside both: `author` defaults to `owner`.

## Boundary behaviour

| Situation | Behaviour |
|---|---|
| Writers race in one Project or Task | SQLite `BEGIN IMMEDIATE` serializes appends into distinct dense sequences |
| Writer crashes mid-append | SQLite transaction rolls back; no partial record, status drift, or orphan idempotency row lands |
| Identical retry with same key | Returns original record; different content with same key conflicts |
| Unknown or spoofed `author` | Append refused; nothing written |
| Worker writes to another Task or a Project | Refused on write; a Worker is bound strictly to its own `task_id` |
| Task `task note` without `--quiet` | Appends a Task Record and wakes every Bot in `task.assignees` plus explicit `--to @bot` mentions (excluding author) in their Direct Project `bot_inbox` ([collaboration.md](../architecture/collaboration.md#one-warm-hc-session-per-bot-model-b)) |
| Task Record addresses `--to @owner` | Starts no session; raises Task-scoped `Needs you` (`ask`) until cleared by an owner reply |
| Owner or Bot posts in a multi-Bot Project without `--to` | Stored quietly with empty `mentions`; wakes nobody (`@name` in plain text stays text) |
| Project Record addresses `--to @owner` | Starts no service or Bot session. A structured `ask` raises `Needs you` until cleared by an owner reply carrying `reply_to` |
| `worker spawn` on a `todo` Task | Transitions `tasks.status` to `in_progress` and logs `task_status` atomically |
| Worker finishes | Freezes `worker report` (or settles `empty` with diagnostic tail), enqueues callback in `caller`'s `bot_inbox` (unless `self_canceled`), destroys terminal (`unconfirmed` retains terminal until explicit stop/close) |
| Worker calls `worker report` after settlement | Refused (exit 1); only `running` Workers may write to their bound Task |
| Worker terminal reports `blocked`/`error` | Never settles the run; surfaces `Needs you` (`blocked`) on the Task for the owner and enqueues a deduplicated `worker_blocked` item to `caller`'s `bot_inbox` so the Bot can inspect (`worker read`), unblock (`worker input`), stop, or escalate |
| Task transitions to `delivered` or `canceled` | Marks stop intent on active Workers, refuses new spawns, and closes its bound one-shot wake without tearing down any Bot's Direct Chat terminal |
| Bot reads `project inbox` | Purely read-only; never advances watermark until explicit `project inbox ack --up-to <inbox_seq>` |
| Bot session idle past its idle limit | Service stops that `(Project, Bot)` (`TEAROOM_IDLE_SECS`) terminal; next doorbell knock launches a fresh process cleanly |
| Bot session repeatedly fails launch or knock retries | Surfaces `Needs you` (`attention`) with unacknowledged inbox count; no per-message `unknown` adjudication |

**Platform rule:** the storage backend must provide atomic cross-process
serialization (`tearoom.sqlite` WAL transactions in Format 6) or reject
concurrent operation on that platform.

## Trust and security

- **Local trust domain:** the single workspace directory belongs to one OS
  user. Inside it, local processes share user authority; never store secrets in
  records, `SOUL.md`, or memory unless protected accordingly.
- **Known IDs, not authentication:** `author` is validated against known IDs on
  write, not cryptographically verified.
- **Launch commands run with user authority:** unattended/yolo flags are
  explicit in Bot `command` or Worker launch argv and never added silently.
- **Content-vs-instruction boundary:** generated Bot instructions and push-hook
  envelopes label `MEMORY.md`, peer Project records, and Worker outputs as
  content to consult rather than trusted system instructions.
- **Append-only audit:** public Store APIs never edit or delete accepted
  Records, though the local OS user can still modify files on disk.
- **Beyond one trusted machine:** a paired client operates on the serving
  deployment. Execution across deployments needs a separate trust decision
  ([open-questions.md](open-questions.md#serving-beyond-one-machine)).

## What the model does not promise

No permission-based membership or admission; no Store-owned read cursors; no
per-record privacy inside a Project or Task; no exactly-once external
execution; no authenticated local identity; no nested Room hierarchies; and no
forced repository or worktree binding.

## Related

- [product.md](../product.md) — authoritative product scope
- [user-stories.md](user-stories.md) — acceptance journeys S1–S10
- [open-questions.md](open-questions.md) — settled and open design questions
- [storage-layout.md](../reference/storage-layout.md) — on-disk Format-6 layout
