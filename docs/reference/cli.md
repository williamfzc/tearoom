---
type: reference
title: CLI reference
description: Authoritative command contract for the tearoom CLI under the Bot, Room, and Record model.
resource: src/cli.rs
tags: [reference, cli, contract]
timestamp: 2026-12-04
---

# CLI reference

The CLI is Tearoom's top-level automation interface and sole command contract.
Implementation gaps against the currently shipped binary are tracked in
[status.md](../architecture/status.md#bot-model-cutover); executable proof
belongs in [evaluations.md](../evaluations.md).

Every command operates on the single user workspace (`~/.tearoom`, overridable
via `TEAROOM_HOME`).

## Command surface

```text
tearoom bot create --name <name> --command <program> [--arg <arg>...] [--soul <text>]
tearoom bot update --bot <bot> [--name <new-name>] [--command <program> [--arg <arg>...]] [--soul <text>]
tearoom bot delete --bot <bot> [--confirm]
tearoom bot list
tearoom bot show --bot <bot>

tearoom room create [--title <title>] --bot <bot,...> [--parent <room>] [--coordinator <bot>] [--tag <tag>...] [--note <text>]
tearoom room create --direct --bot <bot>
tearoom room update --room <room> [--title <new-title>] [--add-bot <bot,...>] [--remove-bot <bot,...>] [--coordinator <bot>] [--add-tag <tag>...] [--remove-tag <tag>...]
tearoom room list [--parent <room> | --top-level] [--bot <bot>] [--status <todo|in_progress|waiting|delivered|canceled|needs_you>] [--tag <tag>...] [--query <text>]
tearoom room show --room <room> [--observe]
tearoom room delete --room <room> [--confirm]
tearoom room restart --room <room> --bot <bot> [--confirm]

tearoom send --room <room> --text <text> [--as <author>] [--to @<bot|owner>,...] [--reply-to <room>#<seq>] [--progress <waiting|delivered|canceled|reopened>] [--idempotency-key <key>]
tearoom send --room <room> --json <json> [--as <author>] [--idempotency-key <key>]
tearoom read --room <room> [--after e<seq>] [--tail <n>]

tearoom service start
tearoom service status
tearoom service stop
tearoom service deliveries [--room <room>]
tearoom service resolve --room <room> --seq <seq> --bot <bot> --outcome <delivered|skip|retry> [--confirm]

tearoom hc [args...]
tearoom skill [--pi-extension]
tearoom --version
```

## Bots

- `bot create` inserts the Bot (`id`, `name`, `command`) into `tearoom.sqlite`,
  creates its pure Markdown home `bots/<id>/` (`SOUL.md`, `MEMORY.md`,
  `memory/`, and generated `AGENTS.md` / `CLAUDE.md`), and initializes the
  workspace on first write without creating any hidden default Rooms. `id` is
  generated as an immutable `<slug>-<8hex>` identifier; `owner`, `tearoom`, and
  `all` are reserved. `--command` (with repeatable `--arg`) defines the
  complete launch argv executed verbatim (including any yolo or model flags).
- `bot update --bot <bot>` resolves by immutable `id` first, then current
  `name`. All fields — `--name` (unique and disjoint from all Bot `id`s and
  reserved names), `--command`, and `--soul` — are editable; cwd instruction
  files regenerate without overwriting `MEMORY.md`. Launch-command changes
  affect newly started panels only; running panels keep their process and the
  CLI prints a notice on stderr.
- `bot delete --bot <bot>` refuses while any project or task Room still
  lists the Bot or unresolved deliveries exist for it; it never alters that
  Room history or stops running processes. A Bot's direct Room is its
  conversation with the owner and goes with the Bot, so a Bot that has one is
  deleted only with `--confirm` and after its active panel has been released.
- `bot list` and `bot show --bot <bot>` output JSON (JSONL for `list`),
  including immutable `id`, current `name`, `command` argv, `home` path
  (`bots/<id>/`), and the first paragraph of `SOUL.md` as `purpose`.

## Rooms

- `room create` creates a Room with an immutable `id`, an immutable
  workspace-monotonic `number` (`#1`, `#2`, ...), an editable `--title`,
  optional repeatable `--tag`s (normalized lowercase `^[a-z0-9][a-z0-9:_-]{0,31}$`),
  and at least one existing Bot (`--bot`). Without `--parent`, it creates a
  top-level project/management Room; with `--parent <room>`, it creates a child
  task Room under that existing Room (cycles and depth-guard violations are
  refused). `--note` appends an optional unaddressed first Record; creation
  wakes nobody. When `--title` is omitted and `--note` is non-blank, Tearoom
  derives a starter title from the first trimmed line of `--note` (otherwise
  `--title` is required).
- `room create --direct --bot <bot>` returns the Bot's direct Room, creating it
  on first use (lookup-or-create, so at most one exists per Bot). It is named
  after the Bot, staffed by that Bot alone, takes no `--title`, `--parent`,
  `--coordinator`, `--tag`, or `--note`, is never a valid `--parent`, and
  `room update` refuses roster, coordinator, and tag patches on it (a direct
  Room carries no tags). Every Room JSON carries its immutable `kind`
  (`project` or `direct`).
- `room update --room <room>` edits any combination of `--title`, roster
  (`--add-bot`, `--remove-bot`), `--coordinator` (`""` clears it), and tags
  (`--add-tag`, `--remove-tag`). Removing the final Bot is always refused, and
  `id`, `number`, records, `parent`, and `room#seq` references stay intact.
  Both the owner and Bots may refine a Room's `--title` or tags as work evolves.
- `room list` prints Rooms as JSON (including `id`, `number`, `title`,
  `parent`, `roster`, `coordinator`, `tags`, and projected `progress` with
  `waiting_on` or latest outcome note for child task Rooms). `--parent <room>`
  lists direct children of one management Room; `--top-level` lists top-level
  management Rooms (direct Rooms are left out); `--bot <bot>` filters to Rooms
  whose roster includes that Bot, its direct Room included (matching the
  desktop Bot page); `--status` filters child task
  Rooms by projected progress (`todo`, `in_progress`, `waiting`, `delivered`,
  `canceled`, or `needs_you`); repeatable `--tag` filters to Rooms carrying all
  listed tags (AND semantics); and `--query <text>` filters case-insensitively
  across `#number`, `title`, `tags`, and `waiting_on`.
- `room show` prints one Room's metadata (`id`, `number`, `title`, `kind`,
  `parent`, `roster`, `coordinator`, `tags`, `files` path) and (for task Rooms) derived
  `progress` (`todo`, `in_progress`, `waiting` with `waiting_on`, `delivered`,
  or `canceled`) without starting the collaboration service. Passing `--observe`
  also queries `hc` for each roster Bot's live panel status (`unknown` on
  lookup failure) and folds live `blocked`/`error` panels into `needs_you`.
- `needs_you` is a list of the reasons a Room still needs the owner, in a
  fixed order: `ask` (an unanswered `--to @owner` ask; `owner_ask_seq` names
  the latest), `blocked` (only with `--observe`), and `unknown` (an unresolved
  delivery). Several can hold at once; `--status needs_you` selects any
  non-empty list. Older builds returned a boolean for this field.
- `room restart --room <room> --bot <bot> [--confirm]` explicitly replaces one
  Room-Bot `hc` panel with a fresh conversation in `bots/<id>/`, refusing while
  working and refusing without `--confirm` while a `submitted` or `unknown`
  delivery awaits reconciliation. Room history stays intact in the Store.
- `room delete` removes a Room (including its `files/` directory) when it has
  no child Rooms and no unresolved deliveries; without `--confirm` it refuses
  and states what would be removed. Running Agent panels are named with their
  `tearoom hc kill` commands rather than killed silently.
- `--room <room>` resolves by immutable `id` first, then short Room number
  (`#108` or `108` — quote `'#108'` or pass bare `108` in POSIX shells where
  unquoted `#` starts a comment), then unique `title`; an unknown or ambiguous
  reference fails with exit 1 (listing matching `id`s when titles collide).

## Append, read, and progress records

- `send` appends one immutable Record and prints it as JSON:
  `{"room":"<id>","seq":43,"author":"<bot-id>","at":"2026-12-01T10:01:00Z","content":...}`.
- **Author validation:** `--as` accepts `owner` or a Bot `id`/current `name`
  (resolved and stored as canonical `id`), falling back to `TEAROOM_ACTOR`,
  then `owner`. `tearoom` is reserved strictly for runtime-written state events
  and is refused on CLI `send`. Unknown or empty authors are refused (exit 1).
- **Addressing:** only explicit `--to @<bot|owner>,...` targets take effect;
  names in message text stay ordinary text. Bot targets (resolved by `id` or
  current `name`, stored by immutable `id`) wake their Room-scoped panels and
  activate the background service only after the Record is saved. Explicit
  `--to @owner` is valid in any Room (requiring no roster membership), starts
  no service or Bot panel when no Bot is also mentioned, and surfaces
  `Needs you` directly to the owner until `owner` replies in that Room (or a
  task Room records `delivered` or `canceled`). Unknown recipients, `@all`,
  and empty `--to` are refused.
- **Structured asks:** a Bot asks with numbered choices through
  `send --json '{"text":"<question>","mentions":["owner"],"ask":{"options":["<choice 1>","<choice 2>"]}}'`.
  The owner answers with one Record in the same Room that references the ask
  and addresses the asking Bot, so only that ask clears and the Bot is woken;
  an owner Record without `--reply-to` clears only the latest open ask, and
  recording `delivered` or `canceled` clears all of them.
- `--reply-to <room>#<seq>` records a structured `reply_to` reference anchored
  to immutable Room `id`. `--idempotency-key <key>` is scoped per
  `(room, author, key)`.
- `read` prints JSONL (one Record per line, no envelope, no saved cursor).
  Empty results print nothing and exit 0. `--after e<seq>` sets an exclusive
  start boundary; `--tail <n>` prints the last `n` records (`0` prints none).
- **Task progress (`--progress`):** valid on child task Rooms only (refused on
  top-level management Rooms), cannot be combined with `--to`, and requires
  non-blank `--text`. A child task Room starts at `todo`, moves to
  `in_progress` on its first addressed assignment, and transitions to `waiting`
  (external dependency; `waiting_on` is projected from trimmed `--text`),
  `delivered`, `canceled` (abandoned with explicit reason, keeping full Room
  history), or `reopened` (back to `in_progress`) via `--progress`
  ([storage-layout.md](storage-layout.md#record-content-wire-shapes)):

```sh
tearoom send --room '#108' --to @owner --text "Proceed with live device test or stop at dry-run?"
tearoom send --room '#108' --progress waiting --text "Waiting for MR review from @alice."
tearoom send --room '#108' --progress delivered --text "Checks passed. Commit abc123."
tearoom send --room '#108' --progress canceled --text "Superseded by #112; keeping audit trail."
tearoom send --room '#108' --progress reopened --text "Cover the restart case."
```

Any later addressed `send --to @<bot>` (from the owner, parent coordinator, or
an external checker) moves a `waiting` Room back to `in_progress` and wakes the
target Bot. Recording `delivered` or `canceled` triggers idle panel release and
one-hop lifecycle event propagation to the direct `parent` Room
([collaboration.md](../architecture/collaboration.md#child-to-parent-state-event-propagation)).

## Service and runtime commands

- `service start` ensures the per-user collaboration service is running;
  `service status` reports service state; `service stop` stops Tearoom-owned
  Bot terminals and the service while preserving Room history and unrelated
  `hc` terminals. The service always exits on stop: a cleanup that fails is
  recorded and retried by the next `service stop`, which finishes it from the
  CLI when no service is running. Left with no live Bot panel and nothing in
  flight for `TEAROOM_IDLE_SECS` (a positive whole number of seconds, default
  1800), the service first releases idle panels and then exits by itself; the
  next addressed send starts it again.
- Idle release applies to every Room, management or task, and only to panels
  observed `idle` with no delivery queued or in flight: a working or blocked
  panel is never released by inactivity. The next wake after a release starts
  a fresh conversation reading the Room and is never reported `unknown`.
- A CLI call that cannot reach `hc` starts an `hc` core on demand. Set
  `TEAROOM_HC_AUTOSTART=0` to forbid that (checks and harnesses that must not
  leave a process behind): `hc` then has to be running already, and a call
  that cannot connect fails.
- `service deliveries [--room <room>]` prints durable delivery intents;
  `service resolve` settles only `unknown` deliveries (`delivered`, `skip`, or
  `retry --confirm`).
- `tearoom hc` exposes the embedded `herdr-core` CLI (`tearoom hc update` is
  disabled). `tearoom skill` prints the Agent guide (`--pi-extension` prints
  the bundled Pi status extension).

## Failure contract

Diagnostics go to stderr; machine-readable output goes to stdout.
[exit-codes.md](exit-codes.md) is the sole exit-code authority.
