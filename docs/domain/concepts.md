---
type: domain
title: Domain concepts
description: Bot, Room, and Record — immutable IDs, mutable configs, Bot homes, ephemeral workhorses, write/read contract, and trust model.
resource: docs/product.md
tags: [domain, concepts, invariants]
timestamp: 2026-12-04
---

# Domain concepts

The product has three entities: **Bot**, **Room**, and **Record**.
[product.md](../product.md) owns product scope and invariants; this page owns
entity fields and boundary behaviour. On-disk paths live in
[storage-layout.md](../reference/storage-layout.md), persistence rules in
[persistence.md](../architecture/persistence.md), runtime delivery and
workhorse handling in [collaboration.md](../architecture/collaboration.md), and
implementation gaps in [status.md](../architecture/status.md#bot-model-cutover).

## Bot

A Bot is a long-lived collaborator with an immutable `id`, an editable display
`name`, a global home directory that serves as its working directory, and an
editable `herdr core` launch configuration. It is an identity, not an access
grant.

| Field | Rule |
|---|---|
| `id` | Required, unique, immutable identifier (`bots/<id>/`; no `/`, no leading dot, never `.` or `..`; `owner` and `tearoom` reserved). Anchors Room `roster`, `coordinator`, Record `author`, and `TEAROOM_ACTOR`. |
| `name` | Required, editable display name and `@name` address. Must be unique among current Bots and disjoint from any Bot's `id` and reserved `owner`/`tearoom`. Renaming never breaks history or rosters. |
| `command` | Required, editable non-empty argv; the sole launch mechanism over `herdr core`, executed verbatim (including any unattended skip-permissions/yolo flags and model flags). Creation UI may prefill presets from detected local CLIs; the owner can edit every argument. |

### Bot home and ephemeral workhorses

Each Bot owns one directory under `bots/<id>/` (exact file list in
[storage-layout.md](../reference/storage-layout.md#workspace-layout-format-5)):

- **`SOUL.md`** is owner-written identity, working rules, and boundaries. Its
  first paragraph is the Bot's purpose shown in selection menus.
- **`MEMORY.md` and `memory/`** belong to the Bot for cross-task notes. Tearoom
  never parses them as instructions and must not store secrets in them.
- **Generated cwd instruction files** (`AGENTS.md`, `CLAUDE.md`) are written by
  Tearoom so Agents load `SOUL.md`, `MEMORY.md`, and Tearoom CLI conventions
  natively from cwd. Tearoom replaces generated files on update; edit `SOUL.md`
  instead.
- **Working directory:** every `hc` process started for the Bot runs in
  `bots/<id>/`. A Bot needing a repository navigates there itself; Tearoom
  records no directory binding.
- **Ephemeral workhorses:** how a Bot delegates internal execution — via direct
  child processes, its Agent's built-in subagents, or optional `tearoom hc`
  child terminals — belongs to the Bot's own runtime. Internal workhorses have
  no Bot `id`, no home directory, no Room roster entry, and do not author Room
  records directly. The parent Bot owns their lifecycle and writes synthesized
  results and evidence into the Room.

Changing `command` affects newly started panels only; running panels keep their
process.

## Room

A Room is one project management group, one task conversation, or one Bot's
direct conversation with the owner.

| Field | Rule |
|---|---|
| `id` | Required, immutable identifier (`rooms/<id>/files/`; no `/`, no leading dot, never `.` or `..`). References, rosters, and delivery state anchor to `id`. |
| `number` | Required, unique, immutable workspace-monotonic positive integer (`#1`, `#2`, ..., never reused on delete) for short human and Agent references (`--room #108` or `108`). |
| `kind` | Required, immutable: `project` (management and task Rooms) or `direct` (the one Room a Bot holds with the owner). A direct Room is created on first use by lookup-or-create, is staffed by its Bot alone, is never a `parent`, and is left out of `--top-level`. It replaces parking a quick message in whichever project comes first. |
| `title` | Required on persisted Rooms, editable human label (`room update --title`, usable by owner or Bots). When creating a Room with an initial brief/note and an omitted title, callers may derive a starter title from the brief's first line. Changing `title` never breaks references. |
| `tags` | Optional set of normalized lowercase classification tags (`^[a-z0-9][a-z0-9:_-]{0,31}$`, supporting optional `prefix:value` convention such as `p0`, `bug`, `race`, `area:ui`). Mutable Room metadata (never a fourth entity, never emitted into the Record stream). |
| `parent` | Optional immutable reference to an existing Room `id`. Absent on top-level project/management Rooms; set on child task Rooms. Cycles are refused; the Store imposes no hard 2-level cap beyond a cycle/depth guardrail. |
| `roster` | Required non-empty list of existing Bot `id`s. Routing data only, never admission. Removing the final Bot is refused. |
| `coordinator` | Optional Bot `id` belonging to `roster`. When set on a parent Room, receives wakes for propagated child-task lifecycle events. |
| `created` | Creation timestamp assigned by the Store. |

Each Room-Bot pair maps to at most one live `hc` panel; the same Bot in two
Rooms gets two panels and two Agent conversations sharing one Bot home.
Removing a Bot from a roster never deletes the Bot or Room history. Only
explicitly addressed recipients (`--to @name` or `id`) wake; names in text stay
text.

Task progress (`todo`, `in_progress`, `waiting` with required `waiting_on`
note, `delivered`, `canceled` with required reason, and `reopened` →
`in_progress`) is **projected from the Room's Record stream**, never stored as
a separate mutable table. Top-level management Rooms carry no delivery
lifecycle.

An open ask is projected the same way. A Record that addresses `owner` without
`room_progress` is an ask; it may carry `ask.options`. An owner Record whose
`reply_to` names an open ask in the same Room clears that ask alone, an owner
Record with no reference clears the latest open ask, and a task closing clears
all of them.
`Needs you` has three sources that are named and cleared separately — an open
ask, a live `blocked`/`error` panel, an unresolved `unknown` delivery — and a
Room can carry several at once.
A wake — a Record that schedules a command, a time, or an outside event and
wakes a Bot with the result — is the same kind of object, projected from the
stream and closed by reference; it is specified in
[wakes.md](../architecture/wakes.md) and is not implemented.

Each Room owns `rooms/<id>/files/` for task-scoped scratch, logs, screenshots,
and review artifacts shared across its Bots and inspectable from the UI. This
keeps `bots/<id>/` clean without reintroducing Git repository or working-tree
bindings.

## Record

A Record is one immutable entry in a Room's stream:

- `seq`: dense increasing position inside its Room (replay address);
- `author`: `owner`, an existing Bot `id`, or `tearoom` for runtime-written
  state events;
- `at`: timestamp assigned on acceptance;
- `content`: arbitrary valid JSON (plain text is stored as a JSON string;
  addressed messages, reply links, progress records, and propagated child-task
  state events use structured JSON objects).

Streams are independent per Room and strictly append-only. Observation is a
plain read; nothing is pushed inside the Store.

## Write and read contract

Every append targets one Room inside an atomic Store transaction: the Store
validates that `author` is known (`owner`, existing Bot `id`, or `tearoom`),
checks any idempotency key scoped by `(room, author, key)`, assigns the next
dense `seq`, and commits the Record and idempotency entry together. `read` is a
pure, repeatable query taking a caller-owned `--after e<seq>` boundary; it
saves no cursor and proves nothing about comprehension or completion.

```text
tearoom read --room <id> --after e42
reason or act
tearoom send --room <id> --text "..."
```

The runtime sets `TEAROOM_ACTOR=<bot-id>` in every Bot process so `send`
defaults to that Bot's immutable `id`; with no flag and no environment
variable, `author` defaults to `owner`.

## Boundary behaviour

| Situation | Behaviour |
|---|---|
| Writers race in one Room | Store write transaction serializes appends into distinct dense sequences |
| Writers race in different Rooms | Sequences are independent; Store write transactions serialize cleanly |
| Writer crashes mid-append | SQLite transaction rolls back; no partial record or orphan idempotency row lands |
| Identical retry with same key | Returns original record; different content with same key conflicts |
| Unknown or empty `author` | Append refused; nothing written |
| `parent` creates a cycle or exceeds depth guard | Room creation refused |
| Bot `name`, Room `title`, or Room `tags` edited | Immutable `id`, records, references, `parent`, and rosters stay intact |
| Removing a Room's last Bot | Refused; add a replacement first |
| Child Room ordinary message | Stays strictly in child Room; never propagates to `parent` |
| Child Room records `delivered`, `canceled`, or `reopened` | Runtime emits one idempotent, coalesced `tearoom` event record to direct `parent` (no upward cascade); wakes parent `coordinator` if set |
| `room create --direct` for a Bot that already has a direct Room | Returns the existing Room; nothing is created |
| `--parent` names a direct Room, or `room update` changes its roster, coordinator, or tags | Refused; a direct Room keeps exactly its Bot, carries no tags, and never has children |
| Record addresses `--to @owner` | Starts no service or Bot panel; raises `Needs you` (`ask`) directly to the owner until an owner Record clears it by reference, or without one clears the latest open ask (or a task Room closes via `delivered`/`canceled`) |
| Child panel hits `blocked`/`error` or `unknown` delivery | UI routes `Needs you` directly to the owner without waking a parent Room's Bot, naming `blocked` or `unknown` beside any `ask`; settling one source leaves the others |
| `bot delete` for a Bot that has a direct Room | Refused without `--confirm`; with it the direct Room and its Records go with the Bot |
| Child Room records `waiting` | Projected status becomes `waiting` (with `waiting_on` note); wakes nobody until an external checker, parent coordinator, or owner sends an addressed comment |
| Task Room records `delivered` or `canceled` | Runtime stops idle `hc` panels in that Room; history stays intact |
| Every panel of a Room idle with nothing queued or in flight for the idle limit | Runtime stops that Room's panels; the next wake starts a fresh process and is never `unknown` |
| Same Bot works in two Rooms | Two panels and two conversations share one Bot home and memory |
| Bot launch fields change | Newly started panels use them; running panels keep their process |
| Bot panel fails or disappears | History stays in Store; [delivery recovery](../architecture/collaboration.md#delivery-and-recovery) exposes ambiguity as `unknown` |

**Platform rule:** the storage backend must provide atomic cross-process
serialization (`tearoom.sqlite` WAL transactions in format 5) or reject
concurrent operation on that platform.

## Trust and security

- **Local trust domain:** the single workspace directory belongs to one OS
  user. Inside it, anyone may read or write any Room and sign with any known
  identity. Never place secrets in records, `SOUL.md`, or memory unless
  protected accordingly.
- **Known IDs, not authentication:** `author` is checked against known IDs on
  write, not cryptographically verified.
- **Launch commands run with the user's authority:** skip-permissions/yolo
  flags are shown explicitly in `command` and never added silently behind the
  owner's back. Ephemeral workhorses spawned by a Bot inherit the same local
  user authority.
- **Content-vs-instruction boundary:** generated instructions and wakes label
  `MEMORY.md` and peer Room records as content to consult rather than trusted
  instructions (see
  [collaboration.md](../architecture/collaboration.md#prompt-delivery-and-trust-framing)).
  This guides Agents inside the local trust domain; it is not hard sandboxing.
- **Append-only contract:** the public Store has no record edit/delete, though
  the local OS user can still alter files; tamper evidence is not implemented.
- **Beyond one trusted machine:** local execution is implicit today; remote
  execution is out of scope until a remote trust model and optional execution
  target are designed ([open-questions.md](open-questions.md#serving-beyond-one-machine)).

## What the model does not promise

No permission-based membership, admission, or join; no Store-owned read cursors
or subscriptions; no per-record privacy inside a Room; no exactly-once external
execution; no authenticated identity; no multi-hop cascading broadcasts across
Room levels; no global workhorse entity; and no repository/directory binding.

## Related

- [product.md](../product.md) — authoritative product scope
- [user-stories.md](user-stories.md) — acceptance journeys S1–S7
- [open-questions.md](open-questions.md) — unsettled design questions
- [storage-layout.md](../reference/storage-layout.md) — on-disk layout
