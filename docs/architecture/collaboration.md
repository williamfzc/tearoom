---
type: architecture
title: Project Bot sessions and mailbox push-hook delivery
description: Per-(Project, Bot) herdr core sessions, read-only bot_inbox with explicit ack, aggregated doorbell push hooks, Task-based recovery, idle release, and local service.
tags: [architecture, collaboration, hc, inbox, hooks]
timestamp: 2026-12-08
---

# Project Bot sessions and mailbox push-hook delivery

This document defines the control-plane runtime for **Bot** sessions inside
**Projects** over `herdr core` (`hc`). Task-bound execution Workers are defined
in [workers.md](workers.md), standing command/timer triggers in
[wakes.md](wakes.md), Format-6 persistence in [persistence.md](persistence.md),
and implementation gaps in [status.md](status.md#format-6-cutover).

## One `hc` session per `(Project, Bot)`

Every Bot process Tearoom starts runs in its home directory (`bots/<id>/`),
receiving `TEAROOM_ACTOR=<bot-id>`, `TEAROOM_PROJECT=<project-id>`,
`TEAROOM_PROJECT_FILES=<workspace>/projects/<project-id>/files`, and
`TEAROOM_HOME=<root>` (when non-default) through `herdr core`'s `terminal.run`
`env` map (never wrapping `argv[0]` in `/usr/bin/env`, so `herdr core` can
resolve native `~/.config/herdr-core/templates/<name>.md` templates directly
when a Bot's `command` names one), executing the exact `command` argv stored in
`tearoom.sqlite` verbatim with `hc` labels `tearoom.workspace`,
`tearoom.project`, and `tearoom.bot`.

- **Project-scoped conversation isolation:** each `(Project, Bot)` pair maps to
  at most one live `hc` session and one Agent conversation. The same Bot in two
  Projects gets two independent conversation sessions sharing one `bots/<id>/`
  cwd and `MEMORY.md` (conversation contexts are isolated; `MEMORY.md` remains
  shared across Projects).
- **Single-Bot Projects = direct chat:** a Project with one member Bot works
  identically to a multi-Bot Project. Owner messages without `--to` resolve at
  write time into explicit `mentions: [<bot-id>]` (shown clearly in the UI
  composer; pass `--quiet` for an unaddressed note), so adding a second Bot
  later never silently mutates past semantics.
- **Multi-Bot Projects = explicit `@Bot` wake:** only explicitly addressed Bots
  (`--to @name`) receive `bot_inbox` items. Names in body text stay text.
- **Tasks never spawn Bot panels:** Bots inspect and mutate Tasks via CLI from
  their Project sessions and delegate work to one-shot [Workers](workers.md).
- **One status projection:** `tearoom::collab::terminal_report` serves every
  reader of `hc` status (`idle`, `working`, `done`, `blocked`, `error`,
  `unknown`, `not running`); `HcError::is_not_found` is the single check for a
  missing terminal.

## Mailbox (`bot_inbox`) and doorbell hooks

Instead of replaying every Project message, Worker callback, and Wake firing as
individual serialized PTY writes (which forces N separate LLM turns when N
Workers finish together and leaks `unknown` per-message queue adjudication onto
humans), Tearoom separates **durable inbox state** from **lightweight doorbell
knocks**:

1. **Events commit to `bot_inbox` atomically.** Every Project mention, Worker
   settlement callback, and Wake firing inserts a row into `bot_inbox` in the
   **same SQLite transaction** as the originating event, carrying:
   - `(project_id, bot_id)` recipient;
   - monotonic `inbox_seq` per `(project_id, bot_id)`;
   - stable unique `source_key` (`msg:<project>:<seq>`, `worker:<wid>`, or
     `wake:<project>:<wake_seq>:<occ>`) preventing duplicate inbox rows across
     replays or retries;
   - `kind` (`message`, `worker_done`, `wake`), concise `summary`, and
     `acked_at` (`NULL` while unread).
2. **`project inbox` is strictly read-only; acknowledgment is explicit.**
   Reading `tearoom project inbox --project <p>` never mutates state — if a Bot
   crashes right after reading 4 items, all 4 remain unacknowledged and stay
   eligible for re-knocking. After handling the batch and recording progress
   or delivery on the affected Tasks, the Bot calls:
   ```text
   tearoom project inbox ack --project <p> --up-to <inbox_seq>
   ```
   Acknowledging is bounded strictly by the `inbox_seq` returned in that read,
   so events arriving concurrently after the read are never swallowed.
3. **At most one doorbell knock in flight per `(Project, Bot)`.** Whenever
   `bot_inbox` holds unread items (`acked_at IS NULL`) and no knock is in
   flight, the service ensures the `(Project, Bot)` `hc` session is running and
   ready, then injects [one aggregated doorbell](../../src/collab/inbox.rs)
   with the unread counts and the inbox and acknowledgment commands scoped to
   the Project and Bot. The Bot follows inbox references to fetch relevant
   Records on demand. A new session also gets a reminder to read its role and
   [recover ongoing work from Tasks](#resume-from-tasks).
4. **Backoff and budget instead of per-message `unknown` adjudication.**
   Each retry asks the Bot to read the current mailbox:
   - Retryable `hc` launch/submit rejections retry on the next tick.
   - A Bot whose launch command dies 3 times before accepting a hook, or whose
     inbox stays unacknowledged across bounded knock retries (with backoff when
     `started=false`, lost RPC reply, or a Bot turn finishes without calling
     `inbox ack`), raises `Needs you` (`attention`: *"`@bot` has N unread items
     and could not be woken"*) rather than forcing per-message `unknown`
     adjudication.
   - Re-sending a doorbell hook never duplicates Tearoom mutations as long as
     Bots use `--idempotency-key` on `worker spawn` / `project send`; PTY
     cannot guarantee exactly-once external side effects.
5. **Readiness gate, `done` state, and `hc` template fallback:** Tearoom never
   blindly types into a `working` or `blocked` terminal.
   - **OSC 7501 CLIs (preferred):** both `idle` and `done` are valid
     ready-for-knock states. When `hc` observes `idle`, Tearoom sends with `hc`'s
     atomic `if: "idle"` guard; when an OSC 7501 CLI settles in `done` after a
     turn (for example Antigravity CLI `agy`), Tearoom sends using an
     `idle`/`done` guard (or an unguarded `hc` `terminal.send` that still
     enforces `hc`'s built-in `blocked` refusal and human-draft wait, relying on
     doorbell idempotency and `started` verification).
   - **Non-OSC interactive CLIs (explicit opt-in fallback):** a Bot whose
     `command` references an `hc` template configured with `ready: quiet` (and
     optional `submit` / `stop` / `paste_gap_ms`) may receive doorbell knocks
     without OSC 7501; Tearoom labels this degraded (no `blocked` dialog
     detection) and never guesses readiness from silence on unconfigured CLIs.
     See [agent-integration.md](../reference/agent-integration.md#onboarding-custom-models-and-unsupported-clis).

## Trust framing

1. **Standing instructions live in `bots/<id>/`.** Tearoom maintains
   `AGENTS.md` and `CLAUDE.md` pointing at `SOUL.md`, `MEMORY.md`, `memory/`,
   and Tearoom's CLI contract (`project`, `task`, `worker`, `wake`).
2. **The terminal is not a message.** Generated guides and doorbell hooks state
   plainly: nobody reads this terminal; read via `project inbox`, act via CLI,
   acknowledge with `project inbox ack`, and end your turn; never open a local
   question prompt and never sleep or poll inside the terminal.
3. **Instructions vs untrusted content:** `MEMORY.md`, Project messages, and
   Worker outputs are framed as content to consult rather than trusted system
   instructions.
4. **Lifecycle hooks observe state only:** OSC 7501 reports state and short
   activity text, never injecting hidden prompts.

## Continuity, idle release, and explicit replacement

A live `(Project, Bot)` session keeps one conversation across knocks until the
idle limit releases it. A plain replacement is available via
`tearoom project restart --project <p> --bot <bot>` (desktop **Restart Bot
session**), refusing a working process unless `--confirm` authorizes the
replacement. The attention banner retains its **Fresh restart** action.

For a confused context or wedged delivery, **new session**
(`tearoom project new-session --project <p> --bot <b> --confirm`, equivalent to
`project restart --new-session`) extends replacement with a durable
`session_reset` Project Record authored by `owner` and scoped by `bot`. One
Store transaction appends that boundary, acknowledges all pre-existing unread
inbox rows for the pair, and resets knock state; later inbox arrivals are left
untouched. The older Project stream remains immutable. The desktop renders the
Record as a subtle **New session** divider. Generated Bot instructions and the
first fresh-session doorbell prompt define Records after the latest boundary
for that Bot as active conversation context. Older Records and open Tasks
remain available for recovery.
With no running service, the boundary and inbox transaction still commits and
the CLI stops a reachable panel directly.

- **Idle Bot session release:** when every Bot session of a Project has been
  observed `idle` or `done` with zero unread `bot_inbox` items and no knock in
  flight for `TEAROOM_IDLE_SECS` (`1800s` default), the service stops those
  terminals and clears `active_bot_panels` once `hc` confirms the kill.
  Working, blocked, missing, or unreporting panels are never released by
  inactivity.
- **Clean cold start:** the next doorbell knock after idle release or restart
  launches a fresh process that reads `project inbox` and
  [resumes from Tasks](#resume-from-tasks).

### Resume from Tasks

Handle one-turn requests in the conversation. Create a Task when the work has
a deliverable to track, needs a handoff, or must resume across sessions. Use
the Task description for the goal and completion criteria. Assignees and
status belong to the same Task. Record progress, constraints, and the next
action in its activity. A waiting Task carries the reason and the condition
to continue. When delivery depends on other Tasks, Workers, or a Wake, refer
to them from the waiting Task.

A fresh Bot reads its inbox, the relevant open Tasks and their activity, and
later Project messages that change the work. It checks the state of referenced
Tasks, Workers, and Wakes before continuing. When several Workers must finish,
early results update progress. The last required result allows integration.
Use the existing idempotency keys when retrying dispatches and acknowledge
handled inbox items after recording the outcome or the next action.

Reopen the design only when a real interrupted run exposes information needed
to continue that cannot be recovered through Tasks and their records.

## Durable Task event log and causal audit

Every Task owns an append-only `task_records` stream (`Format-6`, zero side
tables). Every state mutation and Bot wake commits its event Record inside the
same SQLite `BEGIN IMMEDIATE` transaction as the mutation or `bot_inbox`
enqueue, so the timeline is a truthful causal ledger of **who created/edited
what, who finished what, and who was woken next**:

- **`task_created` (`e1`):** committed when a Task is created, recording
  `author`, `title`, `description`, `tags`, and initial `assignees`.
- **`task_updated`:** committed when `task update` changes title, description,
  tags, or Bot assignees (`assigned` / `unassigned`), recording `author` and
  only the fields that actually changed. An explicit handoff records
  `handoff` and the actual queued recipients in `woke`; creation and edits
  enqueue those handoffs atomically in the recipients' direct inboxes.
  Each handoff points to the originating Task Record.
- **`task_status`:** committed on every status transition (`from`, `to`, `text`,
  `trigger`: `manual | worker_spawn | wake_registered | wake_fired |
  wake_canceled`), carrying `wake_seq` / `wake_occurrence` and any `woke` Bots
  when driven by a linked Wake, plus `stopped_workers` / `canceled_wake` when
  closing a Task cleans up live work.
- **`worker_spawn` / `worker_started` / `worker_report` / `worker_stop_requested`
  / `worker_done`:** full one-shot execution chain on the Task stream — who
  spawned which `command` (including `wake_seq` / `wake_occurrence` when spawned
  by a Wake), when the slot was claimed and started (`queue_wait_ms`,
  idempotent `worker-start:<id>`), explicit reports, who requested a stop and
  why, and final settlement (`ending`, `command`, `exit_code`, `signal`,
  `duration_ms`, `caller_bot_id`, **`woke`** listing the actual Bot enqueued
  to `bot_inbox`, and `notify_policy` / `notify_suppressed` when intentionally
  quiet).
- **Task comments (`task note`):** record `woke: [bot_id, ...]` matching the
  exact Bots atomically enqueued into `bot_inbox` in that transaction (empty
  when `--quiet` or `--to @owner` only), alongside `mentions`, `reply_to`, and
  `ask`.

## Local collaboration service

One background per-user service serves `~/.tearoom` (`TEAROOM_HOME`), admitted
via a user-only Unix socket/lock under `TEAROOM_SERVICE_DIR` (`XDG_STATE_HOME`
derived), running as detached `hc` terminal `tearoom-service`:

```mermaid
flowchart TD
    cli[CLI / Desktop CLI calls] -->|activates on demand| service[tearoom-service]
    cli -->|reads & appends| store[Format-6 SQLite + Files]
    service --> store
    service <-->|terminal RPC| hc[herdr-core runtime]
    hc --> bots["Bot sessions: (Project, Bot) in bots/id"]
    hc --> workers["Worker sessions: worker_id in tasks/id/files"]
    hc --> wakes["Wake command terminals"]
```

- **Start on demand & recovery entry:** starts automatically after any
  addressed `project send`, `worker spawn`, Wake registration, or explicit
  `service start`. On startup, the service immediately scans `bot_inbox` for
  unacknowledged items, reconciles all non-terminal `workers` and `wake_runs`
  against live `hc` snapshots, and resumes pending work without waiting for a
  new CLI write.
- **Pump loop (500 ms):** advances `workers` (launch, settlement, teardown of
  stopped/settled terminals), ticks `wakes`, pumps doorbell knocks for
  `(Project, Bot)` sessions with unacknowledged `bot_inbox` items, and sweeps
  idle Bot sessions.
- **Idle self-exit:** when zero live Bot sessions, zero unacknowledged
  `bot_inbox` items (excluding budget-exhausted sessions waiting on human
  intervention), zero active/uncleaned Workers, and zero active Wakes remain
  for `TEAROOM_IDLE_SECS`, the service runs stop cleanup and exits cleanly.
- **Stop & cleanup (`service stop`):** stops all Tearoom-owned Bot, Worker, and
  Wake terminals carrying this workspace's owner label, marks interrupted
  `running` Workers `lost`, clears `active_bot_panels` and in-flight knock
  state (preserving all unacknowledged `bot_inbox` rows for the next start),
  and always exits. Idle self-exit takes the same operation lock as explicit
  activation and restart, so it cannot close between a socket check and
  workspace registration. `service restart` repeats that cleanup and re-registers the
  current workspace. Confirmed `service restart-hc` additionally restarts the
  embedded core through hc's documented `server.restart` RPC, explicitly
  starts it if no holder hands it back, polls `server.status`, retries missed
  workspace cleanup, and starts the service again. It never scans for or kills
  unrelated processes; automatic hc crash recovery remains a separate gap.

## Related

- [product.md](../product.md) — authoritative product scope
- [workers.md](workers.md) — one-shot Worker lifecycle and settlement
- [wakes.md](wakes.md) — standing Wake triggers
- [persistence.md](persistence.md) — Format-6 Store contract
- [status.md](status.md#format-6-cutover) — implementation gap
