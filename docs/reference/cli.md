---
type: reference
title: CLI reference
description: Authoritative command contract for the tearoom CLI under the Bot, Room, and Record model.
resource: src/cli.rs
tags: [reference, cli, contract]
timestamp: 2026-11-30
---

# CLI reference

The CLI is Tearoom's top-level automation interface and sole command contract.
Implementation gaps against the currently shipped pre-cutover binary (`role`,
`task`, `--task-list`, `room move`, `tree`) are tracked in
[status.md](../architecture/status.md#bot-model-cutover); executable proof
belongs in [evaluations.md](../evaluations.md).

Every command operates on the single user workspace (`~/.tearoom`, overridable
via `TEAROOM_HOME`).

## Command surface

```text
tearoom bot init --name <name> --agent <agent> --command <program> [--arg <arg>...] [--model <value>] [--device local] [--soul <text>]
tearoom bot update --bot <bot> [--name <new-name>] [--agent <agent>] [--command <program> [--arg <arg>...]] [--model <value>] [--soul <text>]
tearoom bot delete --bot <bot>
tearoom bot list
tearoom bot show --bot <bot>

tearoom room init --title <title> --bot <bot,...> [--parent <room>] [--coordinator <bot>] [--note <text>]
tearoom room update --room <room> [--title <new-title>]
tearoom room list [--parent <room> | --top-level]
tearoom room show --room <room>
tearoom room delete --room <room> [--confirm]
tearoom room bots --room <room> [--add <bot,...>] [--remove <bot,...>] [--coordinator <bot>] [--observe]
tearoom room open --room <room>
tearoom room herdr ensure --room <room>

tearoom send --room <room> <text> [--as <author>] [--to @<bot>,...] [--reply-to <room>#<seq>] [--idempotency-key <key>]
tearoom send --room <room> --text <text> [--as <author>] [--to @<bot>,...] [--reply-to <room>#<seq>] [--idempotency-key <key>]
tearoom send --room <room> --json <json> [--as <author>] [--idempotency-key <key>]
tearoom read --room <room> [--after e<seq>] [--tail <n>]

tearoom collab run
tearoom collab pair [--port <port>]
tearoom collab deliveries [--room <room>]
tearoom collab resolve --room <room> --seq <seq> --bot <bot> --outcome <delivered|skip|retry> [--confirm]
tearoom collab restart --room <room> --bot <bot> [--confirm]
tearoom collab wake --room <room> --bot <bot> (--at <iso-time> | --in <duration> | --on-delivered <other-room>) --note <text>
tearoom collab wakes [--room <room>]
tearoom collab wake cancel <wake-id>
tearoom service status
tearoom service stop

tearoom hc [args...]
tearoom skill [--pi-extension]
tearoom --version
```

## Bots

- `bot init` creates `bots/<id>/` (`bot.json`, `SOUL.md`, `MEMORY.md`,
  `memory/`, and generated `AGENTS.md` / `CLAUDE.md`) with an immutable `id`
  and editable `--name`, initializes the workspace on first write, and ensures
  the default `General` top-level Room exists when the first Bot is created.
  `owner` and `tearoom` are reserved. `--command` (with repeatable `--arg`)
  defines the full launch argv; `--device` defaults to `local` and refuses any
  other value.
- `bot update --bot <bot>` resolves by immutable `id` first, then current
  `name`. All fields — including `--name` (must stay unique and disjoint from
  every Bot `id` and reserved names), `--agent`, `--command`, `--model`, and
  `--soul` — are editable; cwd instruction files regenerate without overwriting
  `MEMORY.md`. Launch-field changes affect newly started panels only; running
  panels keep their process and the CLI prints a notice on stderr.
- `model` mapping has one owner (`Bot::model_args`): `agy`, `claude`, and `pi`
  append `--model <value>`; `codex` appends `-m <value>`; other agents append
  nothing; nothing is appended if `command` already carries that flag.
  `--model ""` clears it.
- `bot delete --bot <bot>` refuses while any Room still lists the Bot or
  unresolved deliveries exist for it; it never alters Room history or stops
  running processes.
- `bot list` and `bot show --bot <bot>` output JSON (JSONL for `list`),
  including immutable `id`, current `name`, and the first paragraph of
  `SOUL.md` as `purpose`.

## Rooms

- `room init` creates a Room with an immutable `id`, editable `--title`, and at
  least one existing Bot (`--bot`). Without `--parent`, it creates a top-level
  project/management Room (a default `General` top-level Room exists for
  miscellaneous tasks); with `--parent <room>`, it creates a child task Room
  under that existing Room (cycles and depth-guard violations are refused).
  `--note` appends an optional unaddressed first Record; creation wakes nobody.
- `room update` edits only `--title`; `id`, records, `parent`, roster, and
  `room#seq` references stay intact.
- `room list` prints Rooms as JSON (including `id`, `title`, `parent`, `roster`,
  `coordinator`, and projected `progress` for child task Rooms). `--parent
  <room>` lists direct children of one management Room; `--top-level` lists
  top-level management Rooms.
- `room show` prints one Room's metadata, roster, coordinator, `files` path,
  and (for task Rooms) derived `progress` (`todo`, `in_progress`, `waiting`
  with `waiting_on`, or `delivered`) without starting the collaboration service.
- `room bots` lists or edits a Room's roster and optional `--coordinator`
  (`--coordinator ""` clears it). Removing the final Bot is always refused.
  `--observe` queries `hc` for each Bot's live panel status (`unknown` on
  lookup failure).
- `room delete` removes a Room with no child Rooms and no unresolved
  deliveries; without `--confirm` it refuses and states what would be removed.
  Running Agent panels are named with their `tearoom hc kill` commands rather
  than killed silently.
- `room open` and `room herdr ensure` manage the optional local Herdr session
  for that Room ([agent-integration.md](agent-integration.md#herdr-session-per-room)).
- `--room <room>` resolves by immutable `id` first, then unique `title`; an
  unknown reference fails with exit 1.

## Append, read, and progress records

- `send` appends one immutable Record and prints it as JSON:
  `{"room":"<id>","seq":43,"author":"builder","at":"2026-11-30T10:01:00Z","content":...}`.
- **Author validation:** `--as` accepts `owner`, `tearoom`, or a Bot `id`/current
  `name` (resolved and stored as canonical `id`), falling back to
  `TEAROOM_ACTOR`, then `owner`. Unknown or empty authors are refused (exit 1).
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
- **Task progress records:** a child task Room starts at `todo`, moves to
  `in_progress` on its first addressed assignment, and transitions to
  `waiting` (external dependency with non-blank `text` as `waiting_on`),
  `delivered`, or `reopened` (back to `in_progress`) via unaddressed JSON
  records:

```sh
tearoom send --room <id> --json '{"room_progress":"waiting","text":"Waiting for MR review from @alice; one-shot wake at 16:15."}'
tearoom send --room <id> --json '{"room_progress":"delivered","text":"Checks passed. Commit abc123."}'
tearoom send --room <id> --json '{"room_progress":"reopened","text":"Cover the restart case."}'
```

Recording `delivered` triggers idle panel release, expires stale one-shot
wakes for that Room, and emits one-hop lifecycle event propagation to its
direct `parent` Room
([collaboration.md](../architecture/collaboration.md#child-to-parent-state-event-propagation)).

## Collaboration, service, and runtime commands

- `collab run` ensures the per-user collaboration service is running;
  `collab pair` enables the opt-in LAN face and prints the address and
  six-digit pairing code ([lan-face.md](lan-face.md)).
- `collab deliveries` prints durable delivery intents; `collab resolve` settles
  only `unknown` deliveries (`delivered`, `skip`, or `retry --confirm`);
  `collab restart` explicitly replaces one Room-Bot panel.
- `collab wake` registers a persisted one-shot wake (`--at`, `--in`, or
  `--on-delivered`) in `wakes.json` and ensures the service is running;
  `collab wakes` lists pending wakes and `collab wake cancel <wake-id>` removes
  one ([collaboration.md](../architecture/collaboration.md#waiting-and-one-shot-wakes)).
- `service status` reports service state and LAN face state; `service stop`
  stops Tearoom-owned Bot terminals and the service while preserving Room
  history and unrelated `hc` terminals.
- `tearoom hc` exposes the embedded `herdr-core` CLI (`tearoom hc update` is
  disabled). `tearoom skill` prints the Agent guide (`--pi-extension` prints
  the bundled Pi status extension).

## Failure contract

Diagnostics go to stderr; machine-readable output goes to stdout.
[exit-codes.md](exit-codes.md) is the sole exit-code authority.
