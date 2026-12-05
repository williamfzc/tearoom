---
type: architecture
title: Wakes
description: Standing wake Records that let a Bot park on a command, a time, or the outside world and be woken with the result, modeled on Orca's Automations.
tags: [architecture, wakes, waiting, scheduling, automation]
timestamp: 2026-12-05
---

# Wakes

**Status: shipped on the CLI on 2026-12-04; the desktop card is not built.**
The design was accepted by the owner that day and then corrected in four
places under Codex's review of the implementation — explicit cancel, the
runtime as the only firer, dormancy instead of roster closure, and refusals at
the write path — so this page, the code, and the proof share one source.
[status.md](status.md#bot-model-cutover) records what the binary does.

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
to the system itself, what the service itself watches is **a command's exit**
(a script or binary the Room runs) or **the clock**; an outside system reaches
a Room through the active entry every Record already has — an ordinary
addressed `tearoom send --to @bot --idempotency-key <key>`, delivered when its
event happens. So the substrate is one object: a standing Record that says
*when* something should happen, *which command to run first* if any, and *who
to wake with what*. The boundary it keeps — Tearoom polls no outside system
and has no listener of its own — is stated once in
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
| `to` | Recipients of each firing: `@name` Bots on the Room roster. They are resolved to Bot ids when the wake is written and only filtered against the roster at each firing — never re-bound by name — so a firing reaches whoever is left. `@self` names the Bot writing the wake and is refused on an owner-written wake; `@owner` is not a wake recipient. Required. |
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
CLI and desktop. The same check refuses a payload that mixes `wake` with
`mentions`, `ask`, `room_progress`, or a reserved event `type`, and a wake
whose first occurrence cannot be computed. One combination is allowed, and it
is the only way a wake is edited: `reply_to` naming an open wake of the same
Room, `"cancel": true`, and a new `wake` — one Record that ends the old plan
and writes the new, validated whole before anything is stored, so a refused
replacement leaves the old wake untouched. A cancel — standalone or a
replacement — carries no `mentions`: the cancel Record is the trace, and it
wakes nobody. Limits are checked here too, before
the append and not inside it: they stop runaway writing, and simultaneous
writers may overshoot them by a few.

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

Only a `tearoom`-authored Record is a firing. The service appends it (as
`child_progress` is) with idempotency key
`wake:{room}:{wake seq}:{occurrence}`, and with `to` as its `mentions`:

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
run it); `failed` (a launch that provably never started — the firing says
`could not start (<reason>)`; the refusal is recorded on the launch row first,
and that occurrence is never launched again). The wake envelope names the wake
Record and its `ending`, and marks `text` as the requester's content rather
than a Tearoom instruction.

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
- **Service lifetime:** a wake with a recipient is in-flight work, and so is
  any unfinished `wake_runs` row — a command still out, or a launch inside
  its grace — and so is an orphan terminal the sweep has observed live,
  until a later list no longer shows it — so the service does not idle-exit
  while one is open or unfinished; a dormant wake with nothing running, and
  a settled row, keep nothing alive. Panels are still released
  as usual. `service
  stop` still wins — it kills running commands, and wakes resume at the next
  start under the grace rule. After a reboot the service starts only when the
  owner next uses Tearoom or runs `service start`; a plan that spans the night
  works, and what was missed while the service was down follows the grace
  rule, but unattended progress after a reboot with nobody logged in is not
  promised — what is missing there is the service's start condition and
  runtime environment, not a scheduler feature.
- **Expiry:** none. An open wake is visible in its Room, and an explicit
  cancel closes it.

## Commands

A wake command is a Room-owned `hc` terminal, started `no_parent` with the
requester's `TEAROOM_ACTOR` and `TEAROOM_HOME`, exactly as that Bot's panel
is. It carries the `tearoom.workspace` label and a `tearoom.wake.*` group
naming its Room and wake seq — deliberately not the `tearoom.room` label that
idle release and `Delivered` release kill by, so a Bot's panel can go while
its command runs — and its name derives from workspace, Room, wake seq, and
occurrence, so two occurrences of one wake never share a name. Every action
after an observation goes to hc's address for that exact terminal (`t7`),
which hc pins to it forever: a name is only an index, the labels are the
identity.
This buys what Tearoom could not build for itself: the process
outlives the service and the `hc` core, and `hc` keeps its exit code, signal,
reason, and finish time for 24 hours or until 500 finished terminals crowd it
out. Past either, the wake fires as lost with the exit unknown.

- **Foreseen and unforeseen ends:** a command ends by itself (`exited`), is
  stopped at its `timeout_secs` or at a deadline, is killed by a cancel — no
  firing, because the cancel Record is the trace — or is lost with its holder
  (`holder_lost`). A stop is persisted before it is sent. An occurrence whose
  command was still running when its timeout elapsed — judged by its start,
  its timeout, and the finish hc reports, on the tick and after a restart
  alike — ends as a timeout however the command later ended, and the firing
  says what the evidence shows: that the stop landed (`killed (timeout)`,
  which only hc's own `killed` says), that the command exited on its own
  (`exited N …, past the timeout`), that it ended by a signal the stop does
  not account for, or that how it ended is unconfirmed. The `when` gate is
  not consulted for it; a check that finished before its timeout elapsed
  keeps its own outcome, and the gate applies. Every end that fires reports
  the exit code; a loss fires with the exit code unknown and never a guess.
- **One foreground program:** the reported exit is that of the program
  Tearoom started. A script that hands its work to a detached child and
  returns reports only its own exit, and `terminal.kill` cannot reach such
  grandchildren. The Bot briefing says so.
- **Output:** the last 20 lines travel in the firing; the full output stays in
  the terminal's scrollback while `hc` retains it. A command whose output must
  outlive that writes it under `rooms/<id>/files/`.
- **Limits:** sixteen open wakes per Room, refused at the cap when written —
  a replacement takes no new slot, the count is by net increase; at most four
  commands run per Room, and a command due while four run waits for a free
  slot on a later tick.

## How a wake closes

Each way a wake closes is evidenced by a Record or derived from durable facts,
as the list says. None is re-decided against a later roster, so no plan comes
back to life when a Bot is removed and added again.

- By firing, once nothing is left: a command wait, a one-shot, a `once` check.
  The firing Record is the evidence; the closure has no Record of its own —
  that this firing ends the wake is derived from the plan's one-firing-left
  life (`once` turns a recurring check into such a wait).
- At `until`: a wait ends with a final `deadline` firing, which is the
  evidence; a routine closes silently — derived from the plan (`until`
  passed), with no Record of its own.
- By the task: a `delivered` or `canceled` progress Record closes the Room's
  one-shot waits, as it clears asks; recurring wakes are routines and keep
  running. The progress Record is the evidence.
- By cancel: a Record whose `reply_to` names the wake and that sets
  `"cancel": true` closes it and kills its running command, and wakes nobody —
  the cancel Record is the trace. Ending something that owns a process is an
  explicit act: a plain reply to a wake Record never ends it, so a Bot can
  discuss a wake by quoting its seq instead of killing it by accident. `send`
  refuses a cancel from anyone but the owner or a Bot on the Room's roster, and
  one that names anything but an open wake of the same Room; the projection
  then trusts the Record. A cancel that also carries a new `wake` clause
  supersedes the old wake in one Record — that is what editing a wake is.
- With its Room: deleting the Room ends its wakes and their commands —
  derived, not recorded: the Room and its Records are gone together, so the
  closure is read from the Room's absence.
- Without a recipient: a wake whose `to` names nobody on the roster is
  **dormant**. It launches nothing, and it is never closed by a roster change,
  so a Bot removed and added back costs the Room nothing. Its clock still runs:
  `until` and the grace rule end a dormant wait with an unaddressed firing for
  the trace — that firing is the evidence — while a dormant routine skips what
  it misses, and coming back restarts nothing — the anchor is the original
  one. A command already running is not
  killed; it finishes, and its firing reaches whoever is left or nobody. A
  wake outlives its author: it is the recipients' parked attention as much as
  the writer's, and whoever is left may cancel it.

A cleanup owed by a derived closure — a routine's command still out at
`until`, or a Room gone with a command running — is recovered from the same
durable fact, the unfinished `wake_runs` row, so it survives a restart.

`project_open_wakes(records)` is the projection beside `project_open_asks`:
the wake Records with none of those closures, read from Records alone — a
firing only from author `tearoom`, a cancel by its marker, the task's closing
only as `project_progress` reads it. The service keeps its schedule
table in memory, re-derives the open wakes from that projection on every tick,
and rebuilds the table from it at start. What the table decides is persisted
as it is decided — each launch in `wake_runs`, with its end, any recorded
refusal, and whether it was skipped or fired, and how far each wake has run in
`wake_progress` — so a restart reaches the same decision instead of a new one:
a skipped check is never re-judged lost, and a firing already written is never
written twice. A launch has exactly three outcomes, by what the error can
prove. **Refused** — hc's own parameter refusal (`invalid_params`,
`invalid_template`) or a client-side failure that can never succeed — records
the refusal and its reason on the row before the `failed` firing goes out, and
that occurrence is never launched again. **Unreachable** (`Connect`,
`Startup`: the request never reached hc) is the one outcome that deletes the
intent, so the next tick may retry. **Unconfirmed** — everything else, an EOF
or a persistence error answered after the terminal was already created
included — keeps the row and never resends: a terminal hc did start is adopted
by its labels, and a terminal is trusted only when its `tearoom.wake.*` labels
match the row in question — the name is per occurrence, and a row keeps the
name its launch used. With no matching terminal past a short grace the
occurrence's outcome is reported lost and the row settled — reporting never
ends the responsibility
for what the occurrence started. A stop past `timeout_secs` persists its
intent on the row before the kill is sent, and the firing follows the
termination evidence — the intent alone is never worded as a kill. At `until`
one ending rule serves tick and restart alike: a command that ended after
`until`, or whose end is unknown, yields `deadline`; one that ended at or
before it yields its own outcome. A wake that left the projection is closed
and its command stopped by its observed address — which is also how Room
deletion ends its wakes, with no hook of their own; the cleanup pass over the
unfinished `wake_runs` rows runs on every tick, not only at start, so a kill
that fails, or a command outlived by its closure, is retried from the rows
until the terminal is confirmed gone. Beneath both passes stands one rule: a
wake terminal may live only while an unfinished run row claims its
occurrence. A sweep at every start and at least every ten seconds stops any
wake terminal no unfinished row claims — killed if live, removed if finished,
nothing recorded, its outcome having been reported already — so a terminal
that registers late is stopped while the service is active, or on its next
activation. A dormant wake launches nothing and fires only its
own end. A routine whose `until` has passed leaves `openWakes` and the Room's
cap at once, and the scheduler closes it on its next tick.

## Waiting tasks

A wait and its task's state stay tied, so lists stay truthful without asking
the Agent to record anything. A task Room whose recorded progress is
`in_progress` and which holds a wake with one firing left (a command wait,
`at`/`in`, or a `once` check) and a recipient on the roster projects as
`waiting`, with `waiting_on` taken from the earliest such wake's `text`. The
projection today skips every
`tearoom`-authored Record; a `wake_event` firing is the one exception it reads,
because resuming a `waiting` Room is the purpose of a firing. Recurring wakes
are routines, not waits, and never imply `waiting`; a dormant wake waits on
nobody, so neither does it.

## What Bots are told

The Bot briefing ([skill.txt](../../src/skill.txt), `bot_home.rs`) gains one
rule, in Orca's words: to wait, leave a wake and end the turn; never sleep or
poll inside the panel. It shows the three shapes an Agent needs — hand over a
long command, come back at a time, check until something happens — and the
foreground-program limit above.

## Desktop

An open wake is a card in the Room's thread beside the ask cards: the text,
the schedule in words (`every 10 min, next 09:10`, `at 09:00`,
`running, 02:03`), the last check for a gated one (`09:05, exited 1`), `no
recipient` for a dormant one, and two
actions — **Open terminal** while a command runs, and **Cancel**, which sends
the cancel. Task rows show the implied `waiting` through the existing
stage and `waiting_on`. There is no creation form: the owner and Bots write
wakes from the CLI.

## Boundaries

| Layer | Module | Responsibility |
|---|---|---|
| Application | `src/collab/wakes.rs` | The clause type and its occurrence arithmetic, checked at every step: a plan that leaves the calendar is `None`, never a panic. |
| Application | `src/collab/wake_validation.rs`, `src/collab/wake_payload.rs` | Every refusal the write path can produce: the clause's own rules, and the payload's — a wake is its own Record, a cancel is explicit, the cap. |
| Application | `src/collab/wake_records.rs`, `src/collab/progress.rs` | `project_open_wakes`, read from the Records alone; dormancy; the firing envelope; the implied `waiting`. Pure functions, no processes. |
| Application | `src/collab/dispatch/wakes.rs`, `wake_run.rs`, `wake_settle.rs`, `wake_launch.rs`, `wake_sync.rs`, `wake_reconcile.rs`, `wake_sweep.rs`, `wake_runtime.rs`, `wake_hc.rs`, `wake_view.rs` | The scheduler on the service tick: the tick policy (due, lateness, grace, overlap, slots), the watched side of a command and what an observed end deserves (`wake_settle.rs`), its launch and what follows an unconfirmed one, the tracked state, the restart reconcile, the row-driven cleanup pass, the terminal sweep (`wake_sweep.rs`), the process seam, and its `hc` implementation. `format_wake` in `routing.rs` renders a firing's envelope; `wake_view.rs` assembles the `room show --json` openWakes entry from store facts; `mock_runtime.rs` and `mock_wake.rs` stand in for the runtime and the wake process seam under test. |
| Persistence | `src/store/wake_db.rs`, `src/store/wake_rows.rs` | `wake_runs` — each launch, its end, any recorded refusal, and whether it was skipped or fired — and `wake_progress`, how far each wake has run: what the scheduler needs to reach the same decision after its memory is cleared. `wake_rows.rs` holds the rows' shapes beside `wake_db.rs`'s queries; the plan itself stays in Records. |
| Outside | `src/cli/send_read.rs`, `src/cli/room_info.rs` | Check a wake, a cancel, and the reserved types on write; report `openWakes` beside `openAsks` on read. No new command, and the Room delete path needs none: the next tick ends the wakes it orphans. |
| Domain | `src/core.rs` | The reserved event types, beside the reserved author. |
| Outside | `src/hc.rs` | Unchanged: `terminal.run`, `get`, `read`, `kill`, `rm`, `list`. |

The desktop keeps the standing split — reads from the Store, mutations through
the CLI — so it needs a card, a Cancel action, and one new field on the Room
detail.

## Proof plan (E10)

- Unit: validation refusals (including a mixed payload, an uncomputable first
  occurrence, a wake over the cap, and a cancel from an outsider or naming
  something else), the closures of `project_open_wakes` — a user-authored
  `wake_event` is not a firing and a plain reply closes nothing — a dormant
  wake that launches nothing and implies no waiting, occurrence arithmetic
  with anchors, grace, `once`, and the implied `waiting`.
- Mock runtime: launch, fire once per tick, skip on overlap and on a
  non-matching exit, kill on cancel with no firing, end a dormant wait at
  `until` unaddressed, and the three reconciliations at start. Lose the reply
  to an accepted launch, rebuild the scheduler, and check that it adopts the
  terminal for the original occurrence and records one firing without another
  launch. See [Temporal](index.md#open-source-references) for the same failure
  boundary.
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
  pause state** (Orca's `--enabled`). Cancel it and write a new one. Reopen if
  forgotten wakes accumulate.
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
