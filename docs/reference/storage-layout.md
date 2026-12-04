---
type: reference
title: Storage layout
description: Authoritative format-5 single-workspace hybrid layout — tearoom.sqlite (WAL) for Rooms/Records/dispatch and plain files for Bot homes and Room attachments.
resource: src/store.rs
tags: [reference, storage, sqlite, migration]
timestamp: 2026-12-04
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

`tearoom.sqlite` lives at `<workspace>/tearoom.sqlite` (`~/.tearoom` or
`$TEAROOM_HOME`), runs with `journal_mode = WAL`, `foreign_keys = ON`,
`busy_timeout = 5000`, `synchronous = NORMAL`, and gates the workspace format
with `PRAGMA user_version = 5` (no JSON config/metadata sidecar files or
workspace `.lock` files).

- **Open and init gate:** `Store::open` refuses missing workspaces (exit code 4);
  `bot create` creates the workspace on first write (`0700` on Unix) with
  `bots/`, `rooms/`, and `tearoom.sqlite`. Opening any retired format —
  format-4 `store.json` (`.tearoom` project trees or task-catalog Stores),
  legacy SQLite `user_version` 2/3, markerless legacy `rooms/` directories, or
  unknown versions — is refused with exit code 4 and no in-place migration.
- **IDs, names, and depth:** `Bot.id` and `Room.id` are immutable
  `<ascii-slug>-<8hex>` tokens (fallback `bot-<8hex>` / `room-<8hex>`; no `/`,
  `\`, `\0`, leading `.`, never `.` or `..`). `owner`, `tearoom`, and `all` are
  reserved and invalid as `Bot.id` or `Bot.name`. `Bot.name` is unique and
  disjoint from all `bots.id`. `rooms.parent` is guarded against cycles up to
  `MAX_ROOM_DEPTH = 32`.
- **Room kind:** `rooms.kind` is fixed at creation. `project` covers management
  and task Rooms; `direct` is the one Room a Bot holds with the owner, staffed
  by that Bot alone, never a parent, and left out of `room list --top-level`.
  A format-5 database created before the column existed is refused with exit
  code 4 (`missing rooms.kind`), like any other shape drift: format 5 carries
  no in-place migration.

```sql
CREATE TABLE bots (
    id           TEXT PRIMARY KEY,
    name         TEXT NOT NULL UNIQUE,
    command_json TEXT NOT NULL, -- non-empty JSON string array
    created      TEXT NOT NULL
);

CREATE TABLE counters (
    name  TEXT    PRIMARY KEY,
    value INTEGER NOT NULL
);

CREATE TABLE rooms (
    id          TEXT    PRIMARY KEY,
    number      INTEGER NOT NULL UNIQUE, -- workspace-monotonic (#1, #2, ...), never reused on delete
    title       TEXT    NOT NULL,
    kind        TEXT    NOT NULL DEFAULT 'project' CHECK (kind IN ('project','direct')), -- immutable; direct = one Bot's conversation with the owner
    parent      TEXT    NULL REFERENCES rooms(id) ON DELETE RESTRICT,
    coordinator TEXT    NULL REFERENCES bots(id)  ON DELETE RESTRICT,
    created     TEXT    NOT NULL
);
CREATE INDEX idx_rooms_parent ON rooms(parent);

CREATE TABLE room_bots (
    room_id  TEXT    NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    bot_id   TEXT    NOT NULL REFERENCES bots(id)  ON DELETE RESTRICT,
    position INTEGER NOT NULL,
    PRIMARY KEY (room_id, bot_id)
);
CREATE INDEX idx_room_bots_bot ON room_bots(bot_id);

CREATE TABLE room_tags (
    room_id TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    tag     TEXT NOT NULL, -- normalized lowercase ^[a-z0-9][a-z0-9:_-]{0,31}$
    PRIMARY KEY (room_id, tag)
);
CREATE INDEX idx_room_tags_tag ON room_tags(tag);

CREATE TABLE records (
    room_id TEXT    NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    seq     INTEGER NOT NULL,
    author  TEXT    NOT NULL, -- 'owner', 'tearoom', or bot id (kept after bot delete)
    at      TEXT    NOT NULL,
    content TEXT    NOT NULL,
    PRIMARY KEY (room_id, seq)
);

CREATE TABLE idempotency (
    room_id     TEXT    NOT NULL,
    author      TEXT    NOT NULL,
    key         TEXT    NOT NULL,
    fingerprint TEXT    NOT NULL,
    seq         INTEGER NOT NULL,
    PRIMARY KEY (room_id, author, key),
    FOREIGN KEY (room_id, seq) REFERENCES records(room_id, seq) ON DELETE CASCADE
);

CREATE TABLE dispatch_cursors (
    room_id  TEXT    PRIMARY KEY REFERENCES rooms(id) ON DELETE CASCADE,
    last_seq INTEGER NOT NULL
);

CREATE TABLE deliveries (
    room_id           TEXT    NOT NULL,
    seq               INTEGER NOT NULL,
    bot_id            TEXT    NOT NULL,
    panel             TEXT    NOT NULL,
    state             TEXT    NOT NULL CHECK (state IN ('pending','submitting','submitted','completed','skipped','unknown')),
    error             TEXT    NOT NULL DEFAULT '',
    source_child_room TEXT    NULL,
    PRIMARY KEY (room_id, seq, bot_id),
    FOREIGN KEY (room_id, seq) REFERENCES records(room_id, seq) ON DELETE CASCADE
);
CREATE INDEX idx_deliveries_room_bot_state ON deliveries(room_id, bot_id, state);

CREATE TABLE active_panels (
    room_id TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    bot_id  TEXT NOT NULL,
    PRIMARY KEY (room_id, bot_id)
);
```

## Record content wire shapes

`records.content` stores compact JSON; CLI-written text/message records escape
`&`, `<`, `>`, `\u2028`, and `\u2029`.

| Kind | Exact JSON shape | Rules |
|---|---|---|
| Plain unaddressed note | `"<text>"` | Written by `send --text` (no `--to`/`--reply-to`/`--progress`) or `room create --note` |
| Structured message | `{"text":"...","mentions":["<bot-id>\|owner"],"reply_to":{"room":"<id>","seq":42}}` | `mentions` (canonical Bot IDs and/or `"owner"`) and `reply_to` omitted when absent/empty; `"owner"` raises `Needs you` without waking a Bot |
| Structured ask | `{"text":"<question>","mentions":["owner"],"ask":{"options":["<choice 1>","<choice 2>"]}}` | Written with `send --json`. Stays open until an owner Record in the same Room carries `reply_to` naming its `seq` (that ask alone clears); an owner Record with no `reply_to` clears the latest open ask; `delivered`/`canceled` clears all. The answer is an ordinary structured message whose `mentions` name the asking Bot |
| Task progress (`--progress`) | `{"text":"<non-blank>","room_progress":"waiting"\|"delivered"\|"canceled"\|"reopened"}` | Child task Rooms only; `waiting` projects `waiting_on` from `text.trim()` (or explicit `waiting_on` in `--json`) |
| Propagated child event | `{"type":"child_progress","child_room":"<id>","child_number":108,"child_title":"...","source_seq":12,"progress":"delivered"\|"canceled"\|"reopened","text":"...","mentions":["<coord-id>"]}` | Written into direct `parent` Room with `author = "tearoom"` only; `mentions` omitted if parent has no `coordinator` |

## File contracts

- **`bots/<id>/SOUL.md`, `MEMORY.md`, `memory/`, `AGENTS.md`, `CLAUDE.md`**
  stay 100% plain Markdown files (no `bot.json`) because the owner edits
  `SOUL.md` directly and every Agent CLI runs with `cwd = bots/<id>/` and
  reads/edits `MEMORY.md` natively.
- **`rooms/<id>/files/`** holds task-scoped scratch, logs, screenshots,
  walkthrough HTML reports, and review artifacts shared by every Bot in that
  Room (exposed to Bots as `TEAROOM_ROOM_FILES` on wake) and removed on
  `room delete`. For top-level project management Rooms, `rooms/<parent-id>/files/`
  also serves as the project's shared context directory (exposed to child task
  Room wakes as a lightweight `TEAROOM_PARENT_FILES` pointer). Keeping task and
  project files here prevents temporary files from cluttering `bots/<id>/`.

## Serialization and portability

`tearoom.sqlite` in WAL mode lets readers run concurrently without blocking
writers (supporting fast cross-Room queries for Bot pages) while
serializing writers across processes inside `BEGIN IMMEDIATE` transactions.
Keyed appends commit the `records` and `idempotency` rows in one atomic
transaction, eliminating two-file crash recovery. Reads are pure and store no
cursor. SQLite is compiled into the binary (`rusqlite` bundled), so release
binaries remain single-file with zero external runtime dependencies and native
cross-process locking across platforms.
