---
type: architecture
title: Persistence direction
description: The local Store contract, current JSONL layout, and migration discipline.
tags: [architecture, persistence, jsonl, git, migration]
timestamp: 2026-11-07
---

# Persistence direction

The Store seam exposes a Room tree where each Room owns one ordered, immutable
record stream. The current JSONL format allows a checkout to carry its own
history. The [task workspace design](../product.md#desktop-task-workspace)
separates Room identity and history from the task's execution directory. The
remaining implementation work is tracked in [status.md](status.md). This
document covers the current persistence shape and migration discipline.

The [task list Store](../reference/storage-layout.md#task-list-store) serves
the desktop task list and CLI intake regardless of the current working
directory. Binding an execution directory leaves Room metadata and records
in their owning Store. Existing workspace Stores stay independently readable.

## The shape

One workspace database-free layout under `.tearoom`:

- `rooms/<id>/room.json` — identity and labels: the immutable `id` (equal to
  the directory name), the editable display `name` and `description`, the
  parent id (omitted for a root), and the creation time. Each Room records
  only its own parent.
- `rooms/<id>/records.jsonl` — the stream: one JSON record per line, dense
  per Room, append-only; each line carries the Room's id.
- `rooms/<id>/idempotency.jsonl` — the per-(author, key) retry ledger.
- `store.json` — the format marker; `lock` — the flock target.

The child list of a Room is derived by reading the `rooms/` listing at read
time and is never cached or denormalized. There are no actor, membership, or
credential files: identity checks do not exist in the kernel.

## Ownership

- `src/core.rs` owns the Room and Record data, content compaction, and
  idempotency fingerprints.
- `src/store.rs` and `store/` own the `.tearoom` layout, the format
  gate, the JSONL Store implementation, crash recovery, and the
  cross-process lock.
- The CLI depends on the Store seam, never on the file layout.

No SQL backend ships and no database code is linked: the SQLite eras
(formats 2 and 3) are refused on open, not read.

## Append and read contract

An append holds the workspace lock (flock, exclusive) across room
verification, idempotency resolution, sequence assignment, and the append,
so concurrent processes receive one dense sequence per Room with no loss or
duplication. It validates nothing about identity — the signature is stored
as given — and appends one immutable line. Reading takes the shared lock and
is a repeatable query from a caller-supplied exclusive boundary; it never
advances stored state.

Idempotent append is matched per (room, author, key): an identical retry
(compact content, same signature) returns the original record; the same key
with different content conflicts. A signature may be empty.

## Migration discipline

Schema changes are versioned by the `store.json` format marker. The current
format is 4. Formats 2 and 3 (the SQLite eras) are refused on open with an
error naming an earlier release: migrating such a workspace is a one-time
operator step with the final Go release (tag `go-final`), which upgrades it
to format 4; after that the current binary reads it natively. There is no
import, no dual decoder, and no old/new double path: workspaces without the
marker (the v0 file layout or anything unrecognized) are refused, never
read, migrated, or reused. Refusing beats migrating here because an
automatic migration could run while an old process is still writing the
database. Rollback restores the previous release with its data snapshot.

## Git and clones

Files make the workspace an ordinary git citizen. The boundary that follows
is documented in [the storage layout](../reference/storage-layout.md):
sequence guarantees hold within one checkout; merged clones reconcile like
any other merged text.

## Related

- [layers.md](layers.md)
- [status.md](status.md)
- [../reference/storage-layout.md](../reference/storage-layout.md)
