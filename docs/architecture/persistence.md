---
type: architecture
title: Persistence direction
description: Single-workspace Format-6 hybrid SQLite and filesystem persistence, explicit Task status with atomic audit Records, and clean-break cutover discipline.
tags: [architecture, persistence, sqlite, migration]
timestamp: 2026-12-12
---

# Persistence direction

This page defines the persistence contract for **Bot, Project, Task, and
Worker** in [product.md](../product.md). Concrete directory layout and SQLite
DDL live in [storage-layout.md](../reference/storage-layout.md); implementation
gaps live in [status.md](status.md#format-6-cutover).

## Single workspace seam

One per-user workspace root (`~/.tearoom`, overridable via `TEAROOM_HOME`)
combines plain files for human/Agent-edited artifacts with one WAL-mode SQLite
database (`tearoom.sqlite`, `PRAGMA user_version = 6`) for concurrent
transactional state:

- **Filesystem (`bots/<id>/`, `projects/<id>/`, `tasks/<id>/files/`):**
  Bot Markdown homes (`SOUL.md`, `MEMORY.md`, `memory/`, Tearoom-generated
  `AGENTS.md`/`CLAUDE.md`), Project shared reference directories, and per-Task
  artifact directories stay plain files so the owner, Bots, and Workers can
  read and write them directly.
- **SQLite (`tearoom.sqlite`, `user_version = 6`):**
  - Core entities: `bots`, `counters`, `workspace_settings`, `projects`,
    `project_bots`, `tasks`, `task_tags`, `task_assignees`.
  - Append-only streams: `project_records`, `task_records`, `idempotency`
    (with native SQLite foreign keys and `ON DELETE CASCADE`).
  - Runtime mailbox, staged queue, Worker & Wake bookkeeping: `bot_inbox`,
    `bot_knocks`, `active_bot_panels`, `staged_messages`, `workers` (including
    `caller_task_id`), `wake_runs`, `wake_progress`. Legacy `task_bot_inbox`,
    `task_bot_knocks`, and `active_task_bot_panels` remain in the schema only
    for backward compatibility with pre-Model-B Format-6 databases.
- There are no per-project `.tearoom` directories, no Room hierarchy tables,
  no JSON sidecar state files, and no device credentials in the domain Store.
  The [headless pairing database](../reference/storage-layout.md#workspace-layout-format-6)
  belongs to the gateway.

## Ownership

- `src/core.rs` owns `Bot`, `Project`, `Task`, `TaskStatus`, `Worker`,
  `WorkerState`, and `Record` domain types, ID generation, tag normalization,
  known-author rules, content compaction, and idempotency fingerprints.
- `src/store.rs` and `src/store/` own the workspace root, the Format-6
  `user_version` gate, `tearoom.sqlite` schema and WAL transactions, and
  `bots/` / `projects/<id>/` / `tasks/<id>/files/` directory lifecycles.
- CLI, desktop, and collaboration layers depend on the Store seam, never on
  raw SQL queries outside Store APIs.

## Transactional invariants

### Append-only Record writes

Every Project or Task Record append executes inside one SQLite
`BEGIN IMMEDIATE` transaction that:

1. Verifies target Project or Task existence;
2. Validates `author` (`owner`, existing Bot `id`, bound Worker `id` on its
   own Task only, or `tearoom` when explicitly permitted by the runtime);
3. Resolves any idempotency key per `(scope_type, scope_id, author, key)`;
4. Assigns the next dense `seq` for that stream and commits `*_records` and
   `idempotency` atomically.

`Store::start_new_session` (Project stream) and `Store::start_new_task_session`
(Task stream) extend that transaction for `session_reset`: the same
`BEGIN IMMEDIATE` writes the owner boundary, acknowledges every unread row that
existed before it for the resolved `(Project, Bot)` or `(Task, Bot)`, and clears
that pair's knock retry columns. The Record carries `inbox_through` as the
highest inbox sequence at the boundary; rows committed by later transactions
remain unread.

### Explicit `tasks.status` with atomic audit

`tasks.status` (`todo`, `in_progress`, `waiting`, `delivered`, `canceled`) and
`tasks.status_note` are stored directly on `tasks` and indexed by
`(project_id, status)` so listing/filtering 100–1,000+ Tasks is a direct SQL
query without replaying full Record streams.

To prevent state/history drift, **every mutation of `tasks.status` runs
through one Store transition guard that verifies preconditions and commits
`tasks` (`status`, `status_note`, `waiting_wake_seq`) together with an
immutable `task_status` Record in `task_records` inside one `BEGIN IMMEDIATE`
transaction**, including:

- Explicit `task status --set ...` transitions (closing a Task also records
  stop intent on active Workers, refuses new spawns, and closes any bound
  one-shot wake without tearing down any Bot's shared Direct Chat terminal;
  legacy `task_bot_inbox` rows, if present, are acknowledged);
- Automatic `todo` → `in_progress` promotion on `worker spawn` (refused on
  closed Tasks);
- Automatic `in_progress` → `waiting` (binding `tasks.waiting_wake_seq`) and
  `waiting` → `in_progress` (verifying `waiting_wake_seq == wake_seq`) when a
  Task-linked one-shot `wake` is registered, canceled, replaced, or fires.

`Needs you` is **never** persisted as a mutable column; it is derived live from
open asks, live `blocked`/`error` `hc` terminals, and budget-exhausted `bot_knocks`
with unacknowledged inbox items. Historical Worker endings
remain available without independently raising attention.

### Connection & read performance

Each `Store` holds a persistent `Arc<Mutex<Connection>>` and sets
`PRAGMA journal_mode = WAL` only on database creation (avoiding macOS APFS
`walClose` `F_FULLFSYNC` stalls). Reads run concurrently under WAL snapshot
isolation, save no read cursor, and replay purely from caller-supplied
`--after` boundaries.

## State machine and invariants

`src/store/task_status.rs` is the sole writer for `tasks.status` and
`tasks.waiting_wake_seq`:

| From | Event | Guard | To / Side effect |
|---|---|---|---|
| `todo` | `worker spawn` | Task open | `in_progress` + `task_status` audit Record (same transaction) |
| `in_progress` | Task-bound Wake registered | `waiting_wake_seq IS NULL`, non-empty note | `waiting` + `waiting_wake_seq = Some(wake_seq)` |
| `todo \| in_progress` | `task status --set waiting` | Non-empty note | `waiting` (`waiting_wake_seq = NULL`) + `task_status` audit Record |
| `waiting` | Linked Wake fires/cancels | `wake == waiting_wake_seq` | `in_progress` + `waiting_wake_seq = None` |
| `waiting` | `task status --set todo \| in_progress` | `waiting_wake_seq IS NULL` | Target open state + `task_status` audit Record |
| Any open | `task status --set delivered \| canceled` | Non-empty note | Closed state + `stop_requested = 1` on active Workers + `end_wake_tx` if bound |
| `delivered \| canceled` | `task status --set reopened` | Non-empty note | `in_progress` (all other transitions from closed states are refused) |

Invariants:
- **I-TASK-1 (Safety):** Every `tasks.status` mutation lands atomically with its `task_status` audit Record in one `IMMEDIATE` SQLite transaction.
- **I-TASK-2 (Safety):** A Task bound to `waiting_wake_seq` can only leave `waiting` through that exact Wake or by closing the Task.
- **I-TASK-3 (Safety):** Closed Tasks never admit new Workers or direct transitions to `todo`/`waiting` without an explicit `reopened` transition.

Deleting a Task or Project removes its staged messages in the deletion
transaction. On open, the Store pauses any messages left by older writers
whose Task or Project no longer exists. This preserves the content without
blocking delivery to other Tasks. Project and Bot deletion use the [Worker deletion guard](workers.md#state-machine-and-invariants)
before cascading through owned Tasks.

## Clean-break cutover discipline

Schema versions are gated by `PRAGMA user_version = 6` on `tearoom.sqlite`.
Format 6 refuses Format-5 `tearoom.sqlite` (`user_version = 5`), Format-4
`store.json`, and all older/unknown versions with exit code 4 and zero
in-place migration or dual decoder. Rollback uses a matched release with a data
backup.

## Related

- [layers.md](layers.md)
- [workers.md](workers.md)
- [status.md](status.md#format-6-cutover)
- [../reference/storage-layout.md](../reference/storage-layout.md)
