---
type: architecture
title: Dispatches
description: One-shot workers a Bot sends into a task — a dispatch Record, a dedicated worker panel, and one system event that wakes the dispatcher back.
tags: [architecture, dispatch, worker, orchestration]
timestamp: 2026-12-05
---

# Dispatches

**Status: design agreed with Codex on 2026-12-04, in six rounds; not
implemented.** It rides on the machinery [wakes.md](wakes.md) introduces;
[status.md](status.md#bot-model-cutover) carries the gap. The invariant the
review left for the code: only evidence attributable to a worker's own turn
settles it `done` or `empty`; a blocked worker is not a finished one; an
unclear launch is never repeated.

## Why dispatches exist

Today a Bot works in a task through one panel per Room: every message to a Bot
in a Room joins one conversation, queues when the panel is busy, and the panel
lingers until the idle limit. A Bot that wants several things done at once
inside one deliverable has two poor options — model each job as a child task
Room, or spawn subagents inside its own Agent, which Tearoom cannot see and
which hold the Bot's turn until they finish. Neither lets the Bot hand work off
and leave.

A dispatch is the third option, and the way Orca's workers behave: a recorded
assignment that starts a one-shot worker, after which the dispatcher's turn
ends. Workers are cheap and independent because they keep nothing — each is a
fresh process that reads its assignment, works, reports, and exits. The Bot
plans and supervises; the Room holds the truth.

## The rule

A **dispatch** is a Record in a Room carrying a `dispatch` clause. It has no
`mentions`: it never touches the Bot's own panel. It starts one **worker**, and
when that worker is settled the service appends exactly one **dispatch event**
— an addressed Record that wakes the dispatcher back.

```json
{"text": "Implement the parser for this task; tests under files/parser/",
 "dispatch": {"to": ["@pi"]}}
```

| Field | Meaning |
|---|---|
| `to` | The Bot that works: exactly one, on the Room roster. `@self` names the Bot writing the dispatch. |
| `text` | The assignment, the first thing the worker reads. It must be self-contained: the worker starts with no conversation. |

The owner or any rostered Bot writes a dispatch with `tearoom send --json`; it
is validated before it is stored, like a wake, and a refusal exits 1. A Record
is a dispatch or a wake, never both, and `mentions` with `dispatch` is refused.

## The worker

- **One dispatch, one worker, ever.** The worker is a dedicated panel running
  the Bot's `command` exactly as the Bot's own panel does — no per-CLI launch
  table, no one-shot execution mode. Its name derives from workspace, Room,
  Bot, and dispatch seq; it carries the Room label, so closing the task sweeps
  it, plus a `tearoom.dispatch.*` group.
- **The dispatcher is never the worker.** A dispatch never queues behind a
  conversation, and the dispatching Bot may end its turn as soon as it has
  written the dispatch.
- **The worker's first prompt is a dispatch envelope**: the two "nobody reads
  this terminal" lines, the Room, the dispatch Record, the command that reads
  the assignment, the files directory, and two rules — work, then write one
  result and end the turn; if you need a decision, make it your result.
- **The worker signs as its Bot** (`TEAROOM_ACTOR`), so who did the work stays
  answerable from the Records.

## Three facts, three shapes

A dispatch's life turns on three different facts. They never share a shape, so
none of them has to be guessed from a reference or from a Bot's name:

- **A result is explicit, and tagged by the worker's environment.** A worker
  runs with `TEAROOM_WORKER=<room>#<dispatch seq>`, and `tearoom send` tags
  every Record it writes `worker_of` that dispatch. The tag is an attribution
  hint against mistakes, not proof of a panel — every process here is the same
  user's — so the write path does the checking. It refuses a hand-written
  `worker_of`; a tag naming a dispatch that is not open in the same Room; a
  tagged send with `--as`, or one whose author — the run's `TEAROOM_ACTOR` — is
  not that dispatch's Bot; and on a tagged
  Record everything but an ordinary Record and a result — no `mentions`, no
  `cancel`, no `room_progress`, no `wake`, no further dispatch. A worker may
  write work notes as ordinary tagged Records; only
  `tearoom send --room <room> --text "<result>" --result` is a result. Because
  the dispatcher and the worker are often the same Bot, the tag — never the
  author — says which run a Record came from.
- **A cancel is explicit.** Only a Record whose `reply_to` names the dispatch
  and that sets `"cancel": true` closes it, from the owner or a Bot on the
  Room's roster. A plain reply never does: a coordinator may discuss a dispatch
  by quoting its seq without killing the worker by accident. A Record tagged by
  a worker's environment can never cancel, whatever else it carries.
- **The terminal event is the system's.** It is authored by `tearoom`, as
  `child_progress` is, and only the system may write its type.

## Settlement

A dispatch is **settled** once. On each tick the facts below are checked in
this order, and the first that holds settles the dispatch with its ending — so
a cancel already in effect wins over anything the worker did afterwards.
Nothing else settles it: a working or stuck worker never is.

| Order | Ending | Evidence |
|---|---|---|
| 1 | `canceled` | A cancel Record, or the task's `delivered` or `canceled` progress. The worker is stopped. |
| 2 | `lost` | The panel disappeared after its launch was accepted. |
| 3 | `failed`, `done`, or `empty` | The worker's process has exited: `failed` when it exited non-zero and had never started, otherwise `done` with a result and `empty` without one. |
| 4 | `done` or `empty` | Its turn ended — `done` with a result, `empty` without one. |
| 5 | `unconfirmed` | Two minutes after its prompt, the turn has not started and the panel is still live — a bound that does not apply to an Agent known not to report status, whose dispatch ends only by exit or cancel. |

The evidence is herdr-core's, by turn, never by sampling. A worker's prompt is
sent with `terminal.send`, which answers with the **turn** it started and
whether the worker **started** — went `working`, or had already finished that
turn, within five seconds; `null` when the Agent reports no status. The core
counts a turn as ended exactly once: a terminal's turn counter advances when a
working panel stops working or its process exits. So "the turn ended" is a
fact about that turn — the counter past the prompted one — and an idle word
left over from before the prompt is never mistaken for it: until the turn
starts, the core treats idle as the old turn's word. A **start** is evidenced
only by the send's `started`, by a `working` report, or by a tagged Record; an
**end** only by the turn counter or by the exit. A turn that starts and ends
between two ticks still ends `done` or `empty`, never `unconfirmed`; the two
minutes are only the bound on seeing no start at all.

A `blocked` or `error` report is not an ending, though the core's counter
advances there too — stopping work is not finishing. It means the worker is
stuck — on a permission, a question, or a login — and nothing will move until
someone looks: the dispatch stays open, the task shows it like any blocked Bot
panel, and the owner unblocks the worker in its terminal or cancels the
dispatch. From that stuck boundary the followed turn is taken again: only a
turn seen working again and then ending, or the exit, can settle the dispatch
— a stuck worker that merely goes idle settles nothing. An Agent that reports
no status gives the core nothing to follow; its dispatch ends only when its
process exits or it is canceled.

Settlement and a tagged send are each one SQLite transaction, which is what
makes them safe against each other. A tagged send checks that the dispatch is
open and appends, in one commit. Settlement freezes the result (the last valid
result Record, kept as `result_seq`), appends the terminal event under key
`dispatch:{room}:{seq}`, and marks the run settled, in one commit — so a result
is either inside the freeze or refused, none lands after it, and there is no
half-settled run to recover from. From then on every tagged Record for that
dispatch is refused, so a late worker can neither rewrite a result nor earn a
second callback. `unconfirmed` leaves its panel alone — it may be blocked on
something only the owner can see — and says so in the event; the Room's idle
clock releases it.

## The callback

Settlement writes exactly one system event, addressed to the dispatching Bot:

```json
{"type": "dispatch_event", "source_seq": 14, "mentions": ["<dispatcher>"],
 "text": "Worker @pi finished: parser implemented, 9 tests under files/parser/",
 "dispatch_event": {"ending": "done", "result_seq": 17, "duration_ms": 184000}}
```

The guarantee is precise: one terminal event per dispatch, under any
interleaving of tick, restart, and replay; one delivery intent when the
dispatcher is an eligible recipient, otherwise zero — when the owner
dispatched, when the task has already closed, or when the dispatching Bot has
left the roster. The event is still recorded then; nobody is woken for a job
nobody is waiting on. What is not promised is that an external Agent consumes
the event exactly once — that stays what every delivery is.

## Lifecycle

- **Slots.** A written dispatch waits as `pending` until a worker slot is free:
  eight workers per Room, eight per Bot, sixteen per workspace. Over the cap it
  waits; it is never refused.
- **Launch.** The intent is persisted first, in a `worker_runs` runtime table
  beside `wake_runs`, and the panel's name derives from the dispatch, so a run
  has one stable identity. A launch the runtime refuses is `failed` at once. A
  restart never launches; it reconciles by that name — a live or finished panel
  is adopted with its evidence and its release time intact, an accepted run
  whose panel is gone is `lost`, and an intent with no panel under its name is
  `unconfirmed`: it may have started and been reclaimed, so it is neither
  reported as a failure nor started again. The intent to prompt is persisted
  before the text goes in and the returned turn after it, with when a start was
  first evidenced; no restart resets any of it. A run found mid-prompt at a
  restart is never resent — its text may or may not have gone in, and its turn
  was never saved: a panel already working is followed from the turn it is in,
  and any other is `unconfirmed`.
- **Release.** A settled worker is released two minutes after its settlement,
  and never while it still works. `canceled` and `lost` release at once;
  `unconfirmed` is left to the Room's idle clock. A working worker is never
  released by the Room's idle clock.
- **Cancel.** A Record from the owner or any rostered Bot with `reply_to` naming
  the dispatch and `"cancel": true` stops the worker; the event says
  `canceled`.
- **With the task.** A `delivered` or `canceled` progress Record stops the
  Room's workers; each is settled `canceled`.
- **Service lifetime.** A pending or running worker is in-flight work, so the
  service does not idle-exit.

## What Bots are told

To get parallel work done inside a task: plan, write one dispatch per job,
end the turn, and let the events wake you. A dispatch earns its keep when a
job must outlive the turn, leave a visible result, or call back; a search
or a short analysis that fits in this turn stays in your own panel or in
your Agent's own subagents, which Tearoom does not record. A brief names
the artifact paths the worker owns or a worktree of its own — a fresh panel
isolates the conversation, not the working directory — and a job whose
boundary cannot be written that way runs in sequence. One dispatch ends in
one event, so a wake beside it would re-ask what the event already says:
leave one only for a time commitment, a decision the owner must make, or a
timeout of your own. To stop a worker, cancel it explicitly. Never wait by
polling. Keep the [plan](collaboration.md#the-plan-record) current: a
callback may land on a fresh panel, and the plan is how it knows what the
result completes and what is still outstanding.

## Rooms, wakes, dispatches

- A child task Room is a separate deliverable with its own lifecycle. A
  dispatch is a job inside one deliverable and has no lifecycle of its own to
  project — only the worker's state, which is runtime bookkeeping.
- A wake waits on time or on a command; a dispatch runs an Agent worker. A
  wake ends in a firing, a dispatch in an event. Both persist the launch intent
  first, run in a terminal of their own, reconcile after a restart, and end
  exactly once.
- A firing resumes a `waiting` task, because the task was waiting on it. A
  dispatch event does not touch the task's stage: a worker finishing is a
  return to the dispatcher, not the task unblocking or delivering.

## What it replaces

- Private subagents as the way a Bot parallelizes. They remain possible and
  remain invisible; a dispatch is the recorded alternative.
- Modeling each job inside one deliverable as a child task Room.

## Refused here, with reopening conditions

- **A follow-up to the same worker** (Orca reuses a settled worker's terminal
  within its grace). Write a new dispatch. Reopen if re-briefing costs more
  than the worker's context was worth.
- **A worker timeout.** Cancel it. Reopen if hung workers accumulate.
- **Fan-out sugar** (a count or a list of briefs in one Record). One Record per
  job keeps each assignment addressable. Reopen on friction.
- **Several Bots in one dispatch.** One worker per Record.
- **A per-CLI launch table or a one-shot execution mode.** The worker runs the
  Bot's `command`, as every panel does.

## Proof plan

Story S8 gains the dispatch journey and its evaluation follows: a coordinator
Bot dispatches several workers inside one task, ends its turn, and is woken
once per worker; a worker that writes no result ends `empty`; one killed panel
ends `lost`; a cancel and a task closing each end `canceled`; a plain reply
cancels nothing; a worker's tagged Record can neither address the dispatcher
nor change the task; an idle word left over from before the prompt settles
nothing; a stuck worker is never settled, and one that goes stuck and then
idle without working again settles nothing; a run interrupted mid-prompt is
never resent; a result sent at the instant of
settlement is either inside the freeze or refused; a restart adopts a panel by
its name, never launches twice, and reports a vanished intent as
`unconfirmed`; no worker panel outlives its dispatch.

For callback recovery, stop the service after settlement commits and before
the delivery pump scans the terminal event. After restart, verify that the
original event and its frozen `result_seq` are unchanged, the event creates
one delivery intent for the eligible dispatching Bot, and subsequent scans
create no duplicate. Run the case with an ineligible dispatcher as well and
assert zero delivery intents. See [Restate](index.md#open-source-references)
for journaled handoffs and results.
