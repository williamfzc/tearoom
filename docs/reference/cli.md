---
type: reference
title: CLI reference
description: Authoritative command contract for the tearoom CLI under the Bot, Room, and Record model.
resource: src/cli.rs
tags: [reference, cli, contract]
timestamp: 2026-12-01
---

# CLI reference

The CLI is Tearoom's top-level automation interface and sole command contract.
Implementation gaps against the currently shipped pre-cutover binary (`role`,
`task`, `--task-list`, `room move`, `tree`, `collab pair`) are tracked in
[status.md](../architecture/status.md#bot-model-cutover); executable proof
belongs in [evaluations.md](../evaluations.md).

Every command operates on the single user workspace (`~/.tearoom`, overridable
via `TEAROOM_HOME`).

## Command surface

```text
tearoom bot init --name <name> --command <program> [--arg <arg>...] [--soul <text>]
tearoom bot update --bot <bot> [--name <new-name>] [--command <program> [--arg <arg>...]] [--soul <text>]
tearoom bot delete --bot <bot>
tearoom bot list
tearoom bot show --bot <bot>

tearoom room init --title <title> --bot <bot,...> [--parent <room>] [--coordinator <bot>] [--note <text>]
tearoom room update --room <room> [--title <new-title>]
tearoom room list [--parent <room> | --top-level] [--bot <bot>]
tearoom room show --room <room>
tearoom room delete --room <room> [--confirm]
tearoom room bots --room <room> [--add <bot,...>] [--remove <bot,...>] [--coordinator <bot>] [--observe]

tearoom send --room <room> --text <text> [--as <author>] [--to @<bot>,...] [--reply-to <room>#<seq>] [--progress <waiting|delivered|reopened>] [--idempotency-key <key>]
tearoom send --room <room> --json <json> [--as <author>] [--idempotency-key <key>]
tearoom read --room <room> [--after e<seq>] [--tail <n>]

tearoom collab run
tearoom collab deliveries [--room <room>]
tearoom collab resolve --room <room> --seq <seq> --bot <bot> --outcome <delivered|skip|retry> [--confirm]
tearoom collab restart --room <room> --bot <bot> [--confirm]
tearoom service status
tearoom service stop

tearoom hc [args...]
tearoom skill [--pi-extension]
tearoom --version
```

## Bots

- `bot init` inserts the Bot (`id`, `name`, `command`) into `tearoom.sqlite`,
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
- `bot delete --bot <bot>` refuses while any Room still lists the Bot or
  unresolved deliveries exist for it; it never alters Room history or stops
  running processes.
- `bot list` and `bot show --bot <bot>` output JSON (JSONL for `list`),
  including immutable `id`, current `name`, `command` argv, `home` path
  (`bots/<id>/`), and the first paragraph of `SOUL.md` as `purpose`.

## Rooms

- `room init` creates a Room with an immutable `id`, editable `--title`, and at
  least one existing Bot (`--bot`). Without `--parent`, it creates a top-level
  project/management Room; with `--parent <room>`, it creates a child task Room
  under that existing Room (cycles and depth-guard violations are refused).
  `--note` appends an optional unaddressed first Record; creation wakes nobody.
- `room update` edits only `--title`; `id`, records, `parent`, roster, and
  `room#seq` references stay intact.
- `room list` prints Rooms as JSON (including `id`, `title`, `parent`, `roster`,
  `coordinator`, and projected `progress` with `waiting_on` or latest outcome
  note for child task Rooms). `--parent <room>` lists direct children of one
  management Room; `--top-level` lists top-level management Rooms; `--bot
  <bot>` filters to Rooms whose roster includes that Bot (matching the desktop
  Bot Status view).
- `room show` prints one Room's metadata, roster, coordinator, `files` path,
  and (for task Rooms) derived `progress` (`todo`, `in_progress`, `waiting`
  with `waiting_on`, or `delivered`) without starting the collaboration service.
- `room bots` lists or edits a Room's roster and optional `--coordinator`
  (`--coordinator ""` clears it). Removing the final Bot is always refused.
  `--observe` queries `hc` for each Bot's live panel status (`unknown` on
  lookup failure).
- `room delete` removes a Room (including its `files/` directory) when it has
  no child Rooms and no unresolved deliveries; without `--confirm` it refuses
  and states what would be removed. Running Agent panels are named with their
  `tearoom hc kill` commands rather than killed silently.
- `--room <room>` resolves by immutable `id` first, then unique `title`; an
  unknown or ambiguous reference fails with exit 1 (listing matching `id`s when
  titles collide).

## Append, read, and progress records

- `send` appends one immutable Record and prints it as JSON:
  `{"room":"<id>","seq":43,"author":"<bot-id>","at":"2026-12-01T10:01:00Z","content":...}`.
- **Author validation:** `--as` accepts `owner` or a Bot `id`/current `name`
  (resolved and stored as canonical `id`), falling back to `TEAROOM_ACTOR`,
  then `owner`. `tearoom` is reserved strictly for runtime-written state events
  and is refused on CLI `send`. Unknown or empty authors are refused (exit 1).
- **Addressing:** only explicit `--to @<bot>,...` targets (resolved by `id` or
  current `name` and stored by immutable `id`) wake Bots; names in message text
  stay ordinary text. Addressed sends store structured JSON (`text`,
  `mentions`) and activate the background service only after the Record is
  saved. Unknown Bots, `@all`, and empty `--to` are refused.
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
  `delivered`, or `reopened` (back to `in_progress`) via `--progress`
  ([storage-layout.md](storage-layout.md#record-content-wire-shapes)):

```sh
tearoom send --room <id> --progress waiting --text "Waiting for MR review from @alice."
tearoom send --room <id> --progress delivered --text "Checks passed. Commit abc123."
tearoom send --room <id> --progress reopened --text "Cover the restart case."
```

Any later addressed `send --to @<bot>` (from the owner, parent coordinator, or
an external checker) moves a `waiting` Room back to `in_progress` and wakes the
target Bot. Recording `delivered` triggers idle panel release and one-hop
lifecycle event propagation to the direct `parent` Room
([collaboration.md](../architecture/collaboration.md#child-to-parent-state-event-propagation)).

## Collaboration, service, and runtime commands

- `collab run` ensures the per-user collaboration service is running.
- `collab deliveries` prints durable delivery intents; `collab resolve` settles
  only `unknown` deliveries (`delivered`, `skip`, or `retry --confirm`);
  `collab restart` explicitly replaces one Room-Bot panel.
- `service status` reports service state; `service stop` stops Tearoom-owned
  Bot terminals and the service while preserving Room history and unrelated
  `hc` terminals.
- `tearoom hc` exposes the embedded `herdr-core` CLI (`tearoom hc update` is
  disabled). `tearoom skill` prints the Agent guide (`--pi-extension` prints
  the bundled Pi status extension).

## Failure contract

Diagnostics go to stderr; machine-readable output goes to stdout.
[exit-codes.md](exit-codes.md) is the sole exit-code authority.
