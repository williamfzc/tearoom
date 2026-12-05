---
type: architecture
title: Wakes
description: Standing Wake Records that let a Bot park on a command or a time and be woken in its Project session with the result, modeled on Orca's Automations.
tags: [architecture, wakes, waiting, scheduling, automation]
timestamp: 2026-12-05
---

# Wakes

Wakes let a Bot park on a long-running command or the clock without holding its
`(Project, Bot)` `hc` session open. The wake scheduler shipped on the Format-5
CLI on 2026-12-04; its Format-6 alignment (Project-scoped wakes, optional
explicit `task_id` link updating `tasks.status` atomically, and push-hook
callbacks into `(Project, Bot)`) is tracked in
[status.md](status.md#format-6-cutover).

## Why wakes exist

A Bot session is woken by push hooks: a Project message, a Worker callback, or
a Wake firing. When a Bot's next step depends on something that is neither a
human message nor an Agent Worker — a build/benchmark binary running for hours,
a time tomorrow morning, or a periodic check script — holding a live Bot
session open wastes resources and caps long-horizon plans.

Abstracted to the system itself, Tearoom watches only **a command's exit** or
**the clock**; an outside system reaches Tearoom through an ordinary addressed
`tearoom project send --to @bot --idempotency-key <key>`. A **wake** is one
standing Project Record stating *when* to act, *which command to run first* if
any, *which `(Project, Bot)` session to wake*, and optionally *which `task_id`
is waiting on it*.

## The rule

A **wake** is a Record in a Project's stream carrying a `wake` clause (and no
`mentions`, so saving it wakes nobody). Each time it fires, the service appends
one `tearoom`-authored `wake_event` Record and pushes a `[TEAROOM HOOK]
wake_fired` notification into the target `(Project, Bot)` session.

```json
{"text": "CI finished",
 "wake": {"to": ["@self"], "task": "task-9f8e7d6c",
          "every": 600, "until": "2026-12-05T18:00:00+08:00",
          "once": true,
          "run": {"command": ["scripts/ci-status.sh"]}, "when": "success"}}
```

| Field | Meaning |
|---|---|
| `to` | Target Bots on the Project (`@name` or `@self`, resolved to Bot IDs on write and filtered against Project membership on fire; `@owner` refused). Required. |
| `text` | Human-readable wait description shown while open and carried into the firing hook. |
| `task` | Optional `task_id` in the same Project. On a one-shot wait (`now` + `run`, `at`/`in`, or `every` + `run` + `once`), registering the wake runs through the Store's Task transition guard: refuses if the Task is closed or already bound to another blocking wake, sets `tasks.waiting_wake_seq = wake_seq` and `tasks.status = 'waiting'` (`status_note = text`) atomically. Firing, canceling, or replacing checks `tasks.waiting_wake_seq == wake_seq` so a late or replaced wake never prematurely resumes a newer wait. |
| `at`, `in`, `every` | Trigger: `at` or `in` alone is one-shot; `every` alone recurs from one interval after creation; `at` + `every` recurs anchored at `at`; `in` never combines with `every`. |
| `run` | Optional command argv (no shell), `cwd` (default `tasks/<task_id>/files/` if `task` set, else `projects/<project_id>/files/`), `timeout_secs` (60 for recurring checks, none for waits). |
| `when` | With `every` and `run`: `success` (default) or `failure` — exit condition that lets an occurrence fire. |
| `once` | With `every` and `run`: close the wake after its first firing (turns a recurring check into a wait). |
| `until` | Optional RFC 3339 deadline with explicit offset; no occurrence is attempted past `until`. |

Validation runs before storage (exit 1 on refusal): rejects mixed payloads
(`wake` with `mentions`, `ask`, or reserved event `type`), invalid triggers or
calendar overflow, `until` earlier than first occurrence, `once` without `run`,
unmatched `task`, or exceeding 16 open wakes per Project. Editing a wake is a
single atomic replacement Record carrying `reply_to` naming the open wake,
`"cancel": true`, and the new `wake` clause.

## When a wake fires

| Trigger | Without `run` | With `run` |
|---|---|---|
| none (now) | Refused: nothing to wait for. | Run command once; fire with its outcome. |
| `at <time>` or `in <seconds>` | Deliver `text` once at that time. | At that time, run command and fire once with its outcome. |
| `every <seconds>` (alone or anchored at `at`) | Deliver `text` on every occurrence. | Run command on every occurrence; fire only when exit matches `when`. |

## Firings, time rules, and commands

- **Firing Record & inbox:** authored only by `tearoom` (`type: "wake_event"`,
  idempotency key `wake:<project>:<wake_seq>:<occurrence>`), carrying
  `ending` (`fired`, `deadline`, `missed`, or `failed`), `scheduled_for`,
  `exit_code`, `signal`, `duration_ms`, and the last 20 lines of output
  (`tail`). In the same SQLite transaction, inserts one unread item into
  `bot_inbox` (`source_key = wake:<project>:<wake_seq>:<occurrence>`) for each
  eligible target Bot still on the Project and — if `tasks.waiting_wake_seq ==
  wake_seq` — clears `waiting_wake_seq` and transitions `tasks.status` back to
  `in_progress`.
- **Time rules:** `every >= 60s`, `in >= 1s`, explicit RFC 3339 offsets; at
  most one late occurrence caught up after downtime; 12-hour grace window
  (one-shots past grace fire `missed`, routines skip); overlapping due
  occurrences skip while a command is still running.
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

- **Cron expressions, RRULE, presets, and local time zones.** Anchored
  intervals cover hourly/daily work; reopen on weekday/month needs.
- **Event bus, HTTP listener, or external connectors.** External events enter
  via blocking command exits or `tearoom project send`.
- **Default expiry or pause flags.** Cancel and rewrite instead.
- **Side ledgers (`wakes.json`) and implicit wake chaining.** Every wake is a
  visible Record; firings never implicitly register another wake.
