---
type: architecture
title: Layers and dependency direction
description: Package ownership and dependency direction for Bot, Project, Task, and Worker over SQLite Format 6 and herdr-core.
resource: src/
tags: [architecture, boundaries, layering, clean-break]
timestamp: 2026-12-12
---

# Layers and dependency direction

Dependencies point strictly inward, and every production source file obeys the
300-line budget (`make line-budget` with an empty `scripts/line-baseline.txt`).
Remaining acceptance against this Format-6 layout lives in
[status.md](status.md#format-6-cutover).

| Layer | Package or owner | Responsibility |
|---|---|---|
| Domain | `src/core.rs` | `Bot`, `Project`, `Task`, `TaskStatus`, `Worker`, `WorkerState`, and `Record` types; ID generation; tag normalization; known-author rules; content compaction and idempotency fingerprints |
| Persistence | `src/store.rs`, `src/store/{bots,projects,tasks,workers,records,inbox_db,wake_db,wake_rows}.rs` | Single global workspace root, Format-6 hybrid Store (`tearoom.sqlite` `user_version = 6` + `bots/`, `projects/<id>/files/`, `tasks/<id>/files/`), atomic `tasks.status` + `bot_inbox` + audit Record transactions |
| Application | `src/collab.rs`, `src/collab/{bot_home,runtime,wakes,wake_*}.rs`, `src/collab/dispatch/{inbox,idle,workers,worker_*,wake_*}.rs` | Bot-home cwd file generation (`AGENTS.md`/`CLAUDE.md`), `(Project, Bot)` mailbox doorbell knocking & idle release, one-shot Worker lifecycle (spawn, instance-bound settlement, diagnostic tail, inbox callbacks, crash reconciliation), Wake scheduler |
| Application | `src/mentions.rs` | Addressing parser and single owner of Bot-name validity |
| Outside | `src/hc.rs`, `src/hc/{socket,attach}.rs` | Embedded `herdr-core` JSON-RPC client and framed PTY attach (no Project/Task semantics) |
| Outside | `src/cli.rs`, `src/cli/{bots,projects,tasks,workers,service*}.rs`, `src/main.rs` | CLI parsing and JSON/JSONL output, single-workspace service control, process entry |
| Outside | `server/src/workspace/`, `app/src/`, `app/ui/` | Shared workspace read/write/CLI-runner layer (`server/src/workspace/cli_runner.rs` is the single place desktop and headless server invoke the `tearoom` CLI) and optional desktop Tauri window (`app/src/` thin IPC proxy + `app/ui/` React renderer) |

## Layer boundaries

- **Domain (`src/core.rs`):** imports no project package; never imports a
  scheduler, launcher, SQLite driver, or Agent runtime.
- **Persistence (`src/store.rs`):** enforces Format 6 (`user_version = 6`),
  single-stream appends, atomic `tasks.status` + `task_records` audit writes,
  strict Worker-to-Task author scoping, and known-author checks inside SQLite
  WAL transactions. Never filters records by visibility, authenticates
  processes, or stores `Needs you` as a mutable column.
- **Application (`src/collab.rs`):** depends on `core` and `store`; neither may
  depend on `collab`. Owns Bot-home generated files, `(Project, Bot)` mailbox
  doorbell knocking, one-shot Worker execution and settlement, Wake scheduling,
  and live `Needs you` aggregation.
- **Outside (`cli/`, `app/`, `hc/`):** peer human and machine interfaces that
  own formatting and UI transport, never shared invariants. All
  invariant-bearing desktop mutations invoke the `tearoom` CLI so validation,
  service activation, and refusal wording keep one owner. `tearoom hc update`
  stays disabled so the embedded runtime cannot replace the Tearoom binary.

## Clean-break dependency checks

1. `core` has no import path to persistence, collaboration, or CLI.
2. Persistence ships one format (Format 6) with no dual Store or Format-5
   compatibility layer.
3. No Store operation authenticates processes or enforces permission-based
   admission; only known-author and Worker-Task binding checks apply on write.
4. `src/hc.rs` stays a pure terminal JSON-RPC client with no Project, Task, or
   Worker semantics.
5. CLI, app, tests, and docs use one vocabulary (`Bot`, `Project`, `Task`,
   `Worker`, `Record`) with no retired `Room` or `Direct` aliases.
6. Runtime dispatch, Worker, and Wake bookkeeping tables stay cleanly separated
   from immutable `project_records` and `task_records`.

## Related

- [persistence.md](persistence.md)
- [collaboration.md](collaboration.md)
- [workers.md](workers.md)
- [status.md](status.md#format-6-cutover)
- [../domain/concepts.md](../domain/concepts.md)
