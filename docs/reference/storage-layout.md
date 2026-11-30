---
type: reference
title: Storage layout
description: Authoritative format-5 single-workspace layout for Bots, Rooms, Records, and runtime files.
resource: src/store.rs
tags: [reference, storage, jsonl, migration]
timestamp: 2026-11-30
---

# Storage layout

This page is the sole owner of Tearoom's on-disk workspace layout. Persistence
rules live in [persistence.md](../architecture/persistence.md); pre-cutover
format-4 implementation status lives in
[status.md](../architecture/status.md#bot-model-cutover).

## Workspace layout (format 5)

One per-user workspace root holds every Bot and Room: `~/.tearoom` by default,
overridable with `TEAROOM_HOME` (for isolation and tests).

```text
~/.tearoom/                           (or $TEAROOM_HOME)
  store.json                          {"format":5,"backend":"jsonl"}
  lock                                flock target for cross-process serialization
  dispatch.json                       durable hc delivery intents and per-Room scan cursors
  wakes.json                          persisted one-shot timer and room-delivered wake ledger
  .dispatcher.lock                    admits one running dispatcher for the workspace
  .dispatch.lock                      serializes delivery state changes
  herdr.json                          local Room-to-Herdr session and pane bindings
  herdr.lock                          serializes Herdr binding updates
  bots/
    <id>/
      bot.json                        {"id":"...","name":"...","agent":"...","command":[...],"model":null,"device":"local"}
      SOUL.md                         owner-written identity, purpose (first paragraph), standing rules
      MEMORY.md                       Bot-owned dated facts (one per line)
      memory/                         longer Bot-owned topic notes
      AGENTS.md                       Tearoom-generated cwd entry (replaced on update)
      CLAUDE.md                       Tearoom-generated cwd entry (replaced on update)
  rooms/
    <id>/
      room.json                       {"id":"...","title":"...","parent":null,"roster":["<bot-id>",...],"coordinator":null,"created":"..."}
      records.jsonl                   one immutable Record per line, dense seq 1..n
      idempotency.jsonl               one retry ledger line per (author, key)
      append-pending.json             temporary durable intent during a keyed append
      files/                          per-Room scratch, logs, screenshots, and review artifacts
```

## File contracts

- **`store.json`** is the format gate (`{"format":5,"backend":"jsonl"}`). Any
  retired format — format 4 (`.tearoom` project trees and task-catalog Stores),
  SQLite formats 2/3, or markerless directories — is refused on open with no
  in-place migration.
- **`bots/<id>/bot.json`** carries immutable `id` (equal to the directory name;
  `owner` and `tearoom` reserved), editable unique `name` (disjoint from all
  Bot `id`s and reserved names), `agent`, required non-empty `command` argv,
  optional `model`, and required `device` (`"local"` today).
- **`rooms/<id>/room.json`** carries immutable `id` (equal to the directory
  name; no `/`, no leading dot, never `.` or `..`), editable `title`, optional
  acyclic `parent` Room `id` (omitted or `null` for top-level management Rooms;
  default `General` is an ordinary top-level Room), non-empty `roster` of Bot
  `id`s, optional `coordinator` Bot `id` from `roster`, and `created`
  timestamp. Child lists are derived by scanning `rooms/` at read time and
  never cached.
- **`records.jsonl`** holds one JSON Record per line in dense sequence order:
  `{"room":"<id>","seq":1,"author":"<known-id>","at":"...","content":...}`.
  `author` is validated on append against `owner`, existing `bots/<id>/`
  directories, and `tearoom`.
- **`idempotency.jsonl`** records `{"author":...,"key":...,"fingerprint":...,"seq":...}`
  per `(author, key)` use inside that Room.
- **`append-pending.json`** exists only while a keyed append is in flight or
  awaiting crash recovery.
- **`rooms/<id>/files/`** holds task-scoped scratch, logs, screenshots, and
  review artifacts shared by every Bot in that Room (exposed to Bots as
  `TEAROOM_ROOM_FILES` on wake) and removed with `rooms/<id>/` on `room delete`.
  Keeping task files here prevents temporary files from cluttering `bots/<id>/`.
- **`wakes.json`** holds persisted one-shot wake entries (timer or
  room-delivered triggers) owned by the collaboration service outside the core
  Room Record streams.

## Serialization and portability

One `flock` on `lock` serializes writers across processes; keyed appends write
and sync `append-pending.json` before appending either JSONL file and remove it
only after both sync. Reads take the shared lock, are pure, and store no
cursor. Concurrent use is unsupported on platforms without a real cross-process
lock (the Windows gap). Because storage uses plain JSON/JSONL files with no
database dependency, release binaries stay static on every platform.
