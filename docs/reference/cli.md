---
type: reference
title: CLI reference
description: Authoritative command contract for the tearoom CLI under the Format-6 Bot, Project, Task, and Worker model.
resource: src/cli.rs
tags: [reference, cli, contract]
timestamp: 2026-12-15
---

# CLI reference

The CLI is Tearoom's top-level automation interface and sole command contract.
Implementation and desktop cutover status are tracked
in [status.md](../architecture/status.md#format-6-cutover); executable proof
belongs in [evaluations.md](../evaluations.md).

Each CLI invocation targets one local workspace (`~/.tearoom`, overridable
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
tearoom bot thread create --bot <bot> [--title <title>]
tearoom bot thread list --bot <bot>
tearoom bot thread close --project <project> --confirm

tearoom project create --title <title> [--description <text>] [--bot <bot,...>]
tearoom project update --project <project> [--title <new-title>] [--description <text>] [--add-bot <bot,...>] [--remove-bot <bot,...>]
tearoom project list [--bot <bot>]
tearoom project show --project <project> [--observe]
tearoom project delete --project <project> [--confirm]
tearoom project restart --project <project> --bot <bot> [--confirm] [--new-session | --stop]
tearoom project new-session --project <project> --bot <bot> --confirm
tearoom project compact --project <project> --bot <bot> [--text <instructions>]
tearoom project send --project <project> [--text <text>] [--attachment <json>...] [--as <author>] [--to @<bot|owner>,...] [--quiet] [--follow-up] [--reply-to <seq> [--cancel]] [--idempotency-key <key>] [--ack-up-to <inbox-seq>]
tearoom project send --project <project> --json <json> [--as <author>] [--follow-up] [--idempotency-key <key>] [--ack-up-to <inbox-seq>]
tearoom project read --project <project> [--after e<seq>] [--tail <n>]
tearoom project inbox --project <project> [--bot <bot>] [--all]
tearoom project inbox ack --project <project> [--bot <bot>] --up-to <inbox-seq>
tearoom project queue <list|add|edit|remove|send-now|steer|interrupt-send|resume> [--project <project> | --id <id>] [...]

tearoom task create --project <project> --title <title> [--description <text>] [--workspace <dir>] [--tag <tag>...] [--assign <bot>...] [--handoff]
tearoom task update --task <task> [--title <new-title>] [--description <text>] [--workspace <dir>] [--add-tag <tag>...] [--remove-tag <tag>...] [--assign <bot>...] [--unassign <bot>...] [--handoff]
tearoom task status --task <task> --set <todo|in_progress|waiting|delivered|canceled|reopened> --text <reason> [--as <author>] [--idempotency-key <key>]
tearoom task list [--project <project>] [--status <todo|in_progress|waiting|delivered|canceled|needs_you>] [--tag <tag>...] [--query <text>]
tearoom task show --task <task> [--observe]
tearoom task delete --task <task> [--confirm]
tearoom task note --task <task> [--text <text>] [--attachment <json>...] [--as <author>] [--to @<bot|owner>...] [--ask-option <label>... | --ask-json <json>] [--ask-action skip] [--quiet] [--follow-up] [--reply-to <seq>] [--idempotency-key <key>] [--ack-up-to <inbox-seq> [--project <project>]]
tearoom task read --task <task> [--after e<seq>] [--tail <n>]
tearoom task queue <list|add|edit|remove|send-now|steer|interrupt-send|resume> [--task <task> | --id <id>] [...]
tearoom task inbox --task <task> [--bot <bot>] [--all]
tearoom task inbox ack --task <task> [--bot <bot>] --up-to <inbox-seq>
tearoom task restart --task <task> --bot <bot> [--confirm] [--new-session]
tearoom task new-session --task <task> --bot <bot> --confirm

tearoom worker spawn --task <task> (--agent <preset> [--model <model>] | --command <program> [--arg <arg>...]) --prompt <text> [--cwd <dir>] [--idempotency-key <key>]
tearoom worker policy [show]
tearoom worker policy request (--task <task> | --project <project>) [--allow <agent>...] [--deny <agent>...] [--default-agent <agent>] [--model <agent>=<model>...] [--reason <text>] [--as <author>] [--idempotency-key <key>]
tearoom worker policy set (--json <policy-json> | [--default-agent <agent>] [--priority <agent,...>] [--allow <agent>...] [--deny <agent>...] [--model <agent>=<model>...] [--allow-custom-command <true|false>] [--worktree-prompt <true|false>]) [--as owner]
tearoom worker report [--worker <worker>] --text <text> [--idempotency-key <key>]
tearoom worker list [--task <task>] [--state <pending|launching|running|done|empty|failed|canceled|lost|unconfirmed|active>]
tearoom worker show --worker <worker> [--observe]
tearoom worker read --worker <worker> [--lines <n>]
tearoom worker input --worker <worker> (--text <text> | --key <key>... | --interrupt) [--reason <text>] [--as <author>]
tearoom worker stop --worker <worker> [--reason <text>]

tearoom wake create --project <project> --text <text> (--at <rfc3339> | --in <secs> | --every <secs> [--at <rfc3339>] | --cron <expr> [--tz <iana>]) (--to @<bot>... | --worker-agent <preset> [--worker-model <model>] --worker-prompt <text> | --worker-command <program> [--worker-arg <arg>...] --worker-prompt <text>) [--worker-cwd <dir>] [--notify <always|on_failure|never>] [--task <task>] [--run <program> [--run-arg <arg>...] [--run-cwd <dir>] [--when <success|failure>] [--timeout-secs <n>]] [--once] [--until <rfc3339>] [--as <author>] [--idempotency-key <key>]
tearoom wake list [--project <project>] [--all]
tearoom wake show --project <project> --seq <seq>
tearoom wake pause --project <project> --seq <seq>
tearoom wake resume --project <project> --seq <seq>
tearoom wake trigger --project <project> --seq <seq>
tearoom wake cancel --project <project> --seq <seq>

tearoom agent probe (--command <program> [--arg <arg>...] | --bot <bot>) [--timeout-secs <n>] [--cwd <dir>]

tearoom mcp [--ui-file <path>]

tearoom server serve [--bind <ip:port>] [--advertise <origin>] [--ui-dir <path>] [--allow-public]
tearoom server pair [--label <name>] [--advertise <origin>] [--ttl <secs>]
tearoom server pair list [--json]
tearoom server pair revoke <device-id>

tearoom service start
tearoom service status
tearoom service stop
tearoom service restart
tearoom service restart-hc --confirm
tearoom service cleanup-orphan --address <hc-address>
tearoom service cleanup-finished
tearoom service inbox [--project <project> | --task <task>] [--bot <bot>]
tearoom service reset-knock (--project <project> | --task <task>) --bot <bot>

tearoom hc [args...]
tearoom skill [decisions|tasks|workers|wakes|ops] [--pi-extension | --opencode-plugin | --osc-adapter]
tearoom --skill [decisions|tasks|workers|wakes|ops] [--pi-extension | --opencode-plugin | --osc-adapter]
tearoom --version
```

For writes that accept `--as`, the CLI resolves the author from `--as`, then
`TEAROOM_ACTOR`, then the registered Bot home containing the current directory.
Otherwise it uses `owner`.

For `project send` in text mode and `task note`, supply text, attachments,
or both. Each `--attachment` takes a JSON [file reference](../../src/store/attachments.rs)
with `file`, `name`, `mime`, `size` and `sha256`. The file must already exist
in the target's `files/` directory. Passing a path does not upload it.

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
  NULL` and `side_bot_id IS NULL`) still lists the Bot or unresolved deliveries
  remain; requires `--confirm`, cascades its implicit direct Project and any
  side-session Projects (stopping live panels), and never alters historical
  Records on user Projects.
- `bot list` (JSONL) and `bot show --bot <bot>` (JSON) return `id`, `name`,
  `command`, `home`, `purpose` (first paragraph of `SOUL.md`), `directProjectId`,
  and `created`.
- `bot thread create --bot <bot> [--title <title>]` creates an isolated
  side-session Project (`side_bot_id`, hidden from `project list`) with the Bot
  as its sole immutable member, reusing `project_records`, `bot_inbox`, and
  per-Project `hc` panel isolation without affecting Model B Task routing (which
  stays pinned to the Bot's Main `direct_bot_id` Project).
- `bot thread list --bot <bot>` prints JSONL entries for the Bot's Main direct
  session (`kind: "main"`) followed by its side sessions (`kind: "side"`).
- `bot thread close --project <project> --confirm` stops that side session's
  `hc` terminal if live and deletes the side-session Project; refuses non-side
  Projects (including the Bot's Main direct chat).

## Projects

- `project create --title <t> [--description <text>] [--bot <bot,...>]` creates a top-level user
  Project with immutable `id`, monotonic `#number`, editable `title` and
  optional `description`, optional
  Bot roster (allowing pure Task Projects with zero explicit Bot members), and
  a [shared folder](storage-layout.md#file-contracts). If no workspace exists yet, this command initializes
  the Format-6 store first; no Bot setup is required. Creates no hidden Tasks
  and wakes nobody.
- `project update` edits `--title`, `--description`, and Bot membership (`--add-bot`,
  `--remove-bot`; changing Bot membership on a direct or side-session Project is
  refused, while renaming a side-session title is allowed).
- `project list [--bot <bot>]` prints JSONL user Projects (`direct_bot_id IS
  NULL` and `side_bot_id IS NULL`) with `id`, `number`, `title`, `bots`, open
  task counts, and `needs_you`
  counts. The reasons are the three defined in
  [product.md](../product.md#desktop-workspace) (`ask`, `blocked`,
  `attention`); listing derives them from Store rows only and never needs `hc`.
- `project show --project <p> [--observe]` prints Project metadata,
  `projectDir` (shared folder), `filesDir` (attachments), member
  Bots, `openAsks`, `openWakes`, per-Bot unread `bot_inbox` counts and knock
  status, `joinRecipe`, and (with `--observe`) live `hc` session states
  (`idle`, `working`, `done`, `blocked`, `error`, `unknown`, `not running`);
  of these, only an observed `blocked`/`error` terminal raises `Needs you`
  (`blocked`). The copied recipe exports the absolute workspace path and the
  resolved service and hc addresses for use in another shell.
- `project compact --project <p> --bot <bot> [--text <instructions>]` sends a
  raw `/compact` (plus optional single-line instructions) into a live,
  non-working, non-blocked Bot `hc` terminal for supported CLIs (`claude`, `pi`,
  `codex`, `dsh`, `agy`, `opencode`) without `caller` wrapping so `hc` never
  adds `<hc>` tags. Refuses unsupported CLIs, `working`/`blocked` terminals, and
  missing sessions.
- `project restart --project <p> --bot <bot> [--confirm] [--new-session | --stop]`
  stops that `(Project, Bot)` `hc` session cleanly and resets its knock backoff
  so the next doorbell knock starts a fresh process. It refuses a `working`
  session unless `--confirm` explicitly authorizes replacement.
  - `--new-session` (equivalent to `project new-session --project <p> --bot <b> --confirm`)
    requires `--confirm`, appends an owner-authored `session_reset` Record with
    `bot`, `text`, and `inbox_through`, acknowledges every inbox item that
    existed before the boundary, and clears knock retries in the same Store
    transaction. Records committed after that transaction remain unread.
  - `--stop` (cannot be combined with `--new-session`) pauses staged messages
    in `staged_messages` for that `(Project, Bot)` (and Task-scoped staged
    messages targeting that Bot when stopping its Direct Project), acknowledges
    all currently unread `bot_inbox` items so the service does not immediately
    relaunch the Bot, stops the `hc` panel, and resets knock state; returns JSON
    with `stopped: true`, `acknowledged`, and `panel`.
  With no running service, durable state still commits and a reachable panel is
  stopped directly; an absent hc core is a no-op rather than an autostart
  request. The command returns JSON for `--new-session` / `--stop` and human
  status lines for a plain restart.
- `project delete --project <p> [--confirm]` removes the Project, its Tasks,
  Records, staged messages, `bot_inbox`, the Project folder and managed Task
  folders. It requires `--confirm` and refuses deletion while a Task still
  has Workers awaiting launch, settlement or terminal cleanup.
- With `--ack-up-to <inbox-seq>`, a Bot acknowledges its inbox through that
  positive sequence after `project send` or `task note` writes the Record.
  The result includes `acknowledged`. A Task note resolves the inbox Project
  from `--project`, then `TEAROOM_PROJECT`, then the Bot's Direct Project.
  The write and acknowledgment are separate commits. Reuse the idempotency
  key if acknowledgment fails after the write.
- `project send` appends a Record to `project_records`:
  - `--to @<bot|owner>,...` resolves explicit `mentions` on write: each Bot
    target atomically inserts an unread item into `bot_inbox` and activates the
    service on demand. Addressing `owner` delivers an informational message
    without waking Bots.
    In a **1-Bot Project**, owner messages without `--to` resolve to explicit
    `mentions: [<sole-bot-id>]` on write unless `--quiet` is passed. In a
    multi-Bot Project, omitting `--to` writes a quiet note.
  - `--json` writes structured asks (`"mentions":["owner"],"ask":{}`, with
    optional `ask.options`) or standing wakes (`wake`, validated before write).
    Structured asks raise `Needs you`. Explicit `mentions` must name `owner` or IDs of
    current Project Bots. `--reply-to <seq> --cancel` cancels an open wake.
  - `--follow-up` marks delivery intent, not stored state: the Record and
    `bot_inbox` rows are written first, then each addressed Bot whose session
    is already `working` is nudged immediately with an explicit
    `[TEAROOM FOLLOW-UP]` prompt instead of waiting for the next doorbell.
    An idle Bot behaves like a plain send, and a refused nudge only leaves the
    message queued for the normal pump.
- `project read --project <p> [--after e<seq>] [--tail <n>]` prints JSONL
  Records purely without saving any cursor.
- `project inbox --project <p> [--bot <bot>] [--all]` is **strictly read-only**:
  prints unacknowledged `bot_inbox` items (defaulting `--bot` from
  `TEAROOM_ACTOR`, `--all` includes acknowledged items) ordered by `inbox_seq`
  with a concise `summary` and `ref_id`. A Project message references a
  Project Record sequence. A Task comment references `task:<task-id>:<seq>`
  and its source is in `task read`. A Wake references its registration
  sequence, with the occurrence in `source_key`. For a Worker callback, use
  `worker show --worker <ref_id>` for the Task ID and result sequence, then
  read the Task Records for the report.
- `project inbox ack --project <p> [--bot <bot>] --up-to <inbox-seq>`
  explicitly marks `bot_inbox` rows with `inbox_seq <= <inbox-seq>` as
  acknowledged, resetting knock retry backoff without ever touching items that
  arrived after `<inbox-seq>`.
- `project queue <list|add|edit|remove|send-now|steer|interrupt-send|resume>` manages staged
  messages (`staged_messages`) queued for a Project while a Bot is working:
  - `list --project <p>` prints queued items as JSONL.
  - `add --project <p> --text <text> [--to @<bot>,...] [--reply-to <seq>] [--attachment <json>...] [--as <author>]`
    stages a message without appending a Record yet; `InboxPump` auto-dequeues
    it once the target Bot becomes idle/ready.
  - `edit --id <id> [--text <text>] [--to @<bot>,...] [--reply-to <seq> | --clear-reply-to] [--attachment <json>... | --clear-attachments]`
    updates a staged item in place.
  - `remove --id <id>` deletes a staged item without posting it.
  - `send-now --id <id>` immediately commits the staged item as a Record +
    `bot_inbox` row and best-effort sends a `[TEAROOM FOLLOW-UP]` nudge.
  - `steer --project <p>` commits the whole queue in order, including paused
    items, and attempts a follow-up for each distinct target Bot.
  - `interrupt-send (--id <id> | --project <p>)` commits one item or the
    whole queue before attempting interruption. Check `interruptOutcomes`
    and `queuedForPump` for delivery.
  - `resume --project <p> [--bot <bot>]` unpauses items paused by
    `project restart --stop` and activates the service.

## Tasks

- `task create --project <p> --title <t> [--description <d>] [--tag <tag>...] [--assign <bot>...]`
  creates a Task in status `todo` with monotonic `#number`, normalized tags,
  explicitly assigned Bots, and `tasks/<id>/files/`. Add `--handoff` to
  exactly one `--assign <bot>` to queue a handoff into that Bot's Direct Project
  inbox (`bot_inbox`). A Task stays in To do until someone starts it.
- `task update --task <t>` edits `--title`, `--description`, `--workspace`
  (explicit directory path, or empty string `""` to reset to the automatic
  `<TEAROOM_HOME>/tasks/<id>` workspace), tags (`--add-tag`,
  `--remove-tag`), and assignees (`--assign`, `--unassign`).
  Use `--handoff` with exactly one `--assign <bot>` to queue a handoff into that
  assigned Bot's Direct Project inbox, including when it was already
  assigned. Plain `--assign` only records responsibility. A handoff to the
  current Bot records the claim without enqueueing a self-wake.
- `task status --task <t> --set <status> --text <reason>` runs through the
  Store's Task transition guard, atomically updating `tasks.status`,
  `status_note`, and `waiting_wake_seq` and appending a `task_status` Record to
  `task_records`. A closed Task only moves back to `in_progress` (`reopened`,
  or `in_progress` with a reason); on an open Task `reopened` is a plain move
  to `in_progress`. Moving to `delivered` or `canceled` records stop intent on
  all active Workers on that Task, refuses new spawns, and closes its bound
  one-shot wake without tearing down any Bot's shared Direct Chat terminal.
  Non-blank `--text` is required for `waiting`, `delivered`, `canceled`, and
  reopening a closed Task.
- `task list [--project <p>] [--status ...] [--tag ...] [--query <text>]`
  prints matching Tasks as JSONL, with `assignees`, live Worker summary, and
  `needs_you` reasons.
- `task show --task <t> [--observe]` prints Task metadata, `status`,
  `status_note`, `workspace`, `workspaceDir` (resolved custom path or
  `<TEAROOM_HOME>/tasks/<id>`), optional `workspaceBranch`, `tags`, `assignees`,
  `botSessions` (reflecting each assigned Bot's Direct Project warm session),
  `openAsks`, `projectDir` (owning Project folder), `filesDir` (Task files),
  `workers[]`, `joinRecipe` (the same workspace exports
  as the Project recipe, then `tearoom task show --task '#<number>'`), and live
  `needs_you` reasons (`ask`, `blocked`, `attention` — the three sources defined
  in [product.md](../product.md#desktop-workspace)).
- `task note` appends a comment, structured ask (`--to @owner [--ask-option
  ... | --ask-json <json>]`), or reply (`--reply-to <seq>`) Record to
  `task_records` (refused for
  `TEAROOM_WORKER` targeting any Task other than `TEAROOM_TASK`). Pass
  `--ask-action skip` (requires `--reply-to <seq>`, typically paired with
  `--quiet`) to record `"ask_action": "skip"` and close a Task Decision card
  using the same skip protocol as Direct Chat. Unless
  `--quiet` is passed, non-Worker notes notify every Bot in `task.assignees`
  plus explicit `--to @bot` targets (excluding `author`) in their Direct Project
  inbox (`bot_inbox`) and activate the local service on demand. `--follow-up`
  behaves the same as on `project send`: rows commit first, then notified Bots
  whose Direct Project warm session is already `working` are nudged immediately
  with a Task-aware follow-up prompt; everything else waits for the doorbell.
- `task read --task <t> [--after e<seq>] [--tail <n>]` prints JSONL Task
  Records purely without saving any cursor.
- `task queue <list|add|edit|remove|send-now|steer|interrupt-send|resume>` manages staged Task
  comments (`staged_messages`) with the same subcommands as `project queue`
  (`--task <task>` for `list`/`add`/`resume`, `--id <id>` for
  `edit`/`remove`/`send-now`).
- `task inbox --task <t> [--bot <bot>] [--all]`, `task inbox ack`,
  `task restart`, and `task new-session` remain available for inspecting or
  cleaning up legacy `task_bot_inbox` / `tr-t-*` state in existing databases;
  under Model B all new Task notifications route into each Bot's Direct Project
  `bot_inbox` (`project inbox` / `project inbox ack`).
- `task delete --task <t> [--confirm]` deletes the Task, its `task_records`,
  Workers, and `tasks/<id>/files/`.

## Workers

- `worker policy request` validates a proposed change against the current
  policy and posts a structured Ask to exactly one Task or Project. Posting
  the request leaves the policy unchanged.
- `worker policy [show]` prints the workspace Worker admission policy as JSON
  (`defaultAgent`, ordered `priority`, per-Agent `allowed`/`model`, `allowCustomCommand`,
  `worktreePrompt`), plus — whenever active usage or rate-limit cooldowns exist
  in `workspace_settings` (`worker_cooldowns`) — `cooldowns` (map of Agent ID
  to `{until, reason, workerId, detectedAt}`) and `recommendedAgent` (the first
  non-cooling enabled Agent in `priority` order); Bots
  query it before spawning to discover allowed Agents and avoid cooling ones. The default allows only
  `pi`, supplies no model override, rejects arbitrary custom commands, and
  leaves `worktreePrompt` off. When `worktreePrompt` is enabled, Bot doorbells
  inject guidance to create a Git worktree and bind it via
  `task update --workspace <worktree-path>`.
  `worker policy set --json ... --as owner` replaces the entire policy; partial
  flags (`--default-agent`, `--priority codex,pi`, repeatable `--allow`/`--deny`/`--model <agent>=<model>`
  with `<agent>=` to clear a model override, `--allow-custom-command`, and
  `--worktree-prompt`) patch the stored policy in place without replacing
  unspecified fields (`--json` cannot be combined with partial flags, and
  Workers are always refused). Priority includes disabled configured Agents, so
  re-enabling preserves their position; omitted configured Agents are appended.
  The first enabled Agent is the default; `--default-agent` moves an enabled
  Agent to the front. At least one Agent must remain enabled. Remaining enabled
  Agents are manual alternatives, not automatic retries. Legacy JSON without
  `priority` starts with its enabled default and then the other Agents in stable
  order. A replacement JSON without `priority`, including a write from an older
  client, resets the order using that migration. Settings writes the same Store value. Each Agent has `allowed` and `model`; a
  non-empty `model` is forced for Bot/Wake launches, while `null` forbids
  caller-supplied model overrides. `allowCustomCommand` controls unrecognized
  argv[0] programs. This is an anti-misselection guard, not a sandbox: a Bot
  that can run shell commands may still invoke an Agent directly.
- `worker spawn --task <t> [(--agent <preset> [--model <model>] | --command <prog> [--arg ...])] --prompt <text> [--cwd <dir>] [--idempotency-key <key>]`:
  - With no Agent/command, uses `defaultAgent` (normally `pi`). Bot and Wake
    commands are admitted against the same workspace policy at the Store
    boundary, including Wake runtime launches. Denied spawns append a
    `worker_policy_denied` Task Record with the requested basename and reason,
    without the prompt or environment. Owner-initiated manual spawns are the
    maintenance exception to Agent/custom-command denial; Wake commands are
    always checked.
    (`--agent` resolves a locally detected preset such as `claude`, `codex`,
    `pi`, `agy`, `opencode`, appending native model flags when `--model` is
    passed. The `pi` Worker preset adds the bundled lifecycle extension; Wake
    Workers use the same resolver. `--command` supplies full argv verbatim and
    substitutes `{prompt}` for non-OSC launch-with-prompt exit settlement).
  - A Bot's Worker completion returns to its invoking Project inbox (or the
    Bot's Direct Project `bot_inbox` when spawned from Direct Chat or bound to
    `caller_task_id`).
  - Atomically promotes a `todo` Task to `in_progress` (appending `task_status`),
    inserts the `workers` row + `worker_spawn` Record (returning the original
    `worker_id` on identical `--idempotency-key` retry), and starts the local
    service on demand.
  - Refused if called from inside a Worker process (`TEAROOM_WORKER` set).
- `worker report [--worker <w>] --text <text>` records the Worker's explicit
  result on its bound Task (defaulting `--worker` from `TEAROOM_WORKER`, signing
  as that Worker ID). The [Worker write rules](../architecture/workers.md#worker-prompt-envelope-and-write-rules)
  define when a report can land, including during inline command launch.
- `worker list` (JSONL) and `worker show --worker <w> [--observe]` (JSON)
  inspect Worker state, `result_seq`, optional `diagnostic_tail` (when settled
  without a report), `caller`, `cwd`, and observed `hc` terminal state.
- `worker stop --worker <w> [--reason <text>]` persists cancellation intent and
  stops a `pending`/`launching`/`running`/`unconfirmed` Worker. Repeated stops
  are idempotent: a Worker that already has the stop flag returns success and
  keeps the first reason/author without appending a second
  `worker_stop_requested` Record; a naturally settled Worker that was never
  stop-requested is still refused.

## Wakes

First-class command surface over Project Wake Records ([wakes.md](../architecture/wakes.md));
adds no entity and no side ledger:

- `wake create` validates and appends a `wake` Record to the target Project
  supporting `at`, `in`, `every`, or 5-field `cron` (+ IANA `tz`), optional
  `run` precheck (`--when`, `--timeout-secs`), optional `--task` wait binding,
  and either `--to @bot` session knocks or `--worker-*` isolated one-shot Worker
  execution (`--notify always|on_failure|never`).
- `wake list [--project <p>] [--all]` prints open unexpired Wakes across both
  user Projects and Bot direct Projects (when `--project` is omitted) as JSONL,
  omitting paused Wakes by default and including paused open Wakes with `--all`
  (closed/canceled Wakes are excluded), with `seq`, `schedule`, `nextRun`,
  `paused`, `to`/`worker`, `projectId`/`projectNumber`/`projectTitle`, and
  `lastOutcome`.
- `wake show` prints one Wake's full spec, next occurrence, and recent firing
  history.
- `wake pause`, `wake resume`, `wake trigger`, and `wake cancel` append the
  corresponding control Record (`reply_to: <seq>`) and activate the service on
  demand.

## Service, `agent`, `hc`, and `skill`

- `agent probe (--command <prog> [--arg ...] | --bot <bot>) [--timeout-secs <n>] [--cwd <dir>]`
  checks CLI readiness for Tearoom: commands containing `{prompt}` report
  Tier-2 `launch_with_prompt` Worker readiness without starting a terminal;
  otherwise it launches an isolated `hc` probe terminal (in `--cwd`, the
  resolved Bot home, the current non-root working directory, or the workspace
  root / `$HOME` when started from `/`; default timeout `10s`), reads the last
  lines of terminal output via `terminal.read` before killing it once it exits
  or reports an OSC 7501 state (`idle`, `done`, `blocked`, `error`), and outputs
  JSON with `cwd`, `osc7501`, `observedState`, `exited`/`exitCode`, trimmed
  `output`, detected `hcTemplate` (`readyQuiet`), `botReady`, and
  `recommendation`
  ([agent-integration.md](agent-integration.md#onboarding-custom-models-and-unsupported-clis)).
- `service start | status | stop | restart` manages the single per-user
  workspace service, which runs as a detached OS background process outside
  `hc`. `status` reports `pid`, `desired_state` (`running` / `stopped`),
  `hc_recovery` (`healthy` / `recovering` / `reconciling` / `tripped` /
  `stopped`), a nested `service` view, `hc.reachable`, the resolved
  `hc.socket`, and any hc connection error without starting either runtime;
  `last_error` carries the registered workspace cleanup/pump/recovery error.
  `restart` performs stop cleanup, starts a detached service process, and
  re-registers the current workspace (resetting a tripped `hc` circuit breaker).
  Explicit `start` / `restart` / `restart-hc` may start the runtime even when
  `TEAROOM_HC_AUTOSTART=0`; ordinary write-triggered activation still honors
  that refusal.
- `service cleanup-orphan --address <hc-address>` rechecks that the live
  terminal is an orphan Worker in this workspace before terminating it.
- `service cleanup-finished` and **Clear finished** remove only finished
  records labeled for the current workspace. Missing workspace identity
  prevents cleanup. The displayed `hc` totals cover the entire daemon, so
  other finished records can remain after a successful cleanup.
- `service restart-hc --confirm` first stops the service and its
  Tearoom-owned workspace terminals, then asks the embedded core to restart
  through `server.restart`; if no holder can hand the core back, explicit
  recovery starts it again. It polls `server.status` until hc answers, retries
  unfinished workspace cleanup, starts and re-registers the service, and
  returns nested `service` and `hc` status. It never kills processes by name
  or scans for unrelated user terminals. Confirmation is required because
  terminal sessions can close during recovery.
- `service inbox [--project <p> | --task <t>] [--bot <b>]` prints
  unacknowledged `bot_inbox` and/or `task_bot_inbox` summaries and per-session
  knock/backoff status as JSON.
- `service reset-knock (--project <p> | --task <t>) --bot <bot>` clears an
  exhausted knock budget for a `(Project, Bot)` or `(Task, Bot)` session (after
  fixing a broken Bot command or unblocking a terminal) and re-arms the service
  to knock immediately.
- `hc [args...]` passes through to embedded `herdr-core` (honoring
  `TEAROOM_HC_AUTOSTART=0` before exec; `tearoom hc update` is disabled).
- `skill [decisions|tasks|workers|wakes|ops] [--pi-extension | --opencode-plugin | --osc-adapter]`
  (and top-level alias `--skill`) prints the concise Bot/Worker quick-reference
  and topic index by default, a focused workflow guide when given a topic, the
  bundled Pi or OpenCode OSC 7501 status plugin, or the minimal OSC 7501
  adapter spec for custom CLIs.
