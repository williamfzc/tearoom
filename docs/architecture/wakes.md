---
type: architecture
title: Wakes
description: Standing Wake Records for command waits, clocks, cron schedules, Bot knocks, and isolated one-shot Worker routines without adding a fifth entity.
tags: [architecture, wakes, waiting, scheduling, automation]
timestamp: 2026-12-12
---

# Wakes

Wakes let a Project schedule work on a long-running command, a one-shot time, an
interval, or a `cron` calendar schedule without holding any `(Project, Bot)` `hc`
session open. The scheduler consumes Project Records, binds optional Task waits,
and on fire either knocks a Bot's durable inbox or spawns an isolated one-shot
Worker. Wakes extend Projects, Tasks, and Workers as Records and triggers — they
do not add a fifth entity.

## Why wakes exist

A Bot session is woken by push hooks: a Project message, a Worker callback, or
a Wake firing. When a Bot's next step depends on something that is neither a
human message nor an Agent Worker — a build/benchmark binary running for hours,
a time tomorrow morning, or a periodic check script — holding a live Bot
session open wastes resources and caps long-horizon plans.

Abstracted to the system itself, Tearoom watches only **a command's exit** or
**the clock** (including IANA-timezone `cron` schedules); an outside system
reaches Tearoom through an ordinary addressed `tearoom project send --to @bot
--idempotency-key <key>`. A **wake** is one standing Project Record stating
*when* to act, *which command precheck to run first* if any, *what action to
take* (knock a `(Project, Bot)` session or spawn an isolated one-shot Worker),
and optionally *which `task_id` is waiting on it*.

## The rule

A **wake** is a Record in a Project's stream carrying a `wake` clause (and no
`mentions`, so saving it wakes nobody), created via `tearoom wake create` or
`tearoom project send --json`. Each time it fires, the service appends one
`tearoom`-authored `wake_event` Record and executes its configured target:

1. **Bot session knock (`to`):** enqueues the firing into each target Bot's
   [mailbox](collaboration.md#mailbox-bot_inbox-and-doorbell-hooks)
   (`bot_inbox`: on the invoking Project for roster/direct-chat wakes, or on
   each target Bot's Direct Project under Model B for decoupled Task-bound
   wakes; best for resuming a waiting Task or standing Bot schedule).
2. **Isolated one-shot Worker (`worker`):** spawns a fresh one-shot
   [Worker](workers.md) on the target Task (or an auto-created Project Task for
   that routine/run) without waking or polluting any Bot's main conversation
   session — Tearoom's equivalent of Orca's `runsIn: new`.

```json
{"text": "Nightly local disk cleanup",
 "wake": {"cron": "0 1 * * *", "tz": "Asia/Shanghai",
          "run": {"command": ["scripts/disk-precheck.sh"], "timeout_secs": 120},
          "when": "failure",
          "worker": {"agent": "claude", "model": "claude-deepseek-v4-1-flash",
                     "prompt": "Clean safe caches and report freed space.",
                     "notify": "on_failure"}}}
```

| Field | Meaning |
|---|---|
| `to` | Target Bots (`@name` or `@self`, resolved to Bot IDs on write). Unlinked Project wakes require recipients to belong to the Project roster; Task-bound wakes (`task` set) on decoupled Format-6 Projects may address any workspace Bot, route firing notifications into each recipient Bot's Direct Project `bot_inbox`, and filter out deleted Bots gracefully (`@owner` refused). Required unless `worker` is set; may be paired with `worker` to name who receives callbacks when `notify` triggers. |
| `worker` | Optional isolated one-shot Worker spec (`agent` + optional `model`, or `command` argv including `{prompt}` for non-OSC CLIs; `prompt`; optional `cwd`; optional `notify`: `always`, `on_failure`, or `never`). Default `notify` is `on_failure` for recurring routines (silent on clean completion, matching `NO_REPLY` restraint) and `always` for one-shots. |
| `text` | Human-readable wait or schedule description shown while open and carried into the firing hook or auto-created Task title. |
| `task` | Optional `task_id` in the same Project. On a one-shot wait (`now` + `run`, `at`/`in`, or `every`/`cron` + `run` + `once`), registering the wake runs through the Store's Task transition guard: refuses if the Task is closed or already bound to another blocking wake, sets `tasks.waiting_wake_seq = wake_seq` and `tasks.status = 'waiting'` (`status_note = text`) atomically. Firing, canceling, or replacing checks `tasks.waiting_wake_seq == wake_seq` so a late or replaced wake never prematurely resumes a newer wait. For recurring `worker` wakes with no fixed `task`, each firing creates or reuses a tagged Task in the Project so artifacts and audit stay inspectable. |
| `at`, `in`, `every`, `cron`, `tz` | Trigger: `at` or `in` alone is one-shot; `every` alone recurs from one interval after creation; `at` + `every` recurs anchored at `at`; `cron` is a standard 5-field POSIX expression evaluated in `tz` (IANA timezone, defaulting to the host local timezone; DST-safe calendar arithmetic). `in` never combines with `every` or `cron`, and `cron` never combines with `every`. |
| `run` | Optional zero-LLM precheck or wait command argv (no shell), `cwd` (default `tasks/<task_id>/files/` if `task` set, else `projects/<project_id>/files/`), `timeout_secs` (`120` default for recurring checks, none for one-shot waits). |
| `when` | With recurring `every`/`cron` and `run`: `success` (default) or `failure` — exit condition required before firing `to` or spawning `worker`. Non-matching runs log no noisy chat event and wake zero LLM turns. |
| `once` | With recurring `every`/`cron` and `run`: close the wake after its first firing (turns a recurring check into a wait). |
| `until` | Optional RFC 3339 deadline with explicit offset; no occurrence is attempted past `until`. |

Validation runs before storage (exit 1 on refusal): rejects mixed payloads
(`wake` with `mentions`, `ask`, or reserved event `type`), invalid triggers,
invalid `cron` or unknown `tz`, calendar overflow, `until` earlier than first
occurrence, `once` without `run`, missing both `to` and `worker`, unmatched
`task`, or exceeding 32 open wakes per Project. Editing a wake is a single
atomic replacement Record carrying `reply_to` naming the open wake,
`"cancel": true`, and the new `wake` clause.

## Control Records (`pause`, `resume`, `trigger`, `cancel`)

All wake lifecycle controls are append-only Project Records referencing the
wake's `seq` (`reply_to`), never a side JSON file:

- **Pause / resume:** `{"reply_to": <seq>, "wake_control": "pause"}` suspends
  clock/precheck evaluation without losing schedule state;
  `{"reply_to": <seq>, "wake_control": "resume"}` resumes from the next future
  occurrence (never replaying missed occurrences while paused).
- **Manual run (`trigger`):** `{"reply_to": <seq>, "wake_control": "trigger"}`
  fires one immediate ad-hoc occurrence (running `run` if present, then `to` or
  `worker`) without shifting the regular schedule.
- **Cancel:** `{"reply_to": <seq>, "cancel": true}` closes the wake permanently
  and kills any in-flight wake command terminal.

## When a wake fires

| Trigger | Without `run` | With `run` |
|---|---|---|
| none (now) | Refused: nothing to wait for. | Run command once; fire with its outcome. |
| `at <time>` or `in <seconds>` | Execute target (`to` or `worker`) once at that time. | At that time, run command and fire once with its outcome. |
| `every <seconds>` (alone or anchored at `at`) or `cron` (+ `tz`) | Execute target on every occurrence. | Run precheck command on every occurrence; execute target only when exit matches `when`. |

## Firings, time rules, and commands

- **Firing Record, inbox & Worker dispatch:** authored only by `tearoom`
  (`type: "wake_event"`, idempotency key `wake:<project>:<wake_seq>:<occurrence>`),
  carrying `ending` (`fired`, `deadline`, `missed`, or `failed`),
  `scheduled_for`, `exit_code`, `signal`, `duration_ms`, and the last 20 lines
  of output (`tail`). In the same SQLite transaction:
  - If `worker` is set, Tearoom inserts the one-shot Worker row (idempotency key
    `wake-worker:<project>:<wake_seq>:<occurrence>`) so settlement follows the
    standard [Worker](workers.md) lifecycle and honors `notify` (`always`,
    `on_failure`, or `never`) before enqueueing into the target Bot's
    `bot_inbox` (on the Project roster, or on the target Bot's Direct Project
    for decoupled Task-bound wakes) or raising `Needs you`.
  - Otherwise, Tearoom inserts one unread item
    (`source_key = wake:<project>:<wake_seq>:<occurrence>`) into `bot_inbox`
    for each eligible target Bot (on the Project roster, or on each
    still-existing target Bot's Direct Project for decoupled Task-bound wakes).
  - If `tasks.waiting_wake_seq == wake_seq`, Tearoom clears `waiting_wake_seq`
    and transitions `tasks.status` back to `in_progress`.
- **Worker precheck context:** the launch prompt (stored on the `worker_spawn`
  Record referenced by `workers.prompt_seq`) gets an excerpt of up to 8 KiB
  appended, keeping the newest output on a UTF-8 boundary. It quotes the
  excerpt as untrusted data and marks earlier output as omitted when truncated.
  The firing Record retains its normal diagnostic `tail`.
- **Time rules:** `every >= 60s`, `in >= 1s`, valid 5-field `cron` + IANA `tz`,
  explicit RFC 3339 offsets on `at`/`until`; at most one late occurrence caught
  up after downtime; 12-hour grace window (one-shots past grace fire `missed`,
  routines skip); overlapping due occurrences skip while a command or prior
  occurrence Worker is still running.
- **Commands:** each command runs in a dedicated `hc` terminal (`no_parent`)
  carrying `tearoom.workspace` and `tearoom.wake.*` labels (deliberately
  separate from Bot session labels so a Bot session can idle-release while the
  command keeps running). At most 4 wake commands run concurrently per Project;
  excess wait for a free slot.
- **Durable recovery (`wake_runs` & `wake_progress`):** launch intent is
  persisted before calling `hc`, classifying launch errors into `Refused`
  (recorded, fires `failed` once, never retried), `Unreachable` (safe to retry),
  and `Unconfirmed` (row kept, never resent; adopted by labels or settled lost
  after grace). A periodic sweep kills any orphan wake terminal not claimed by
  an unfinished `wake_runs` row.

## How a wake closes

- **By firing** when one firing remains (command wait, one-shot `at`/`in`,
  `once` check).
- **At `until`:** waits fire one final `deadline` event; routines close
  silently.
- **By linked Task closure:** setting a linked Task to `delivered` or
  `canceled` closes its one-shot waits (recurring routines keep running).
- **By explicit cancel:** a Record with `reply_to` naming the wake and
  `"cancel": true` (plain replies never cancel).
- **By Project deletion:** deleting the Project ends its wakes and commands.
- **Dormancy:** if all `to` Bots leave the Project, the wake becomes `dormant`
  (launches nothing, keeps no service alive, clock still honors `until`/grace,
  revives cleanly if a target Bot returns).

## Wakes vs Workers

- A **Worker** runs a one-shot **Agent** session bound to a **Task** with
  instance-bound settlement ([workers.md](workers.md)).
- A **Wake** runs a **shell command** or waits on **the clock** without an
  Agent process, inserting a firing into `bot_inbox` only when the trigger hits.

## State machine and invariants

Wake scheduling and settlement live in `src/collab/dispatch/wake_run.rs`,
`src/collab/dispatch/wake_settle.rs`, and `src/store/record_effects.rs`:

| State | Event | Guard | Next state / Side effect |
|---|---|---|---|
| `open` (due) | `WakeScheduler::tick` | Not paused/dormant, under per-Project command cap (`< 4`) | Persist `wake_runs` row before launching `hc` command terminal (or fire directly if no `run`) |
| `open` | `wake_control = "pause"` | Control Record with `reply_to == wake_seq` | `paused` (suspends clock/precheck evaluation without losing schedule state) |
| `paused` | `wake_control = "resume"` | Control Record with `reply_to == wake_seq` | `open` (resumes from next future occurrence; never replays missed runs) |
| `open` | All `to` Bots leave Project | `worker` is unset and no `to` Bot remains eligible | `dormant` (launches nothing; clock still honors `until`/grace; revives to `open` when a target Bot rejoins) |
| `open` | `wake_control = "trigger"` | Control Record with `reply_to == wake_seq` | Immediate ad-hoc `running` (or direct fire if no `run`) without shifting the regular schedule |
| `running` | `watch` (`live` past `timeout_secs`) | `now > started_ms + timeout_secs` | Persist `timed_out = 1` before killing terminal |
| `running` | `watch` (exited / missing) | Labels match `(project_id, seq, occurrence)` | Append firing Record (if gate/until matched) before finishing `wake_runs` row, then remove terminal |
| `open` / `paused` / `dormant` / `running` | `cancel` or Task close (`end_wake_tx`) | `reply_to == wake_seq`, `cancel == true` (or bound Task closed) | Close Wake, mark unfinished run `Skipped`, sweep terminal on next tick |

Invariants:
- **I-WAKE-1 (Safety):** Firing persistence order is strictly `append firing Record → finish wake_runs row → mark occurrence attempted → remove terminal`, so crashes replay idempotently without double-firing.
- **I-WAKE-2 (Safety):** A replaced or stale Wake firing never resumes a Task whose `waiting_wake_seq` no longer equals that Wake's `seq`.
- **I-WAKE-3 (Safety):** Timeout attribution requires observed `hc` termination evidence; a persisted kill intent alone never fabricates a `killed (timeout)` outcome.
- **I-WAKE-4 (Safety):** Manual triggers use a separate occurrence range and never advance scheduled progress, including during restart reconciliation.
- **I-WAKE-5 (Safety):** A firing that starts a Worker and its Worker row commit in one transaction. A rejected Worker policy or closed target Task records a failed firing without creating a Worker or retrying the occurrence.

## Proof plan (E10)

- Unit: validation refusals, closure rules, dormancy, occurrence arithmetic,
  and atomic `tasks.status = waiting` ↔ `in_progress` transitions when `task`
  is linked.
- Mock runtime: launch, gate skip, overlap skip, cancel kill, lost-reply
  adoption, and periodic orphan terminal sweep.
- Service & real Agent (`make journeys` + S9 hand-run): a Bot hands a long
  command to a wake, its `(Project, Bot)` session releases on idle while the
  command runs, the firing pushes a wake hook into a fresh Bot session, the Bot
  reads Project/Task state and finishes cleanly, and zero wake terminals remain.

## Refused here, with reopening conditions

- **A fifth top-level `Automation` entity or side ledgers (`wakes.json`).**
  Every wake and control action (`pause`, `resume`, `trigger`, `cancel`) stays a
  visible Project Record projected by `tearoom wake` and the desktop Wakes view.
- **Full RFC 5545 RRULEs or implicit wake chaining.** Standard 5-field `cron` +
  IANA `tz` plus `at`/`in`/`every` covers daily, weekday, weekly, and monthly
  schedules without RRULE parser complexity; firings never implicitly register
  another wake. Reopen RRULE only if a real schedule cannot be expressed with
  5-field `cron`.
- **Event bus, HTTP listener, or external connectors.** External events enter
  via blocking command exits or `tearoom project send`.
- **Default expiry on routines.** Cancel, pause, or set an explicit `until`
  instead.
