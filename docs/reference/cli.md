---
type: reference
title: CLI reference
description: Authoritative command contract for the tearoom CLI under the Format-6 Bot, Project, Task, and Worker model.
resource: src/cli.rs
tags: [reference, cli, contract]
timestamp: 2026-12-05
---

# CLI reference

The CLI is Tearoom's top-level automation interface and sole command contract.
Implementation and desktop cutover status are tracked
in [status.md](../architecture/status.md#format-6-cutover); executable proof
belongs in [evaluations.md](../evaluations.md).

Every command operates on the single user workspace (`~/.tearoom`, overridable
via `TEAROOM_HOME`). References (`--project`, `--task`) accept an immutable
`id`, bare number `N`, quoted `'#N'` (avoid unquoted `#N` in shells), or unique
title.

## Command surface

```text
tearoom bot create --name <name> --command <program> [--arg <arg>...] [--soul <text>]
tearoom bot update --bot <bot> [--name <new-name>] [--command <program> [--arg <arg>...]] [--soul <text>]
tearoom bot delete --bot <bot> [--confirm]
tearoom bot list
tearoom bot show --bot <bot>

tearoom project create --title <title> [--bot <bot,...>]
tearoom project update --project <project> [--title <new-title>] [--add-bot <bot,...>] [--remove-bot <bot,...>]
tearoom project list [--bot <bot>]
tearoom project show --project <project> [--observe]
tearoom project delete --project <project> [--confirm]
tearoom project restart --project <project> --bot <bot> [--confirm]
tearoom project send --project <project> --text <text> [--as <author>] [--to @<bot|owner>,...] [--quiet] [--reply-to <seq> [--cancel]] [--idempotency-key <key>]
tearoom project send --project <project> --json <json> [--as <author>] [--idempotency-key <key>]
tearoom project read --project <project> [--after e<seq>] [--tail <n>]
tearoom project inbox --project <project> [--bot <bot>] [--all]
tearoom project inbox ack --project <project> [--bot <bot>] --up-to <inbox-seq>

tearoom task create --project <project> --title <title> [--description <text>] [--tag <tag>...] [--assign <bot>...]
tearoom task update --task <task> [--title <new-title>] [--description <text>] [--add-tag <tag>...] [--remove-tag <tag>...] [--assign <bot>...] [--unassign <bot>...]
tearoom task status --task <task> --set <todo|in_progress|waiting|delivered|canceled|reopened> --text <reason> [--as <author>] [--idempotency-key <key>]
tearoom task list [--project <project>] [--status <todo|in_progress|waiting|delivered|canceled|needs_you>] [--tag <tag>...] [--query <text>]
tearoom task show --task <task> [--observe]
tearoom task delete --task <task> [--confirm]
tearoom task note --task <task> --text <text> [--as <author>] [--to @<bot|owner>...] [--ask-option <label>...] [--quiet] [--reply-to <seq>] [--idempotency-key <key>]
tearoom task read --task <task> [--after e<seq>] [--tail <n>]

tearoom worker spawn --task <task> (--agent <preset> | --command <program> [--arg <arg>...]) --prompt <text> [--cwd <dir>] [--idempotency-key <key>]
tearoom worker report [--worker <worker>] --text <text> [--idempotency-key <key>]
tearoom worker list [--task <task>] [--state <pending|launching|running|done|empty|failed|canceled|lost|unconfirmed|active>]
tearoom worker show --worker <worker> [--observe]
tearoom worker stop --worker <worker> [--reason <text>]

tearoom service start
tearoom service status
tearoom service stop
tearoom service inbox [--project <project>]
tearoom service reset-knock --project <project> --bot <bot>

tearoom hc [args...]
tearoom skill [--pi-extension]
tearoom --version
```

## Bots

- `bot create` inserts the Bot (`id`, unique `name`, non-empty `command` argv)
  into `tearoom.sqlite`, initializes the Format-6 workspace on first write,
  creates the Bot's single implicit direct Project (`direct_bot_id`, hidden from
  `project list`), and populates `bots/<id>/` (`SOUL.md`, `MEMORY.md`,
  `memory/`, and generated `AGENTS.md` / `CLAUDE.md`). `id` is `<slug>-<8hex>`;
  `owner`, `tearoom`, and `all` are reserved.
- `bot update --bot <bot>` resolves by `id` then `name`. Edits `--name`,
  `--command` (with repeatable `--arg`), and `--soul`, regenerating cwd guides
  without overwriting `MEMORY.md`. Command edits affect newly started sessions
  only.
- `bot delete --bot <bot>` refuses while any user Project (`direct_bot_id IS
  NULL`) still lists the Bot or unresolved deliveries remain; requires
  `--confirm`, cascades its implicit direct Project, and never alters historical
  Records on user Projects.
- `bot list` (JSONL) and `bot show --bot <bot>` (JSON) return `id`, `name`,
  `command`, `home`, `purpose` (first paragraph of `SOUL.md`), `directProjectId`,
  and `created`.

## Projects

- `project create --title <t> [--bot <bot,...>]` creates a top-level user
  Project with immutable `id`, monotonic `#number`, editable `title`, optional
  Bot roster (allowing pure Task Projects with zero explicit Bot members), and
  `projects/<id>/files/`. If no workspace exists yet, this command initializes
  the Format-6 store first; no Bot setup is required. Creates no hidden Tasks
  and wakes nobody.
- `project update` edits `--title` and Bot membership (`--add-bot`,
  `--remove-bot`; removing the final Bot of a direct Project is refused).
- `project list [--bot <bot>]` prints JSONL user Projects (`direct_bot_id IS
  NULL`) with `id`, `number`, `title`, `bots`, open task counts, and `needs_you`
  counts. The reasons are the three defined in
  [product.md](../product.md#desktop-workspace) (`ask`, `blocked`,
  `attention`); listing derives them from Store rows only and never needs `hc`.
- `project show --project <p> [--observe]` prints Project metadata, member
  Bots, `openAsks`, `openWakes`, per-Bot unread `bot_inbox` counts and knock
  status, `joinRecipe`, and (with `--observe`) live `hc` session states
  (`idle`, `working`, `done`, `blocked`, `error`, `unknown`, `not running`);
  of these, only an observed `blocked`/`error` terminal raises `Needs you`
  (`blocked`). The copied recipe exports the absolute workspace path and the
  resolved service and hc addresses for use in another shell.
- `project restart --project <p> --bot <bot> [--confirm]` stops that
  `(Project, Bot)` `hc` session cleanly (refusing while `working`) and resets
  its knock backoff so the next doorbell knock starts a fresh process.
- `project delete --project <p> [--confirm]` removes the Project, its Tasks,
  Records, `bot_inbox`, and `files/` directories (stopping active Workers/wakes
  on the next tick); requires `--confirm`.
- `project send` appends a Record to `project_records`:
  - `--as` defaults to `TEAROOM_ACTOR`, else `owner`.
  - `--to @<bot|owner>,...` resolves explicit `mentions` on write: each Bot
    target atomically inserts an unread item into `bot_inbox` and activates the
    service on demand; `owner` raises `Needs you` (`ask`) without waking Bots.
    In a **1-Bot Project**, owner messages without `--to` resolve to explicit
    `mentions: [<sole-bot-id>]` on write unless `--quiet` is passed. In a
    multi-Bot Project, omitting `--to` writes a quiet note (used for `## Plan`
    Records).
  - `--json` writes structured asks (`ask.options`) or standing wakes (`wake`,
    validated before write). Explicit `mentions` must name `owner` or IDs of
    current Project Bots. `--reply-to <seq> --cancel` cancels an open wake.
- `project read --project <p> [--after e<seq>] [--tail <n>]` prints JSONL
  Records purely without saving any cursor.
- `project inbox --project <p> [--bot <bot>] [--all]` is **strictly read-only**:
  prints unacknowledged `bot_inbox` items (defaulting `--bot` from
  `TEAROOM_ACTOR`, `--all` includes acknowledged items) ordered by `inbox_seq`
  with a concise `summary` and `ref_id`. For a message, `ref_id` is a Project
  Record sequence. For a wake, it is the registration sequence, and the
  occurrence is in `source_key`. Read Project Records for full context. For
  a Worker callback, use `worker show --worker <ref_id>` for the Task ID and
  result sequence, then read the Task Records for the report.
- `project inbox ack --project <p> [--bot <bot>] --up-to <inbox-seq>`
  explicitly marks `bot_inbox` rows with `inbox_seq <= <inbox-seq>` as
  acknowledged, resetting knock retry backoff without ever touching items that
  arrived after `<inbox-seq>`.

## Tasks

- `task create --project <p> --title <t> [--description <d>] [--tag <tag>...] [--assign <bot>...]`
  creates a Task in status `todo` with monotonic `#number`, normalized tags,
  assigned Bots (auto-assigning the creating Bot when `--assign` is omitted),
  and `tasks/<id>/files/`. Wakes nobody.
- `task update --task <t>` edits `--title`, `--description`, tags (`--add-tag`,
  `--remove-tag`), and assignees (`--assign`, `--unassign`).
- `task status --task <t> --set <status> --text <reason>` runs through the
  Store's Task transition guard, atomically updating `tasks.status`,
  `status_note`, and `waiting_wake_seq` and appending a `task_status` Record to
  `task_records`. A closed Task only moves back to `in_progress` (`reopened`,
  or `in_progress` with a reason); on an open Task `reopened` is a plain move
  to `in_progress`. Moving to `delivered` or `canceled` records stop intent on
  all active Workers on that Task, refuses new spawns, and closes its bound
  one-shot wake. Non-blank `--text` is required for `waiting`, `delivered`,
  `canceled`, and reopening a closed Task.
- `task list [--project <p>] [--status ...] [--tag ...] [--query <text>]`
  prints matching Tasks as JSONL, with `assignees`, live Worker summary, and
  `needs_you` reasons.
- `task show --task <t> [--observe]` prints Task metadata, `status`,
  `status_note`, `tags`, `assignees`, `openAsks`, `filesDir`, `workers[]`,
  `joinRecipe` (the same workspace exports as the Project recipe, then `tearoom
  task show --task '#<number>'`), and live `needs_you` reasons (`ask`, `blocked`,
  `attention` — the three sources defined in
  [product.md](../product.md#desktop-workspace)).
- `task note` appends a comment, structured ask (`--to @owner [--ask-option
  ...]`), or reply (`--reply-to <seq>`) Record to `task_records` (refused for
  `TEAROOM_WORKER` targeting any Task other than `TEAROOM_TASK`). Unless
  `--quiet` is passed, non-Worker notes notify every Bot in `task.assignees`
  plus explicit `--to @bot` targets (excluding `author`) on their direct session
  inbox and activate the local service on demand.
- `task read --task <t> [--after e<seq>] [--tail <n>]` prints JSONL Task
  Records purely without saving any cursor.
- `task delete --task <t> [--confirm]` deletes the Task, its `task_records`,
  Workers, and `tasks/<id>/files/`.

## Workers

- `worker spawn --task <t> (--agent <preset> | --command <prog> [--arg ...]) --prompt <text> [--cwd <dir>] [--idempotency-key <key>]`:
  - Validates the Task (refusing `delivered` or `canceled` Tasks) and command
    (`--agent` resolves a locally detected preset such as `claude`, `codex`,
    `pi`, `agy`; `--command` supplies full argv verbatim).
  - Records `caller` automatically from `(TEAROOM_PROJECT, TEAROOM_ACTOR)` when
    called by a Bot, or `owner` otherwise.
  - Atomically promotes a `todo` Task to `in_progress` (appending `task_status`),
    inserts the `workers` row + `worker_spawn` Record (returning the original
    `worker_id` on identical `--idempotency-key` retry), and starts the local
    service on demand.
  - Refused if called from inside a Worker process (`TEAROOM_WORKER` set).
- `worker report [--worker <w>] --text <text>` records the Worker's explicit
  result on its bound Task (defaulting `--worker` from `TEAROOM_WORKER`, signing
  as that Worker ID). Accepted only while `workers.state == 'running'`; refused
  once settled or outside the bound Task.
- `worker list` (JSONL) and `worker show --worker <w> [--observe]` (JSON)
  inspect Worker state, `result_seq`, optional `diagnostic_tail` (when settled
  without a report), `caller`, `cwd`, and observed `hc` terminal state.
- `worker stop --worker <w> [--reason <text>]` persists cancellation intent and
  stops a `pending`/`launching`/`running`/`unconfirmed` Worker.

## Service, `hc`, and `skill`

- `service start | status | stop` manages the single per-user workspace service.
- `service inbox [--project <p>]` prints unacknowledged `bot_inbox` summaries
  and per-session knock/backoff status as JSON.
- `service reset-knock --project <p> --bot <bot>` clears an exhausted knock
  budget (after fixing a broken Bot command or unblocking a terminal) and
  re-arms the service to knock immediately.
- `hc [args...]` passes through to embedded `herdr-core` (honoring
  `TEAROOM_HC_AUTOSTART=0` before exec; `tearoom hc update` disabled).
- `skill [--pi-extension]` prints the concise Bot/Worker CLI guide or the
  bundled Pi OSC 7501 extension.
