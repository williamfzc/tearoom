---
type: architecture
title: Persistence direction
description: Single-workspace Store contract, format-5 hybrid SQLite and filesystem persistence, known-author enforcement, and clean-break cutover discipline.
tags: [architecture, persistence, sqlite, migration]
timestamp: 2026-12-03
---

# Persistence direction

This page defines the persistence contract for **Bot, Room, and Record** in
[product.md](../product.md). The concrete on-disk directory tree, SQLite tables,
and file schemas live in [storage-layout.md](../reference/storage-layout.md);
current pre-cutover implementation gaps live in
[status.md](status.md#bot-model-cutover).

## Single workspace seam

One per-user workspace root (`~/.tearoom`, overridable via `TEAROOM_HOME`)
combines plain files for human/Agent-edited artifacts with one WAL-mode SQLite
database (`tearoom.sqlite`, `PRAGMA user_version = 5`) for concurrent
transactional state:

- **Filesystem (`bots/<id>/`, `rooms/<id>/files/`):** Bot Markdown home files
  (`SOUL.md`, `MEMORY.md`, `memory/`, Tearoom-generated `AGENTS.md`/`CLAUDE.md`)
  and per-Room attachment/scratch directories stay plain files so the owner and
  Agent CLIs can read and edit them directly.
- **SQLite (`tearoom.sqlite`):** `bots` (`id`, unique `name`, `command` argv),
  `rooms` (with optional acyclic `parent` FK), immutable append-only `records`,
  `idempotency`, and separate collaboration dispatch tables live in one
  database. All uniqueness, `bot delete`, and known-author invariants hold
  inside atomic SQLite transactions with no JSON sidecar files. Child lists are
  queried via indexed `parent` lookups and never cached or denormalized.
- There are no per-project `.tearoom` directories, no separate task-list Store,
  no task-directory binding files, no hand-rolled JSONL WAL/lock files, and no
  credential/admission files.

## Ownership

- `src/core.rs` owns Bot, Room, and Record data types, known-author validation
  rules, content compaction, and idempotency fingerprints.
- `src/store.rs` and `store/` own the single workspace root, the format-5
  `user_version` gate, `tearoom.sqlite` schema and WAL transactions, and
  `bots/` / `rooms/<id>/files/` directory lifecycle.
- CLI, desktop, and collaboration layers depend on the Store seam, never on
  raw SQL queries or ad-hoc file manipulation outside Store APIs.

## Append and read contract

Every append executes inside one SQLite `BEGIN IMMEDIATE` transaction that
verifies Room existence, validates **known-author** (`owner`, a row in `bots`,
or `tearoom` for runtime-written state events), resolves idempotency per
`(room, author, key)`, assigns the next dense `seq` for that Room, and commits
both `records` and `idempotency` atomically. Unknown, empty, or spoofed
runtime authors are refused before any write.

Because `records` and `idempotency` commit in one SQLite transaction, an
interrupted process leaves either the complete accepted Record or nothing.
Reads run concurrently under WAL snapshot isolation, never modify state or save
cursors, and replay from a caller-supplied exclusive `--after` boundary.

Each `Store` instance holds a persistent `Connection` (`Arc<Mutex<Connection>>`)
and issues `PRAGMA journal_mode = WAL` only when creating a new database file,
avoiding repeated open/close cycles on read paths (closing the last `READ_WRITE`
WAL handle on macOS APFS triggers `walClose` `F_FULLFSYNC` stalls of ~200ms).
Snapshot callers (`room list`, desktop `workspace_snapshot`) use bulk Store
reads (`read_all_records`, `load_all_relations`) rather than per-Room N+1 opens.

## Clean-break cutover discipline

Schema versions are gated by `PRAGMA user_version = 5` on `tearoom.sqlite`.
Format 5 refuses all retired formats on open — format-4 `store.json`
(`.tearoom` project trees and task-catalog Stores), legacy SQLite formats 2/3,
markerless legacy directories, and unknown versions — with no in-place
migration, import, or dual decoder. Rollback uses a matched release with a data
backup.

## Related

- [layers.md](layers.md)
- [status.md](status.md#bot-model-cutover)
- [../reference/storage-layout.md](../reference/storage-layout.md)
