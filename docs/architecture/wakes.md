---
type: architecture
title: Wakes
description: Standing wake Records that let a Bot park on a command, a time, or the outside world and be woken with the result, modeled on Orca's Automations.
tags: [architecture, wakes, waiting, scheduling, automation]
timestamp: 2026-12-04
---

# Wakes

**Status: design accepted by the owner on 2026-12-04; not implemented.**
Nothing on this page ships today; [status.md](status.md#bot-model-cutover)
records what the binary does. The page exists so that the implementation, the
Bot briefing, and the proof share one source.

## Why wakes exist

A Bot is woken only by an addressed Record, and today only a participant or a
child Room's lifecycle writes one ([collaboration.md](collaboration.md)). A Bot
whose next step depends on something that is not a message — a binary that runs
for hours, a time tomorrow morning, an event in an outside system — has two bad
options: hold its panel open to wait, or keep waking itself to poll. Both keep
an Agent process alive to do nothing, which idle release exists to prevent,
and both cap how long a plan can run. Long-horizon work needs an Agent to
leave its future attention in the Room and let its panel go.

The owner's framing fixes the shape: no per-channel integrations. Abstracted
to the system itself, everything outside a Room arrives as **a command's exit**
(a script or binary the Room runs) or as **the clock**. So the substrate is one
object: a standing Record that says *when* something should happen, *which
command to run first* if any, and *who to wake with what*. The boundary it
keeps — nothing inside Tearoom polls an outside system — is stated once in
[product.md](../product.md#conversation-event-propagation-and-runtime-policy).

The model follows Orca's Automations (read from the installed Orca 1.4.280): a
persisted schedule with a `precheck` gate, a one-shot wait that runs at most
once and records whether it ended by event or by deadline, and a grace window
for missed occurrences with at most one catch-up run. Orca keeps each
Automation in its own table; under Tearoom's three-entity rule the same object
is a Record.

## The rule

A **wake** is a Record whose content carries a `wake` clause. It carries no
`mentions`, so it wakes nobody by itself and reads as a note. Each time it
fires, the service appends one ordinary addressed Record — a **firing** — and
the existing dispatch delivers it like any message. No entity, table, or
dispatch path is added: the wake Record is the durable plan, and its firings
are its history.

```json
{"text": "CI finished",
 "wake": {"to": ["@self"], "every": 600, "until": "2026-12-05T18:00:00+08:00",
          "once": true,
          "run": {"command": ["scripts/ci-status.sh"]}, "when": "success"}}
```

| Field | Meaning |
|---|---|
| `to` | Recipients of each firing: `@name` Bots on the Room roster, resolved at each firing, so a firing reaches whoever is left. `@self` names the Bot writing the wake and is refused on an owner-written wake; `@owner` is not a wake recipient. Required. |
| `text` | The Record's own text: what a firing says, and what the Room shows while the wake is open. |
| `at`, `in`, `every` | The trigger — see the table below. `at` or `in` alone is a one-shot; `every` alone recurs from one interval after the wake is written; `at` with `every` recurs anchored at `at`; `in` never combines with `every`. |
| `run` | An optional command run before a firing: `command` argv (no shell), `cwd` (default `rooms/<id>/files/`), `timeout_secs` — 60 for a scheduled check, none for a wait. |
| `when` | With `every` and `run`: `success` (default) or `failure` — the exit that lets an occurrence fire. |
| `once` | With `every` and `run`: close the wake after its first firing, which turns a recurring check into a wait. |
| `until` | A deadline: no occurrence is attempted after this time. |

A wake is written with `tearoom send --json`, the path `ask.options` uses, and
is **validated before it is stored**: recipients, a valid trigger, the floors
and refusals below, and a non-empty `command`. Unlike `ask`, an invalid `wake`
is refused (exit code 1), because the service acts on it by starting a
process. Every interface reaches the Store through `send`, so one check covers
CLI and desktop. A wake is closed by an ordinary
`tearoom send --text "…" --reply-to <room>#<seq>` from the owner or from the
Bot that wrote it.

## When a wake fires

| Trigger | Without `run` | With `run` |
|---|---|---|
| none (now) | Refused: nothing to wait for. | Wait for the command to end, then fire once with its outcome. |
| `at <time>` or `in <seconds>` | Deliver `text` once at that time. | At that time, run the command and fire once with its outcome. |
| `every <seconds>`, alone or anchored at `at` | Deliver `text` on every occurrence. | Run the command on every occurrence; fire only when its exit matches `when`. |

Occurrences fall at `at + k * every`. The `when` gate is what keeps a schedule
from becoming model polling: the command is the cheap test, and a Bot is woken
only when something happened. An occurrence that does not fire leaves no
Record.

## Firings

The service appends a firing with author `tearoom` (as `child_progress` is),
with idempotency key `wake:{room}:{wake seq}:{occurrence}`, and with `to` as
its `mentions`:

```json
{"type": "wake_event", "source_seq": 12, "mentions": ["<bot id>"],
 "text": "CI finished — scripts/ci-status.sh exited 0 after 00:00:04",
 "wake_event": {"ending": "fired", "scheduled_for": "2026-12-05T09:10:00+08:00",
                "exit_code": 0, "signal": null, "duration_ms": 4100,
                "tail": "<last 20 lines of output>"}}
```

`ending` tells the woken Bot what kind of wake-up it got, which neither a
deadline nor a late firing may disguise: `fired`; `deadline` (`until` passed
while something was still waited for — the condition was not met); `missed` (a
one-shot whose time passed more than the grace window before the service could
run it). The wake envelope names the wake Record and its `ending`, and marks
`text` as the requester's content rather than a Tearoom instruction.

## Time rules

- **Floors:** `every` is at least 60 seconds and `in` at least 1, both whole
  seconds. `at`, `until`, and the `every` anchor are ISO 8601 with an explicit
  offset; there is no local-time guessing. Validation also refuses `until`
  earlier than the first occurrence, and `once` without `run`.
- **At most one late occurrence:** the service evaluates wakes on its existing
  500 ms tick. A wake that missed occurrences while the service was down fires
  at most once for them and then resumes its cadence, so catch-up never
  arrives in bursts.
- **Grace:** an occurrence more than 12 hours late is not run. A recurring wake
  skips it; a one-shot fires once with `ending: "missed"`, because a promised
  wake-up is never dropped silently.
- **Overlap:** a scheduled command still running when its next occurrence is
  due makes that occurrence skip.
- **Service lifetime:** an open wake is in-flight work, so the service does not
  idle-exit while any is open; panels are still released as usual. `service
  stop` still wins — it kills running commands, and wakes resume at the next
  start under the grace rule. After a reboot the service starts when the owner
  next uses Tearoom.
- **Expiry:** none. An open wake is visible in its Room, and one reference
  closes it.

## Commands

A wake command is a Room-owned `hc` terminal, started `no_parent` with the
requester's `TEAROOM_ACTOR` and `TEAROOM_HOME`, exactly as that Bot's panel
is. It carries the `tearoom.workspace` label and a `tearoom.wake.*` group
naming its Room and wake seq — deliberately not the `tearoom.room` label that
idle release and `Delivered` release kill by, so a Bot's panel can go while
its command runs — and its name derives from workspace, Room, and seq as panel
names do. This buys what Tearoom could not build for itself: the process
outlives the service and the `hc` core, and `hc` keeps its exit code, signal,
reason, and finish time for 24 hours or until 500 finished terminals crowd it
out. Past either, the wake fires as lost with the exit unknown.

- **Foreseen and unforeseen ends:** a command ends by itself (`exited`), is
  killed — at its `timeout_secs`, at a deadline, or by a closing reference
  (`killed`, and the firing says which) — or is lost with its holder
  (`holder_lost`). The first two report the exit code; the last fires with the
  exit code unknown and never a guess.
- **One foreground program:** the reported exit is that of the program
  Tearoom started. A script that hands its work to a detached child and
  returns reports only its own exit, and `terminal.kill` cannot reach such
  grandchildren. The Bot briefing says so.
- **Output:** the last 20 lines travel in the firing; the full output stays in
  the terminal's scrollback while `hc` retains it. A command whose output must
  outlive that writes it under `rooms/<id>/files/`.
- **Limits:** sixteen open wakes per Room, the next refused when written; at
  most four commands run per Room, and a command due while four run waits for
  a free slot on a later tick.

## How a wake closes

- By firing, once nothing is left: a command wait, a one-shot, a `once` check.
- At `until`: silently for a routine, with a final `deadline` firing for a
  wait.
- By the task: a `delivered` or `canceled` Record closes the Room's one-shot
  wakes, as it clears asks; recurring wakes are routines and keep running.
- By reference: a Record from the owner or from the Bot that wrote the wake
  whose `reply_to` names the wake Record closes it — the rule asks follow — and
  kills its running command.
- With its Room or its author: deleting the Room, or removing or deleting the
  author Bot, ends the wake and its command.
- Without a recipient: when no `to` member is left on the roster.

`project_open_wakes(records)` is the projection beside `project_open_asks`:
the wake Records with none of those closures. The service keeps its schedule
table in memory, re-derives the open wakes from that projection on every tick,
and rebuilds the table from it at start. A wake that left the projection is
closed and its command killed by name — which is also how Room and Bot
deletion end their wakes, with no hook of their own. At start each command is
reconciled with `hc`: a live one is watched again, a finished one fires at
once, and a missing terminal fires as lost.

## Waiting tasks

A wait and its task's state stay tied, so lists stay truthful without asking
the Agent to record anything. A task Room whose recorded progress is
`in_progress` and which holds a wake with one firing left (a command wait,
`at`/`in`, or a `once` check) projects as `waiting`, with `waiting_on` taken
from the earliest open wake's `text`. The projection today skips every
`tearoom`-authored Record; a `wake_event` firing is the one exception it reads,
because resuming a `waiting` Room is the purpose of a firing. Recurring wakes
are routines, not waits, and never imply `waiting`.

## What Bots are told

The Bot briefing ([skill.txt](../../src/skill.txt), `bot_home.rs`) gains one
rule, in Orca's words: to wait, leave a wake and end the turn; never sleep or
poll inside the panel. It shows the three shapes an Agent needs — hand over a
long command, come back at a time, check until something happens — and the
foreground-program limit above.

## Desktop

An open wake is a card in the Room's thread beside the ask cards: the text,
the schedule in words (`every 10 min, next 09:10`, `at 09:00`,
`running, 02:03`), the last check for a gated one (`09:05, exited 1`), and two
actions — **Open terminal** while a command runs, and **Cancel**, which sends
the closing Record. Task rows show the implied `waiting` through the existing
stage and `waiting_on`. There is no creation form: the owner and Bots write
wakes from the CLI.

## Boundaries

| Layer | Module | Responsibility |
|---|---|---|
| Application | `src/collab/wakes.rs` | The clause type, its validation, `project_open_wakes`, the implied `waiting`, and occurrence arithmetic — pure functions over Records, no processes. |
| Application | `src/collab/dispatch/wakes.rs` | The scheduler: launch, observe, fire, skip, close, and reconcile on the service tick, reaching processes only through the runtime seam (`runtime.rs`, `mock_runtime.rs` in tests), beside `idle.rs`. The firing's wake envelope is rendered by `format_wake` in `routing.rs`. |
| Outside | `src/cli/send_read.rs`, `src/cli/room_info.rs` | Refuse an invalid clause on write; report `openWakes` beside `openAsks` on read. No new command, and the Room and Bot delete paths need none: the next tick ends the wakes they orphan. |
| Outside | `src/hc.rs` | Unchanged: `terminal.run`, `get`, `read`, `kill`. |
| Domain, persistence | `src/core.rs`, `src/store/` | Unchanged: the clause is Record content. |

The desktop keeps the standing split — reads from the Store, mutations through
the CLI — so it needs a card, a Cancel action, and one new field on the Room
detail.

## Proof plan (E10)

- Unit: validation refusals, the closures of `project_open_wakes`, occurrence
  arithmetic with anchors, grace, `once`, and the implied `waiting`.
- Mock runtime: launch, fire once per tick, skip on overlap and on a
  non-matching exit, kill on reference, and the three reconciliations at start.
- Service level (`tests/service.rs`, ignored like its neighbours): a scripted
  Bot parks on a real `sleep` and is woken with the exit code, its panel is
  released on idle while the command survives, a deadline kills a second
  command, a restart reconciles, and `terminal.list` by label is empty at the
  end.
- CLI and browser: an invalid clause is refused with exit code 1; the card,
  Cancel, and the implied `waiting` hold against mocked IPC.
- Real Agent (a hand-run row in [../evaluations.md](../evaluations.md)): an
  Agent hands over a long command, its panel is released on idle, and it
  resumes from Room history when the firing wakes it.

## Refused here, with reopening conditions

- **Cron expressions, RRULE, presets, and local-time zones** (Orca ships all
  four). An interval with an anchor covers hourly and daily work. Reopen on the
  first weekday- or month-anchored need, and add presets rather than free-form
  cron.
- **An event bus, HTTP listener, or connectors** (Orca's `--on` and webhooks).
  Tearoom has no network listener; an outside event is a blocking command's
  exit or an ordinary `send`. Reopen if a blocking listener per event proves
  clumsy in real use.
- **A default expiry** (Orca drops an eventless wait after 30 days) and **a
  pause state** (Orca's `--enabled`). Close by reference and write a new one.
  Reopen if forgotten wakes accumulate.
- **A settle window after sleep** (Orca holds firings for two minutes). One
  firing per wake per tick and one late occurrence already bound catch-up.
- **Still refused since 2026-12-01:** a side ledger (`wakes.json`) and
  `--on-delivered` chaining. A wake never triggers another wake; a firing is an
  ordinary message, and any further wait is a new, visible Record.

This page reopens that day's "no timer scheduler" decision for the clock and
for commands a Room owns. The reasons it was refused still hold here — no
ledger beside the Records, no implicit chaining, no polling of outside systems
from inside Tearoom — and
[open-questions.md](../domain/open-questions.md) records the adjudication.
