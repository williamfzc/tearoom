---
type: architecture
title: Project Bot sessions and mailbox push-hook delivery
description: Project Bot sessions, isolated Task side-threads, read-only mailboxes with explicit ack, aggregated doorbell push hooks, Task-based recovery, idle release, and local service.
tags: [architecture, collaboration, hc, inbox, hooks]
timestamp: 2026-12-10
---

# Bot sessions, Task side-threads, and mailbox push-hook delivery

This document defines the control-plane runtime for **Bot** sessions inside
**Projects** and **Tasks** over `herdr core` (`hc`). Task-bound execution Workers are defined
in [workers.md](workers.md), standing command/timer triggers in
[wakes.md](wakes.md), Format-6 persistence in [persistence.md](persistence.md),
and implementation gaps in [status.md](status.md#format-6-cutover).

## One `hc` session per `(Project, Bot)` or `(Task, Bot)`

Every Bot process Tearoom starts runs in its home directory (`bots/<id>/`),
sharing `SOUL.md`, `MEMORY.md`, and `memory/` while receiving its scoped
environment through `herdr core`'s `terminal.run` `env` map (never wrapping
`argv[0]` in `/usr/bin/env`, so `herdr core` can resolve native
`~/.config/herdr-core/templates/<name>.md` templates directly when a Bot's
`command` names one), executing the exact `command` argv stored in
`tearoom.sqlite` verbatim:

- **Direct Chat & Project sessions `(project, project_id, bot_id)`:** each Bot
  runs one continuous `hc` conversation session on its implicit `direct_project`
  (and legacy multi-Bot roster Projects keep one isolated session per
  `(Project, Bot)` pair), with `TEAROOM_ACTOR=<bot-id>`,
  `TEAROOM_PROJECT=<project-id>`,
  `TEAROOM_PROJECT_FILES=<workspace>/projects/<project-id>/files`, optional
  `TEAROOM_HOME=<root>`, and `hc` labels `tearoom.workspace`, `tearoom.project`,
  and `tearoom.bot`.
- **Isolated Task side-threads `(task, task_id, bot_id)`:** Task conversations
  never pollute Direct Chat or sibling Tasks. Task comments (`task note`), Task
  assignment handoffs (`--handoff`), decoupled Task-bound Wake firings, and
  settlement callbacks from Workers spawned inside a Task side-thread
  (`caller_task_id`, auto-bound when `TEAROOM_TASK` + `TEAROOM_ACTOR` are set)
  all route into that Bot's Task-scoped mailbox (`task_bot_inbox`) and wake a
  deterministic per-`(Task, Bot)` `hc` terminal (`tr-t-…`) launched in
  `bots/<id>/` with `TEAROOM_ACTOR=<bot-id>`, `TEAROOM_TASK=<task-id>`,
  `TEAROOM_TASK_FILES=<workspace>/tasks/<task-id>/files`,
  `TEAROOM_PROJECT=<project-id>`, and `hc` labels `tearoom.workspace`,
  `tearoom.task`, and `tearoom.bot`.
- **Single-Bot Projects = direct chat:** a Project with one member Bot works
  identically to a multi-Bot Project. Owner messages without `--to` resolve at
  write time into explicit `mentions: [<bot-id>]` (shown clearly in the UI
  composer; pass `--quiet` for an unaddressed note), so adding a second Bot
  later never silently mutates past semantics.
- **Multi-Bot Projects = explicit `@Bot` wake:** only explicitly addressed Bots
  (`--to @name`) receive `bot_inbox` items. Names in body text stay text.
- **One status projection:** `tearoom::collab::terminal_report` serves every
  reader of `hc` status (`idle`, `working`, `done`, `blocked`, `error`,
  `unknown`, `not running`); `HcError::is_not_found` is the single check for a
  missing terminal.

## Mailboxes (`bot_inbox` / `task_bot_inbox`) and doorbell hooks

Instead of replaying every message, Worker callback, and Wake firing as
individual serialized PTY writes (which forces N separate LLM turns when N
Workers finish together and leaks `unknown` per-message queue adjudication onto
humans), Tearoom separates **durable inbox state** from **lightweight doorbell
knocks**:

1. **Events commit to `bot_inbox` or `task_bot_inbox` atomically.** Every
   Project mention, Task comment/handoff, Worker settlement callback, and Wake
   firing inserts a row into the scoped mailbox in the **same SQLite
   transaction** as the originating event, carrying:
   - `(project_id, bot_id)` for Direct Chat / Project sessions or
     `(task_id, bot_id)` for Task side-threads;
   - monotonic `inbox_seq` per recipient pair;
   - stable unique `source_key` (`msg:<project>:<seq>`, `task_note:<task>:<seq>`,
     `task_assignment:<task>:<seq>`, `worker:<wid>`, or
     `wake:<project>:<wake_seq>:<occ>`) preventing duplicate inbox rows across
     replays or retries;
   - `kind` (`message`, `worker_done`, `wake`), concise `summary`, and
     `acked_at` (`NULL` while unread).
2. **`project inbox` and `task inbox` are strictly read-only; acknowledgment is
   explicit.** Reading never mutates state — if a Bot crashes right after
   reading 4 items, all 4 remain unacknowledged and stay eligible for
   re-knocking. After handling the batch and recording progress or delivery on
   the affected Tasks, the Bot calls:
   ```text
   tearoom project inbox ack --project <p> --up-to <inbox_seq>
   tearoom task inbox ack --task <t> --bot <b> --up-to <inbox_seq>
   ```
   Acknowledging is bounded strictly by the `inbox_seq` returned in that read,
   so events arriving concurrently after the read are never swallowed.
3. **At most one doorbell knock in flight per session.** Whenever `bot_inbox`
   or `task_bot_inbox` holds unread items (`acked_at IS NULL`) and no knock is
   in flight, the service ensures the matching `(Project, Bot)` or `(Task, Bot)`
   `hc` session is running and ready, then injects
   [one aggregated doorbell](../../src/collab/doorbell.rs) with the unread
   counts and the scoped inbox and acknowledgment commands. A Task side-thread
   doorbell names `#<number>`, directs the Bot to `task inbox`, `task read`,
   `task note`, and `task inbox ack`, and instructs it never to mix in unrelated
   Tasks or Direct Chat. A new session also gets a reminder to read its role and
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
6. **Immediate follow-up (`--follow-up`) is delivery intent, not stored
   state.** `project send --follow-up` and `task note --follow-up` commit the
   Record and mailbox rows exactly like a queued message; only then does the
   CLI best-effort nudge each addressed Bot whose session is already `working`,
   with an explicit `[TEAROOM FOLLOW-UP]` prompt guarded by `if: "working"`
   ([follow_up.rs](../../src/collab/follow_up.rs)). The prompt points at the
   same inbox, so the Bot still reads and acknowledges the durable item; a
   refusal (the terminal settled first) is a no-op and the normal doorbell
   delivers the message on the next tick. An idle Bot behaves like a plain
   send. The desktop Composer maps Enter and Cmd/Ctrl+Enter to queue versus
   follow-up while a Bot works.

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

## Continuity, idle release, Task-close teardown, and explicit replacement

A live `(Project, Bot)` or `(Task, Bot)` session keeps one conversation across
knocks until its idle limit or Task closure releases it. Plain replacement is
available via `tearoom project restart --project <p> --bot <bot>` and
`tearoom task restart --task <t> --bot <bot>`, refusing a working process
unless `--confirm` authorizes the replacement. The desktop surfaces recovery
only where it is needed: **Fresh restart** / **Retry delivery** on the
attention banner and **Restart** on a blocked Task Bot side-thread.

For a confused context or wedged delivery, **new session**
(`tearoom project new-session --project <p> --bot <b> --confirm` or
`tearoom task new-session --task <t> --bot <b> --confirm`, equivalent to
`restart --new-session`) extends replacement with a durable `session_reset`
Record authored by `owner` and scoped by `bot` on the Project or Task stream.
One Store transaction appends that boundary, acknowledges all pre-existing
unread inbox rows for that pair, and resets knock state; later inbox arrivals
are left untouched. Older Records remain immutable, and the desktop renders the
Record as a subtle **New session** / **New task session** divider. Generated
Bot instructions and the first fresh-session doorbell prompt define Records
after the latest boundary for that Bot as active conversation context.
With no running service, the boundary and inbox transaction still commits and
the CLI stops a reachable panel directly.

- **Idle Bot session release:**
  - **Direct Chat / Project sessions:** when every Bot session of a Project has
    been observed `idle` or `done` with zero unread `bot_inbox` items and no
    knock in flight for `TEAROOM_IDLE_SECS` (`1800s` default), the service
    stops those terminals and clears `active_bot_panels` once `hc` confirms the
    kill.
  - **Task side-thread sessions:** each `(Task, Bot)` terminal tracks its own
    idle clock independently and releases after `TEAROOM_TASK_IDLE_SECS`
    (`600s` default, 10 minutes) once observed `idle` or `done` with zero
    unread `task_bot_inbox` items and no knock in flight, clearing
    `active_task_bot_panels` without affecting sibling Tasks or Direct Chat.
  - Working, blocked, missing, or unreporting panels are never released by
    inactivity.
- **Immediate teardown on Task close:** moving a Task to `delivered` or
  `canceled` atomically acknowledges remaining unread `task_bot_inbox` rows and
  clears knock state in `transition_task_tx`, and the next pump tick immediately
  stops every live `(task_id, bot_id)` `hc` terminal for that Task while leaving
  all other Tasks and Direct Chat untouched.
- **Clean cold start:** the next doorbell knock after idle release or restart
  launches a fresh process that reads its scoped inbox (`project inbox` or
  `task inbox`) and [resumes from Tasks](#resume-from-tasks).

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
  enqueue those handoffs atomically in the recipients' Task side-thread
  inboxes (`task_bot_inbox`). Each handoff points to the originating Task
  Record.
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
  exact Bots atomically enqueued into `task_bot_inbox` in that transaction
  (empty when `--quiet` or `--to @owner` only), alongside `mentions`,
  `reply_to`, and `ask`.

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
    hc --> bots["Bot sessions: (Project, Bot) & (Task, Bot) in bots/id"]
    hc --> workers["Worker sessions: worker_id in tasks/id/files"]
    hc --> wakes["Wake command terminals"]
```

- **Start on demand & recovery entry:** starts automatically after any
  addressed `project send`, `task note`, `task create/update --handoff`,
  `worker spawn`, Wake registration, or explicit `service start`. On startup,
  the service immediately scans `bot_inbox` and `task_bot_inbox` for
  unacknowledged items, reconciles all non-terminal `workers` and `wake_runs`
  against live `hc` snapshots, and resumes pending work without waiting for a
  new CLI write.
- **Pump loop (500 ms):** advances `workers` (launch, settlement, teardown of
  stopped/settled terminals), ticks `wakes`, pumps doorbell knocks for
  `(Project, Bot)` and `(Task, Bot)` sessions with unacknowledged mail, tears
  down closed-Task side-threads, and sweeps idle Bot sessions.
- **Idle self-exit:** when zero live Bot sessions, zero unacknowledged
  `bot_inbox` / `task_bot_inbox` items (excluding budget-exhausted sessions
  waiting on human intervention), zero active/uncleaned Workers, and zero
  active Wakes remain for `TEAROOM_IDLE_SECS`, the service runs stop cleanup
  and exits cleanly.
- **Stop & cleanup (`service stop`):** stops all Tearoom-owned Bot, Worker, and
  Wake terminals carrying this workspace's owner label, marks interrupted
  `running` Workers `lost`, clears `active_bot_panels`,
  `active_task_bot_panels`, and in-flight knock state (preserving all
  unacknowledged inbox rows for the next start), and always exits. Idle self-exit takes the same operation lock as explicit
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
