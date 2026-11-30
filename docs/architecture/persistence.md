---
type: architecture
title: Persistence direction
description: Single-workspace Store contract, format-5 JSONL persistence, known-author enforcement, and clean-break cutover discipline.
tags: [architecture, persistence, jsonl, migration]
timestamp: 2026-11-30
---

# Persistence direction

This page defines the persistence contract for **Bot, Room, and Record** in
[product.md](../product.md). The concrete on-disk directory tree and file
schemas live in [storage-layout.md](../reference/storage-layout.md); current
pre-cutover implementation gaps live in
[status.md](status.md#bot-model-cutover).

## Single workspace seam

One per-user workspace root (`~/.tearoom`, overridable via `TEAROOM_HOME`)
holds all Bots (`bots/<id>/`), all Rooms (`rooms/<id>/`), and runtime
integration files behind format marker `{"format":5,"backend":"jsonl"}`.

- Each Room's `room.json` carries an optional acyclic `parent` pointer; child
  lists are derived by scanning `rooms/` at read time and are never cached or
  denormalized.
- There are no per-project `.tearoom` directories, no separate task-list Store,
  no task-directory binding files, no SQL backend, and no credential/admission
  files.

## Ownership

- `src/core.rs` owns Bot, Room, and Record data types, known-author validation
  rules, content compaction, and idempotency fingerprints.
- `src/store.rs` and `store/` own the single workspace root, the format-5 gate,
  `bots/` and `rooms/` persistence, crash recovery, and the cross-process lock.
- CLI, desktop, LAN, and collaboration layers depend on the Store seam, never
  on raw stream file manipulation.

## Append and read contract

Every append holds the exclusive workspace lock (`flock`) across crash
recovery, Room existence verification, **known-author validation** (`owner`, an
existing Bot in `bots/`, or `tearoom`), idempotency resolution per
`(room, author, key)`, dense sequence assignment, and synced JSONL writes.
Unknown or empty authors are refused before any write.

Keyed appends write and sync `append-pending.json` before appending to
`records.jsonl` and `idempotency.jsonl`, removing it only after both sync; an
interrupted append completes on the next writer lock. Reads take the shared
lock, never modify files or save cursors, and replay from a caller-supplied
exclusive `--after` boundary.

## Clean-break cutover discipline

Schema versions are gated by `store.json`. Format 5 refuses all retired
formats on open — format 4 (`.tearoom` project trees and task-catalog Stores),
SQLite formats 2/3, markerless v0 layouts, and unknown versions — with no
in-place migration, import, or dual decoder. Rollback uses a matched release
with a data backup.

## Related

- [layers.md](layers.md)
- [status.md](status.md#bot-model-cutover)
- [../reference/storage-layout.md](../reference/storage-layout.md)
