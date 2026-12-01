---
type: reference
title: Storage layout
description: Authoritative format-5 single-workspace hybrid layout — tearoom.sqlite (WAL) for Rooms/Records/dispatch and plain files for Bot homes and Room attachments.
resource: src/store.rs
tags: [reference, storage, sqlite, migration]
timestamp: 2026-12-01
---

# Storage layout

This page is the sole owner of Tearoom's on-disk workspace layout. Persistence
rules live in [persistence.md](../architecture/persistence.md); pre-cutover
format-4 implementation status lives in
[status.md](../architecture/status.md#bot-model-cutover).

## Workspace layout (format 5)

One per-user workspace root holds every Bot, Room, and runtime state:
`~/.tearoom` by default, overridable with `TEAROOM_HOME` (for isolation and
tests). Format 5 follows a clean hybrid split: human- and Agent-edited files
stay plain files on disk, while concurrent transactional state lives in one
SQLite database.

```text
~/.tearoom/                           (or $TEAROOM_HOME)
  tearoom.sqlite                      SQLite (WAL, user_version = 5): bots, rooms, records, idempotency, dispatch state
  bots/
    <id>/
      SOUL.md                         owner-written identity, purpose (first paragraph), standing rules
      MEMORY.md                       Bot-owned dated facts (one per line)
      memory/                         longer Bot-owned topic notes
      AGENTS.md                       Tearoom-generated cwd entry (replaced on update)
      CLAUDE.md                       Tearoom-generated cwd entry (replaced on update)
  rooms/
    <id>/
      files/                          per-Room scratch, logs, screenshots, and review artifacts (created on demand)
```

Runtime socket and single-dispatcher admission files for `tearoom-service` live
outside the durable workspace under the per-user service directory
(`TEAROOM_SERVICE_DIR` / `XDG_STATE_HOME`; see
[collaboration.md](../architecture/collaboration.md#local-collaboration-service)).

## Database contract (`tearoom.sqlite`)

`tearoom.sqlite` runs in WAL mode (`journal_mode = WAL`, `foreign_keys = ON`,
configured `busy_timeout`) and gates the workspace format with SQLite's built-in
`PRAGMA user_version = 5` (no JSON config/metadata sidecar files or workspace
`.lock` files).

- **Format gate:** opening a workspace that contains a retired format —
  format-4 `store.json` (`.tearoom` project trees or task-catalog Stores),
  legacy SQLite `user_version` 2/3, or markerless legacy Room directories — is
  refused on open with no in-place migration.
- **`bots` table:** immutable `id` (PK; equal to the `bots/<id>/` directory
  name; `owner` and `tearoom` reserved), editable `name` (`UNIQUE`, disjoint
  from all Bot `id`s and reserved names), and required non-empty `command` JSON
  argv (executed verbatim, including any model or yolo flags). Keeping Bot
  metadata in `tearoom.sqlite` enforces name uniqueness, `bot delete` guards,
  and known-author checks inside one atomic transaction alongside `rooms` and
  `records`.
- **`rooms` table:** immutable `id` (PK; no `/`, no leading dot, never `.` or
  `..`), editable `title`, optional acyclic `parent` Room `id` (FK to
  `rooms(id)`; `NULL` for top-level management Rooms), non-empty `roster` of
  Bot `id`s, optional `coordinator` Bot `id` from `roster`, and `created`
  timestamp. Child lists are queried via an index on `parent` and never cached
  or denormalized.
- **`records` table:** immutable append-only rows keyed by `(room, seq)` in
  dense sequence order `1..n` per Room, with `author`, `at`, and JSON
  `content`. `author` is validated on append against `owner`, rows in `bots`,
  and `tearoom` (runtime-only).
- **`idempotency` table:** keyed by `(room, author, key)` with `fingerprint`
  and `seq`, inserted atomically in the same transaction as `records`.
- **`dispatch_cursors` and `deliveries` tables:** per-Room scan cursors and
  durable `hc` delivery intents keyed by `(room, seq, bot)`. Keeping them in
  separate tables preserves the layer boundary so collaboration state never
  enters the `records` stream.

## File contracts

- **`bots/<id>/SOUL.md`, `MEMORY.md`, `memory/`, `AGENTS.md`, `CLAUDE.md`**
  stay 100% plain Markdown files (no `bot.json`) because the owner edits
  `SOUL.md` directly and every Agent CLI runs with `cwd = bots/<id>/` and
  reads/edits `MEMORY.md` natively.
- **`rooms/<id>/files/`** holds task-scoped scratch, logs, screenshots, and
  review artifacts shared by every Bot in that Room (exposed to Bots as
  `TEAROOM_ROOM_FILES` on wake) and removed on `room delete`. Keeping task files
  here prevents temporary files from cluttering `bots/<id>/`.

## Serialization and portability

`tearoom.sqlite` in WAL mode lets readers run concurrently without blocking
writers (supporting fast cross-Room queries for Bot Status pages) while
serializing writers across processes inside `BEGIN IMMEDIATE` transactions.
Keyed appends commit the `records` and `idempotency` rows in one atomic
transaction, eliminating two-file crash recovery. Reads are pure and store no
cursor. SQLite is compiled into the binary (`rusqlite` bundled), so release
binaries remain single-file with zero external runtime dependencies and native
cross-process locking across platforms.
