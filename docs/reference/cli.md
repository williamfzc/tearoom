---
type: reference
title: CLI reference
description: Authoritative command contract for the tearoom CLI under the Bot, Room, and Record model.
resource: src/cli.rs
tags: [reference, cli, contract]
timestamp: 2026-12-05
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

tearoom send --room <room> --text <text> [--as <author>] [--to @<bot|owner>,...] [--reply-to <room>#<seq> [--cancel]] [--progress <waiting|delivered|canceled|reopened>] [--idempotency-key <key>]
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
  refused). `--note` appends the brief as an unaddressed first Record: the
  note is the brief on record and wakes nobody; a task starts when the worker
  is addressed with `send --to`. `room create` prints the same projection
  `room list` gives, so
  a fresh child task Room reads `"progress": "todo"`, and creating with
  `--parent` makes sure the parent's files directory exists (the wake
  envelope advertises it as `TEAROOM_PARENT_FILES`). When `--title` is omitted
  and `--note` is non-blank, Tearoom
  derives a starter title from the first trimmed line of `--note` (otherwise
  `--title` is required).
- `room create --direct --bot <bot>` returns the Bot's direct Room, creating it
  on first use (lookup-or-create, so at most one exists per Bot). It is named
  after the Bot, staffed by that Bot alone, takes no `--title`, `--parent`,
  `--coordinator`, `--tag`, or `--note`, is never a valid `--parent`, follows
  its Bot's `name` while its title still equals the Bot's previous name (a
  title the owner customized is left alone), and
  `room update` refuses roster, coordinator, and tag patches on it (a direct
  Room carries no tags). Every Room JSON carries its immutable `kind`
  (`project` or `direct`).
- `room update --room <room>` edits any combination of `--title`, roster
  (`--add-bot`, `--remove-bot`), `--coordinator` (`""` clears it), and tags
  (`--add-tag`, `--remove-tag`). Removing the final Bot is always refused, and
  so is a `--remove-bot` name that is not on the Room roster (exit 1,
  `bot "<name>" is not on the Room roster`);
  `id`, `number`, records, `parent`, and `room#seq` references stay intact.
  Both the owner and Bots may refine a Room's `--title` or tags as work evolves.
- `room list` prints Rooms as JSON Lines, one Room per line like `bot list`
  (including `id`, `number`, `title`, `parent`, `roster`, `coordinator`,
  `tags`, and projected `progress` with `waiting_on` or latest outcome note
  for child task Rooms). `--parent <room>` lists direct children of one
  management Room; `--top-level` lists top-level
  management Rooms (direct Rooms are left out); `--bot <bot>` filters to Rooms
  whose roster includes that Bot, its direct Room included (matching the
  desktop Bot page); `--status` filters child task
  Rooms by projected progress (`todo`, `in_progress`, `waiting`, `delivered`,
  `canceled`, or `needs_you`); repeatable `--tag` filters to Rooms carrying all
  listed tags (AND semantics); and `--query <text>` filters case-insensitively
  across `#number`, `title`, `tags`, `waiting_on`, and the projected outcome
  note.
- `room show` prints one Room's metadata (`id`, `number`, `title`, `kind`,
  `parent`, `roster`, `coordinator`, `tags`, `files` path), `undelivered`
  (how many deliveries to this Room are still `pending`, `submitting`, or
  `submitted`), `joinRecipe` (the CLI recipe an outside process runs to reach
  this Room — the text the desktop's Copy room link copies; it exports
  `TEAROOM_HOME`, `TEAROOM_SERVICE_DIR`, `HC_SOCKET`, and `HC_SESSION` when
  they are set), and (for task Rooms) derived
  `progress` (`todo`, `in_progress`, `waiting` with `waiting_on`, `delivered`,
  or `canceled`) without starting the collaboration service. Passing `--observe`
  also queries `hc` for each roster Bot's live panel status (`unknown` on
  lookup failure) and folds live `blocked`/`error` panels into `needs_you`; a
  live panel that has not reported any status for more than 30 seconds while
  a delivery to it is in flight counts as `blocked` too — a panel that just
  started does not.
- `needs_you` is a list of the reasons a Room still needs the owner, in a
  fixed order: `ask` (an unanswered `--to @owner` ask; `owner_ask_seq` names
  the latest), `blocked` (only with `--observe`), and `unknown` (an unresolved
  delivery). Several can hold at once; `--status needs_you` selects any
  non-empty list. Older builds returned a boolean for this field.
- `room restart --room <room> --bot <bot> [--confirm]` explicitly replaces one
  Room-Bot `hc` panel with a fresh conversation in `bots/<id>/`, refusing while
  working and refusing without `--confirm` while a `submitted` or `unknown`
  delivery awaits reconciliation. It prints two lines on success:
  `restarted <panel>` and `the next message starts a fresh conversation`.
  Room history stays intact in the Store.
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
- **Wakes:** a Bot parks its future attention with
  `send --json '{"text":"<what to say>","wake":{"to":["@self"],"in":3600}}'`
  ([wakes.md](../architecture/wakes.md)). The clause carries `to`
  (`@name`/id Bots on the Room roster, or `@self` for the writing Bot —
  refused on an owner-written wake; `@owner` and `@all` are not wake
  recipients, and duplicate recipients are refused), a trigger (`at`, `in`,
  `every` with an optional `at` anchor; no trigger requires `run`), an
  optional `run` command, `when`, `once`, and `until`. The clause is
  validated before the Record is stored and an invalid one is refused with
  exit code 1 and a `wake: …` message — including a plan that cannot be
  placed on the calendar. A blank `text` is refused too, and so is a payload
  that mixes purposes: `wake` with `mentions`, `ask`, or `room_progress`,
  because a wake is its own unaddressed Record. A Room's seventeenth open
  wake is refused, and a replacement takes no new slot. `wake.to` is
  rewritten to resolved Bot ids before storage
  (Bots can be renamed; ids cannot). The service scheduler acts on open
  wakes each tick: it launches `run` commands as `no_parent` `hc` terminals
  labelled `tearoom.wake.room`/`seq`/`occ` (never `tearoom.room`, so
  released panels cannot kill them), at most four per Room, and appends one
  `wake_event` firing per occurrence with author `tearoom` and the exit, or
  `deadline`, `missed`, or `failed` when the command could not be started.
  `room show` reports open wakes as `openWakes` (ordered by seq: `seq`,
  `author`, `text`, `life`, `to`, `schedule`, `run`, `until`, `lastFiring`,
  plus the runtime facts `running`, `lastCheck`, and `occurrences`), and a
  task Room holding an open one-shot wait with a recipient projects as
  `waiting`. A wake closes when it fires its last firing, when its Room's
  task records `delivered` or `canceled`, or by an explicit cancel:
  `--reply-to <room>#<seq> --cancel`, or `"cancel": true` beside `reply_to`
  in `--json`, from the owner or any Bot on the Room's roster, naming an open
  wake of the same Room. A plain reply closes nothing — it is a comment on
  the wake — and a cancel wakes nobody: it kills a running command without a
  firing. Editing a wake is a cancel that also carries the new `wake`
  clause. A wake whose recipients have all left the roster is `dormant` in
  `openWakes`: it launches nothing, fires only its own deadline, keeps no
  service alive, and comes back if a recipient does. The event types
  `wake_event` and `child_progress` are the runtime's alone; `send --json`
  refuses them from anyone else.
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
A lifecycle event recorded while the service is not running is queued
durably and propagates the next time the service runs.

## Service and runtime commands

- `service start` ensures the per-user collaboration service is running;
  `service status` reports service state; `service stop` stops Tearoom-owned
  Bot terminals and the service while preserving Room history and unrelated
  `hc` terminals. The service always exits on stop: a cleanup that fails is
  recorded and retried by the next `service stop`, which finishes it from the
  CLI when no service is running. Left with no live Bot panel, nothing in
  flight, and no wake open for `TEAROOM_IDLE_SECS` (a positive whole number
  of seconds, default 1800), the service first releases idle panels and then
  exits by itself; the next addressed send starts it again. An open wake is
  in-flight work: its command keeps running in its wake-labelled terminal
  while the panel is released, and the firing wakes the Bot like any message.
- Idle release applies to every Room, management or task, and only to panels
  observed `idle` with no delivery queued or in flight: a working or blocked
  panel is never released by inactivity. The next wake after a release starts
  a fresh conversation reading the Room and is never reported `unknown`.
- A CLI call that cannot reach `hc` starts an `hc` core on demand. Set
  `TEAROOM_HC_AUTOSTART=0` to forbid that (checks and harnesses that must not
  leave a process behind): `hc` then has to be running already, and a call
  that cannot connect fails.
- `service deliveries [--room <room>]` prints durable delivery intents; each
  row carries `attempts`, the number of times Tearoom launched that panel for
  the delivery; past three launches with no submitted turn, the delivery ends
  `unknown`. `service resolve` settles only `unknown`
  deliveries (`delivered`, `skip`, or `retry --confirm`). A successful retry
  queues the row with a fresh launch count and activates the service, starting
  it when it is not
  running; if it cannot start, the command exits 1 with
  `retry queued; it starts when the service next runs: <error>`.
- `tearoom hc` exposes the embedded `herdr-core` CLI (`tearoom hc update` is
  disabled). `tearoom skill` prints the Agent guide (`--pi-extension` prints
  the bundled Pi status extension).

## Failure contract

Diagnostics go to stderr; machine-readable output goes to stdout.
[exit-codes.md](exit-codes.md) is the sole exit-code authority.
