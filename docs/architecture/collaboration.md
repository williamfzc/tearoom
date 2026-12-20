---
type: architecture
title: Project Bot sessions and unified mailbox push-hook delivery
description: Model B unified Bot warm sessions (Direct Project session + parallel Workers), read-only mailboxes with explicit ack, aggregated doorbell push hooks, Task-based recovery, idle release, and local service.
tags: [architecture, collaboration, hc, inbox, hooks]
timestamp: 2026-12-18
---

# Bot sessions and unified mailbox push-hook delivery

This document defines the control-plane runtime for **Bot** sessions inside
**Projects** and **Tasks** over `herdr core` (`hc`). Task-bound execution Workers are defined
in [workers.md](workers.md), standing command/timer triggers in
[wakes.md](wakes.md), Format-6 persistence in [persistence.md](persistence.md),
and implementation gaps in [status.md](status.md#format-6-cutover).

## One warm `hc` session per Bot (Model B)

Every Bot process Tearoom starts runs in its home directory (`bots/<id>/`),
sharing `SOUL.md`, `MEMORY.md`, and `memory/` while receiving its scoped
environment through `herdr core`'s `terminal.run` `env` map (never wrapping
`argv[0]` in `/usr/bin/env`, so `herdr core` can resolve native
`~/.config/herdr-core/templates/<name>.md` templates directly when a Bot's
`command` names one), executing the exact `command` argv stored in
`tearoom.sqlite` verbatim:

- **Unified Direct Chat warm session `(project, direct_project_id, bot_id)`:**
  each Bot runs one continuous warm `hc` session on its implicit
  `direct_project` (and legacy multi-Bot roster Projects keep one session per
  `(Project, Bot)` pair), with `TEAROOM_ACTOR=<bot-id>`,
  `TEAROOM_PROJECT=<project-id>`,
  [Project folder variables](../reference/storage-layout.md#file-contracts), optional
  `TEAROOM_HOME=<root>`, and `hc` labels `tearoom.workspace`, `tearoom.project`,
  and `tearoom.bot`.
- **Task events route into the Bot's Direct Project mailbox (no `tr-t-*` cold
  side-threads):** Task comments (`task note`), Task assignment handoffs
  (`--handoff`), decoupled Task-bound Wake firings, and Worker settlement
  callbacks (`caller_task_id` or `caller_project_id`) all commit atomically into
  the target Bot's Direct Project `bot_inbox` with Task-preserving `source_key`,
  `ref_id`, and `summary` (`task_note:<task>:<seq>`,
  `task_assignment:<task>:<seq>`, `worker:<wid>`, `Task #<N>: ...`). Tearoom
  never launches separate `tr-t-*` side-thread terminals; heavier coding or
  research work runs in parallel one-shot **Workers** (`tr-w-*`) in the Task's
  `workspace`. Legacy `task_bot_inbox` / `task_bot_knocks` /
  `active_task_bot_panels` tables remain untouched in SQLite for backward
  compatibility with existing databases.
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

## Mailbox (`bot_inbox`) and doorbell hooks

Instead of replaying every message, Worker callback, and Wake firing as
individual serialized PTY writes (which forces N separate LLM turns when N
Workers finish together and leaks `unknown` per-message queue adjudication onto
humans), Tearoom separates **durable inbox state** from **lightweight doorbell
knocks**:

1. **Events commit to `bot_inbox` atomically.** Every Project mention, Task
   comment/handoff, Worker settlement callback, and Wake firing inserts a row
   into the recipient Bot's Direct Project (or invoking Project) `bot_inbox` in
   the **same SQLite transaction** as the originating event, carrying:
   - `(project_id, bot_id)` where `project_id` is the Bot's implicit
     `direct_project` for Direct Chat and all Task-originated notifications;
   - monotonic `inbox_seq` per recipient pair;
   - stable unique `source_key` (`msg:<project>:<seq>`, `task_note:<task>:<seq>`,
     `task_assignment:<task>:<seq>`, `worker:<wid>`, or
     `wake:<project>:<wake_seq>:<occ>`) preventing duplicate inbox rows across
     replays or retries without colliding with Direct Chat messages;
   - `kind` (`message`, `worker_done`, `worker_blocked`, `wake`), `ref_id`
     (`<seq>`, `task:<task>:<seq>`, or `<wid>`), concise `summary` (prefixed
     with `Task #<N>` for Task events), and `acked_at` (`NULL` while unread).
2. **`project inbox` is strictly read-only; acknowledgment is explicit.**
   Reading never mutates state — if a Bot crashes right after reading 4 items,
   all 4 remain unacknowledged and stay eligible for re-knocking. After handling
   the batch and recording progress or delivery on the affected Tasks, the Bot
   calls:
   ```text
   tearoom project inbox ack --project <p> --up-to <inbox_seq>
   ```
   Acknowledging is bounded strictly by the `inbox_seq` returned in that read,
   so events arriving concurrently after the read are never swallowed.
3. **At most one doorbell knock in flight per session.** Whenever `bot_inbox`
   holds unread items (`acked_at IS NULL`) and no knock is in flight, the
   service ensures the matching `(Project, Bot)` `hc` session is running and
   ready, then injects [one aggregated doorbell](../../src/collab/doorbell.rs)
   with the unread counts and the inbox and acknowledgment commands. The
   doorbell carries per-knock facts only: up to three unread items inline
   (when nothing is truncated the Bot handles them without `project inbox`
   and acknowledges with `--ack-up-to` on its reply), plus short notes for
   blocked Workers and Task handoffs. Steady-state rules (reply on the Task via
   `task note`, record rework on the existing Task, delegate heavy work, check
   Worker policy) live once in the generated Bot guide (`AGENTS.md` /
   `CLAUDE.md`), so a warm session does not accumulate one copy per knock. The
   optional Worktree preference rides only on session start and Task handoffs.
   A new session also gets a reminder to read its role and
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
   Record and `bot_inbox` rows exactly like a queued message; only then does the
   CLI best-effort nudge each addressed Bot whose Direct Project (or invoking
   Project) warm session is already `working`, with an explicit
   `[TEAROOM FOLLOW-UP]` prompt guarded by `if: "working"`
   ([follow_up.rs](../../src/collab/follow_up.rs)). For `task note --follow-up`,
   the prompt points at the Bot's Direct Project `project inbox` and instructs
   it to reply on `Task #<N>` via `task note --task <id>`. A refusal (the
   terminal settled first) is a no-op and the normal doorbell delivers the
   message on the next tick. An idle Bot behaves like a plain send. The desktop
   Composer maps Enter and Cmd/Ctrl+Enter to queue versus follow-up while a Bot
   works.
7. **Staged message queue (`staged_messages`) and `project restart --stop`:**
   messages queued while a Bot is working (`project queue add` / `task queue add`
   or Enter in the desktop Composer) persist in `staged_messages` (`paused = 0`,
   ordered by `position`) without yet appending to `project_records` or
   `task_records`. On each tick, when a Bot's mailbox has `unread == 0`,
   `!in_flight`, empty `attention`, and `status in {Idle, Done, Missing}`,
   `InboxPump::inspect` atomically pops the next unpaused staged message for
   that Bot (`pop_next_staged_for_bot`), commits its Record + `bot_inbox` rows,
   and knocks immediately. `queue send-now` commits a staged item immediately
   and best-effort sends a `[TEAROOM FOLLOW-UP]` nudge. Stopping a running Bot
   via `project restart --stop` pauses its staged queue items (including
   Task-scoped items targeting that Bot when stopping its Direct Project),
   acknowledges all currently unread `bot_inbox` rows so the service does not
   immediately relaunch the Bot, stops the `hc` panel, and resets knock state;
   `queue resume` clears the pause flag so auto-dequeue resumes. Removing a
   Bot from a Project pauses that Bot's staged messages in the Project.
   Resuming requires restoring membership or editing the targets.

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

## Continuity, idle release, Task close, and explicit replacement

A live `(Project, Bot)` warm session keeps one continuous conversation across
Direct Chat and Task knocks until its idle limit releases it. Plain replacement
is available via `tearoom project restart --project <p> --bot <bot>`, refusing a
working process unless `--confirm` authorizes the replacement. On Task views,
clicking a Bot session row opens that Bot's Direct session terminal cleanly
without exposing per-Task restart controls that could unexpectedly tear down the
shared Direct session.

For a confused context or wedged delivery, **new session**
(`tearoom project new-session --project <p> --bot <b> --confirm`, equivalent to
`restart --new-session`) extends replacement with a durable `session_reset`
Record authored by `owner` and scoped by `bot` on the Project stream. One Store
transaction appends that boundary, acknowledges all pre-existing unread inbox
rows for that pair, and resets knock state; later inbox arrivals are left
untouched. Older Records remain immutable, and the desktop renders the Record as
a subtle **New session** divider. Generated Bot instructions and the first
fresh-session doorbell prompt define Records after the latest boundary for that
Bot as active conversation context. With no running service, the boundary and
inbox transaction still commits and the CLI stops a reachable panel directly.

- **Idle Bot session release:** when every Bot session of a Project (including a
  Bot's Direct Project) has been observed `idle` or `done` with zero unread
  `bot_inbox` items and no knock in flight for `TEAROOM_IDLE_SECS` (`1800s`
  default), the service stops those terminals and clears `active_bot_panels`
  once `hc` confirms the kill. Working, blocked, missing, or unreporting panels
  are never released by inactivity.
- **Task close (`delivered` / `canceled`):** moving a Task to a closed state
  stops its active Workers and ends its bound one-shot Wake without tearing down
  any Bot's shared Direct Chat terminal.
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
  enqueue those handoffs atomically in each recipient Bot's Direct Project
  mailbox (`bot_inbox`). Each handoff points to the originating Task Record.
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
  exact Bots atomically enqueued into their Direct Project `bot_inbox` in that
  transaction (empty when `--quiet` or `--to @owner` only), alongside
  `mentions`, `reply_to`, and `ask`.

## Local collaboration service

One background per-user service serves `~/.tearoom` (`TEAROOM_HOME`), admitted
via a user-only Unix socket/lock under `TEAROOM_SERVICE_DIR` (`XDG_STATE_HOME`
derived), running as a detached OS background process (`tearoom __service`):

```mermaid
flowchart TD
    cli[CLI / Desktop CLI calls] -->|activates on demand| service[tearoom-service]
    cli -->|reads & appends| store[Format-6 SQLite + Files]
    service --> store
    service <-->|terminal RPC| hc[herdr-core runtime]
    hc --> bots["Bot warm sessions: (Project, Bot) in bots/id"]
    hc --> workers["Worker sessions: worker_id in tasks/id/files"]
    hc --> wakes["Wake command terminals"]
```

- **Start on demand & recovery entry:** starts automatically after any
  addressed `project send`, `task note`, `task create/update --handoff`,
  `worker spawn`, Wake registration, or explicit `service start`. On startup,
  the service immediately scans `bot_inbox` for unacknowledged items, reconciles
  all non-terminal `workers` and `wake_runs` against live `hc` snapshots, and
  resumes pending work without waiting for a new CLI write.
- **Pump loop (500 ms):** advances `workers` (launch, settlement, teardown of
  stopped/settled terminals), ticks `wakes`, pumps doorbell knocks for
  `(Project, Bot)` sessions with unacknowledged mail, and sweeps idle Bot
  sessions.
- **macOS idle-sleep prevention:** while active Workers, running Wake commands
  (`WakeScheduler::has_running`), or unacknowledged non-attention Bot mailbox
  items exist, `tearoom __service` holds a process-bound `IOKit`
  `PreventUserIdleSystemSleep` assertion (`src/cli/service_keep_awake.rs`),
  releasing it when work goes quiet, during `hc` recovery pauses/trips, on
  `service stop`, or automatically when the service process exits. Resting
  warm Bot panels and quiet future cron schedules do not hold the assertion.
- **Idle & stale-workspace self-exit:** when zero live Bot sessions, zero unacknowledged
  `bot_inbox` items (excluding budget-exhausted sessions waiting on human
  intervention), zero active/uncleaned Workers, and zero active Wakes remain for
  `TEAROOM_IDLE_SECS` — or when the registered workspace is removed or replaced
  on disk (directory/database inode mismatch) — the service persists
  `desired_state = stopped`, runs stop cleanup, and exits cleanly. A `register`
  request that encounters an already stale workspace likewise clears it before
  registering the new workspace.
- **Stop & cleanup (`service stop`):** persists `desired_state = stopped`, stops
  all Tearoom-owned Bot, Worker, and Wake terminals carrying this workspace's
  owner label, marks interrupted `running` Workers `lost`, clears
  `active_bot_panels`, `active_task_bot_panels`, and in-flight knock state
  (preserving all unacknowledged inbox rows for the next start), and always
  exits. Idle self-exit takes the same operation lock as explicit activation
  and restart, so it cannot close between a socket check and workspace
  registration. `service restart` repeats that cleanup and re-registers the
  current workspace. Confirmed `service restart-hc` additionally restarts the
  embedded core through hc's documented `server.restart` RPC, explicitly
  starts it if no holder hands it back, polls `server.status`, retries missed
  workspace cleanup, and starts the service again. It never scans for or kills
  unrelated processes.

### Automatic `hc` crash recovery

Automatic recovery stays strictly one-way (`OS -> server serve -> service -> hc`)
so an `hc` crash cannot kill its own supervisor:

- **Service outside `hc` PTY:** `tearoom __service` runs as a detached OS
  background process (`setsid`, null stdio, parent env inherited with
  per-session `TEAROOM_*` / `HC_TERMINAL_ID` vars scrubbed) guarded by the
  per-user socket/lock under `TEAROOM_SERVICE_DIR`, dropping any dependency on a
  parent service terminal identity (`caller`). Terminal ownership and cleanup
  continue to authorize strictly by the exact `tearoom.workspace` owner label.
  When `tearoom server serve` supervises the service, its `auto_resume` path
  adopts an already-running compatible service rather than racing a second
  launcher.
- **Explicit stop vs crash (`desired_state`):** `ServiceState` persists
  `desired_state` (`running` or `stopped`) under `operation_lock`.
  `service stop` (even when no live service process remains) and idle/stale
  self-exit persist `desired_state = stopped`; only explicit `service start`,
  `service restart`, `service restart-hc`, or workspace activation/write
  transitions it back to `running`. The `tearoom server serve` supervisor calls
  `auto_resume`, which re-checks `desired_state == running` atomically under
  `operation_lock` before spawning, so a 5-second supervisor tick can never race
  and revive an explicit stop.
- **Single recovery gate & crash-after-check rollback:** pump ticks (`workers`,
  `wakes`, `inbox`) invoke `hc` in strict mode with implicit auto-start disabled
  (`without_autostart()`) so every `hc` outage routes through one supervisor
  state machine in `service` (`src/cli/service_hc_recovery.rs`): `Healthy ->
  Recovering { attempt, next_retry_at, last_error } -> Reconciling -> Healthy`,
  or `Tripped { reason }` after bounded exponential backoff retries (`max 5`
  attempts, `0s/1s/2s/4s/8s` backoff). `Tripped` surfaces via
  `workspace.error` (`serviceError` in the dashboard/Runtime Recovery UI) and
  resets only on explicit `service start`, `service restart`, or
  `service restart-hc` (`reset_recovery: true`). `hc` failures classify
  strictly (`HcError::is_unreachable` / `HcUnreachableError`), short-circuiting
  all pumps on unreachable errors. If `InboxPump` CAS-incremented `launch_fails`
  or `knock_retries` before `runtime.launch`/`runtime.submit` returned an
  unreachable error, it rolls back that increment via CAS (and clears a newly
  activated `active_bot_panels` row) and enters `Recovering` without burning
  Bot retry budget; `Refused` and uncertain post-write failures keep
  conservative semantics.
- **Interruptible full reconciliation (`Reconciling`):** after `hc` restarts and
  `server.status` succeeds, `service` (`src/cli/service_reconcile.rs`) blocks
  new Bot/Worker/Wake launches until one reconciliation pass finishes cleanly
  (aborting back to `Recovering` if `hc` drops mid-pass):
  1. Reset and re-subscribe the `WorkerPump` event stream.
  2. Reconcile all `stop_requested`, `launching`, and `running` Workers against
     the live workspace `hc` snapshot matched strictly by all three labels
     (`tearoom.workspace`, `tearoom.worker`, `tearoom.task`), preserving
     cancel-priority (`stop_requested` settles `canceled` first; vanished or
     exitless-finished `running` settles `lost`; vanished or exitless-finished
     `launching` settles `unconfirmed` and never silently re-launches; `pending`
     Workers wait for `Healthy`).
  3. Reconcile `wake_runs` via `WakeScheduler::reconcile` against live wake
     command panels under existing `Refused`/`Unreachable`, 12-hour grace, and
     launch-grace/overlap rules without launching new occurrences.
  4. Clear `active_bot_panels`, `in_flight`, and `knock_retries` for vanished
     Bot panels (plus stale `knocked_sessions` entries) while preserving all
     unacknowledged `bot_inbox` rows and `attention`.

## State machine and invariants

Manual [finished session cleanup](../reference/cli.md#service-agent-hc-and-skill)
requires both a finished state and the exact workspace label. An address,
terminal name or global service label alone never authorizes removal.

The Bot mailbox, doorbell knock, and warm session lifecycle lives in
`src/store/inbox.rs`, `src/store/knocks.rs`, and `src/collab/inbox.rs`:

| State / Condition | Event | Guard | Next state / Side effect |
|---|---|---|---|
| `staged_messages` has unpaused row for Bot | `InboxPump::tick` | `unread == 0`, `!in_flight`, `attention == ""`, `status in Idle \| Done \| Missing` | `pop_next_staged_for_bot`: delete staged row, commit Record + `bot_inbox`, proceed to launch/knock |
| `terminal = Missing`, `unread > 0` | `InboxPump::tick` | `launch_fails < 3`, `attention == ""`, `now >= next_retry_ms` | `launch_fails += 1`, `active = true`, `runtime.launch(...)` |
| `terminal = Idle \| Done` (or `Unknown` + quiet template), `unread > 0` | `InboxPump::tick` | `!in_flight`, `knock_retries < 3`, `now >= next_retry_ms` | `in_flight = true`, `knock_retries += 1`, `runtime.submit(doorbell)` |
| `in_flight == true` | `InboxPump::tick` | `now >= next_retry_ms` | `in_flight = false` (allows next retry or exhaustion) |
| `launch_fails >= 3` or `knock_retries >= 3` | `InboxPump::tick` | `unread > 0`, `attention == ""` | Set `attention` (`Needs you`); stop automatic retries |
| Any with `unread > 0` | `Store::ack_inbox` | `inbox_seq <= up_to`, `acked_at IS NULL` | Mark `acked_at`, reset `in_flight = 0`, `launch_fails = 0`, `knock_retries = 0`, `next_retry_ms = 0`, `attention = ""` |
| Any | `project restart --stop` | Bot is on Project roster | Pause staged messages (`paused = 1`), ack all unread `bot_inbox`, stop `hc` panel, reset knock state |
| `unread == 0`, `!in_flight`, `Idle \| Done` | `InboxPump::tick` | Project idle `>= idle_ms` | `runtime.stop`, clear `active_bot_panels` |

Invariants:
- **I-BOT-1 (Liveness):** `ack_inbox` resets `launch_fails` alongside retry counters so a healthy Bot undergoing arbitrary cold-launch → ack → idle-release cycles never exhausts `MAX_LAUNCHES` into `attention`.
- **I-BOT-2 (Safety):** Every knock intent is CAS-persisted in `bot_knocks` before `runtime.launch` or `runtime.submit`, so an interleaved `ack_inbox` wins and a crash mid-knock never loses unread mail.
- **I-BOT-3 (Isolation):** Model B routes Task comments, handoffs, and Worker callbacks into the Bot's Direct Project `bot_inbox`; no `tr-t-*` panels are launched.

Shipped `hc` crash-recovery state machine (`src/cli/service_hc_recovery.rs`, `src/cli/service_reconcile.rs`):

| From | Event | Guard | To / Side effect |
|---|---|---|---|
| `Healthy` | Pump `hc` call returns unreachable | `desired_state == running` | Roll back any CAS-incremented `launch_fails`/`knock_retries` from that call; enter `Recovering { attempt: 1 }` |
| `Recovering` | Backoff timer elapses | `attempt <= 5`, `desired_state == running` | Restart `hc` and poll `server.status`; on success enter `Reconciling`, else increment `attempt` with `0s/1s/2s/4s/8s` backoff |
| `Recovering` | Retry budget exhausted | `attempt >= 5` fails | `Tripped { reason }` (surface via `workspace.error` / `serviceError`; halt automatic retries) |
| `Reconciling` | Full pass completes | Worker stream, Workers (cancel-first), Wakes, and Bots reconciled | `Healthy` (resume normal pump ticks); if `hc` drops mid-pass, return to `Recovering` |
| `Tripped` | Explicit `service start`, `service restart`, or `service restart-hc` | `reset_recovery == true` | `Recovering { attempt: 1 }` with `desired_state = running` |

Recovery invariants:
- **I-HC-1 (No false attention):** An unreachable `hc` crash (even after a tick's health check) never consumes Bot `launch_fails` or `knock_retries`.
- **I-HC-2 (Stop wins):** `service stop` (and idle/stale exit) persists `desired_state = stopped`; supervisor `auto_resume` re-checks `desired_state == running` under `operation_lock` before spawning, so an explicit stop is never revived.
- **I-HC-3 (Reconcile before launch):** No new Bot, Worker, or Wake launch executes after an `hc` restart until `Reconciling` finishes cleanly (preserving Worker cancel-priority and never silently re-launching `launching` Workers).

## Related

- [product.md](../product.md) — authoritative product scope
- [workers.md](workers.md) — one-shot Worker lifecycle and settlement
- [wakes.md](wakes.md) — standing Wake triggers
- [persistence.md](persistence.md) — Format-6 Store contract
- [status.md](status.md#format-6-cutover) — implementation gap
