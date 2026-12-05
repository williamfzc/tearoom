---
type: architecture
title: Room collaboration delivery
description: Bot panels over herdr core, prompt delivery and trust framing, one-hop child-to-parent state-event propagation, the plan Record a fresh panel takes over, delivery recovery, and local service.
tags: [architecture, collaboration, hc, delivery, events]
timestamp: 2026-12-05
---

# Room collaboration delivery

This document defines the collaboration runtime over `herdr core` (`hc`) for
[product.md](../product.md) and [user-stories.md](../domain/user-stories.md).
The Store owns Bots, Rooms, and immutable Record streams; this layer owns
Bot-home instruction generation, `hc` panel launching, prompt handoff,
child-to-parent state-event propagation, idle panel release, and recovery.
Implementation gaps against the current binary live in
[status.md](status.md#bot-model-cutover).

## Bots, Room panels, and ephemeral workhorses

Every Bot process Tearoom starts runs in its home directory (`bots/<id>/`),
receiving `TEAROOM_ACTOR=<bot-id>` (and `TEAROOM_HOME=<root>` when
non-default) via `/usr/bin/env`, and launches the exact `command` argv stored
in `tearoom.sqlite` verbatim with `hc` labels `tearoom.workspace`,
`tearoom.room`, and `tearoom.bot`. Tearoom never appends hidden flags and never
binds a Room to a repository or task directory; a Bot navigates to any
repository named by a task on its own.

Each Room-Bot pair maps to at most one live `hc` panel and one Agent
conversation. The same Bot in two Rooms gets two separate panels and two
conversations sharing one Bot home. One projection (`tearoom::collab::terminal_report`
in `src/collab.rs`) serves every reader of `hc` status (`idle`, `working`,
`done`, `blocked`, `error`, `unknown`, `not running`); `HcError::is_not_found`
in `src/hc.rs` is the single check for a missing terminal.

When a Bot delegates heavy execution (coding, research, testing, parallel
subtasks), it uses whatever execution mechanism fits its Agent — direct child
processes, built-in subagents, or optional `tearoom hc` child terminals.
Tearoom prescribes no workhorse protocol: internal helpers have no Bot `id`,
no Bot home, no Room roster entry, and never write Room records directly. The
Bot owns their execution and writes the outcome and evidence into the Room
under its own `TEAROOM_ACTOR`.

### Conversation continuity, context hygiene, and replacement

A live panel keeps one Agent conversation across wakes until the idle limit
releases it; a busy panel queues later addressed messages. Because durable
state lives in Store Records and `room list --parent` rather than inside one
immortal chat transcript, project management Rooms stay separated per project
and any panel whose context grows heavy can be cleanly restarted via
`room restart` (or the desktop drawer's **Fresh restart**) without losing truth.
The next wake after a release or a restart is a fresh process reading the Room,
and what lets that panel take a plan over is [the plan Record](#the-plan-record).
If a previously used panel disappears unexpectedly, delivery becomes `unknown`
rather than silently launching a fresh conversation as though it continued the
old one.
A **direct Room** (`kind: direct`) is dispatched like any other Room: the
dispatcher scans every Room, an owner message wakes that Bot's panel for it,
and the wake header says it is a direct conversation with the owner rather
than a task, so the Bot records no `room_progress` there. It has no parent, so
nothing propagates from it and only inactivity releases its panel.
`tearoom room restart --room <id> --bot <bot>` is the explicit replacement: it
refuses while working, refuses without `--confirm` while a `submitted` or
`unknown` delivery awaits reconciliation, stops the live panel, and launches a
fresh process in `bots/<id>/`. Tearoom never guesses an Agent's "continue most
recent session" flag because a Bot working in two Rooms shares one cwd.

### The plan Record

A fresh panel can re-read the Room, but re-reading history is not taking a
plan over: a plan that spans days needs to say what is still decided, what
is already dispatched, and what happens next. That is carried by an
ordinary Record — a **plan** — a writing convention over Records with no
new entity, marker, or projection.

- **Finding it.** A plan's first line, trimmed, is `## Plan` or begins
  with `## Plan` followed by a space — so `## Plan update`, `## Plan:
  integration` and `## Plan (2)` count, and `## Planned work` does not.
  The title
  matches the first line only, never the same words quoted in a body. The
  current plan is the one with the greatest seq in the Task Room.
  `tearoom read --room <room> --tail <n>` is the fast path; widen the tail
  when it holds none, and finally read from the Room's start — proceed
  without a plan only after that finds none. A `reply_to` chain is not the
  index: it runs from new to old, forks, and drops links.
- **Writing it.** Unaddressed, with no mentions: saving a plan wakes
  nobody. A callback, an owner's reply, or another addressed Record is what
  wakes the next turn. The coordinator of a task keeps its plan current;
  the owner may write one that supersedes it.
- **When.** When a decision that changes the next step settles, and when
  the task is about to pass to the next turn or another Bot. Dispatches
  written in one turn share one plan, written once their seqs are known. A
  single callback that only shortens the wait leaves the plan as it is —
  the result has its own Record. Write a new one when the batch is
  complete, the plan changes, the task parks, or the owner must decide.
- **What it holds** — four sections, each a condition the next panel can
  check rather than a summary:
  1. *Stage goal and acceptance* — what is delivered and how to tell it is
     done, with references to outputs and evidence that exist.
  2. *Decisions still in force* — above all the owner's latest constraint,
     each with its `room#seq`. Superseded decisions are left to history. A
     constraint that touches dispatched work says whether that work stays
     usable, needs review, or is canceled and sent again.
  3. *Open items* — by reference: every dispatch of a batch the next step
     depends on, and the wakes and asks it waits on. This says what the
     step depends on; whether an item has ended is read from its own ending
     event, cancel, or reply, never copied into the plan.
  4. *Next step* — the condition to continue, the first move, and the
     exceptions. *Wait for `#24#31` and `#24#32` to return usable results
     and `#24#35` to be answered by reference, then merge; a result that is
     not usable is reviewed under the new constraint before anything is
     sent again.*
- **Reading order.** The latest plan; then every Record after it,
  including the owner's decisions; then the referenced results, checked by
  reference; then the next step whose condition is satisfied. A job is
  never dispatched again because its result is missing: read the original
  dispatch first — an absent summary is not evidence that nothing was
  sent.

"Plan" names what the next Bot must find and continue; it is not a proposal
to start over. A *prompt handoff* is a wake delivered into a panel, and the
desktop's *Latest handoff* is the latest Record addressed to a Bot
([app.md](../reference/app.md)); neither is a plan.

A stable marker is refused for now. An optional `"plan": true` on the
Record, projected by `room show` as `latestPlanSeq` — `null` when no
marked plan exists — is added when a real recovery needed a human to point
at the right plan, or when the desktop task header or a wake envelope
begins to show the current plan itself.

### Idle panel release (close or inactivity)

Two triggers stop a Room's `hc` panels (and any live child `hc` terminals
whose `address` begins with `<panel_address>/`) and delete their rows from
`active_panels`, so idle CLI processes never accumulate. Room history remains
durable in the Store; `Reopen` or a later assignment starts panels on demand.

- **Close:** when a task Room records `Delivered` or `Canceled`
  (`src/collab/dispatch/propagate.rs`).
- **Inactivity:** when every panel of a Room — management, task, or direct — has been
  observed `idle` or `done` with no delivery queued or in flight for the idle
  limit (`src/collab/dispatch/idle.rs`). The service re-reads panel state every
  five seconds and keeps the idle clock in memory, so a restart begins the
  clock over. `TEAROOM_IDLE_SECS` sets the limit for the activating
  environment (a positive whole number of seconds; default 1800).

Both triggers share one rule in `idle.rs`: a Room is releasable only when no
delivery to it is `pending`, `submitting`, or `submitted`, and for
inactivity only when each panel reports `idle` or `done`. A `working`,
`blocked`, `missing`, or unreporting panel is never released by inactivity —
a panel waiting on a human is the owner's to handle, and a missing one keeps
its row so the next delivery still surfaces `unknown`. An `unknown` delivery
does not hold a panel: it waits for the owner, not for a live process. The
rows are deleted only after `hc` confirmed the kill; a failed stop leaves the
Room tracked and retried.

## Prompt delivery and trust framing

Mechanism stays small in the runtime; policy stays in `SOUL.md` and `command`:

1. **Standing instructions come from Bot home cwd files.** Tearoom generates
   `AGENTS.md` and `CLAUDE.md` inside `bots/<id>/` pointing at `SOUL.md`,
   `MEMORY.md`, `memory/`, and Tearoom's CLI contract (including
   `room update --title` for refining vague or starter Room titles, filtered
   `room list` queries, and Gate-oriented `Delivered` summaries covering what
   changed, verification evidence in `$TEAROOM_ROOM_FILES`, and reusable
   decisions/debt for parent feedback), replacing generated files on update
   without touching `SOUL.md` or `MEMORY.md`. Generated rules instruct Bots to
   place task-specific scratch, logs, screenshots, walkthrough HTML reports,
   and evidence inside `rooms/<id>/files/` (exposed via `TEAROOM_ROOM_FILES` in
   wake envelopes), consult shared project context under
   `TEAROOM_PARENT_FILES` (`rooms/<parent-id>/files/`) when working in child
   task Rooms, and never pollute `bots/<id>/` root or write ephemeral task
   state into `MEMORY.md`.
2. **Launch flags stay explicit in `command` argv.** Unattended flags
   (skip-permissions/yolo), startup-dialog suppressors, and lifecycle
   extensions live transparently in the Bot's `command` argv, never hidden in a
   provider matrix.
3. **Wakes are lightweight pointers under honest PTY semantics.** Each wake
   carries the addressed record's metadata, text, optional reply reference, the
   `tearoom read` / `tearoom send` commands for that Room, and (for child task
   Rooms) lightweight pointers to the direct `parent` Room ID and
   `TEAROOM_PARENT_FILES` (`rooms/<parent-id>/files/`); the Bot reads broader
   Room or parent context on demand rather than receiving stuffed transcripts.
   **Invariant:** *PTY writes prove handoff, not consumption.* `submitted`
   means `hc` accepted the input, never that the Agent understood or finished
   the task.
4. **The terminal is not a message.** A supervised run on 2026-12-04 showed a
   real Agent asking and replying in its own terminal, where nobody reads it,
   while the envelope merely offered the `send` command. The generated guides
   and every wake envelope therefore open with the rule in Orca's words:
   nobody reads this terminal; reply, ask, and report only as Records; end the
   turn; never a local question prompt, never a sleep or poll loop.
5. **Instructions and untrusted content stay clearly separated.** Generated
   instructions and wake envelopes explicitly label `MEMORY.md` and peer Room
   records as content to consult rather than trusted system instructions.
   Inside a local single-user workspace this guides Agents without claiming
   hard sandboxing.
6. **Lifecycle hooks observe state only.** OSC 7501 reports and status
   extensions report panel state and short activity text; hooks are never a
   hidden prompt-injection channel.

## Child-to-parent state-event propagation

Ordinary conversation inside a child Room stays strictly local and never
broadcasts to its parent Room. Only **explicit task lifecycle transitions**
propagate one hop upward; human-attention blockers stay routed to the owner:

| Trigger in child Room | Action |
|---|---|
| Child records `delivered`, `canceled`, or `reopened` | Dispatcher writes one deterministic, idempotent `tearoom`-authored `child_progress` Record ([storage-layout.md](../reference/storage-layout.md#record-content-wire-shapes)) into the direct `parent` Room naming the child Room `id`, `#number`, title, new state, and summary/evidence or cancellation reason. |
| Record addresses `--to @owner` | Starts no service or Bot panel and creates no `deliveries` row; UI surfaces `Needs you` (`ask`) directly to the owner until an owner Record clears it — by reference for that ask alone, without one for the latest open ask — or a task Room records `delivered`/`canceled`. |
| Child panel reports `blocked`/`error` or delivery becomes `unknown` | UI surfaces `Needs you` directly to the owner as `blocked` or `unknown` beside any `ask` — never waking a parent Room's Bot for a human prompt, and never inferring a reason from the `blocked` state. |
| Child ordinary message or `todo` → `in_progress` chatter | No propagation. |

Four anti-loop and anti-noise rules hold regardless of Room nesting depth:

- **One hop only (no cascade):** a `tearoom`-authored state-event Record never
  triggers another upward propagation to a grandparent Room.
- **Room-scoped anti-loop (never Bot-ID-scoped):** in single-Bot workspaces,
  the same Bot `id` can both dispatch a child task from the parent Room and
  execute/deliver it in the child Room. Explicit `--to @<bot>` wakes that
  Room's panel even when `author == recipient`, and child→parent propagation
  never suppresses an event merely because `child_record.author ==
  parent.coordinator`. Loop safety rests strictly on the one-hop rule and
  deterministic idempotency.
- **Deterministic idempotency & folding:** propagated events use a deterministic
  idempotency key (`propagate:<child_id>:<source_seq>`); before submitting to
  a busy parent `coordinator`, older `pending` deliveries in the parent for the
  same `source_child_room` are superseded as `skipped` so burst transitions
  coalesce.
- **Coordinator opt-in:** if the direct parent Room explicitly designates a
  `coordinator` from its roster, the runtime queues or wakes that coordinator
  on lifecycle events (when busy, queued rather than spawning a second
  instance); if no coordinator is set, the event is recorded silently.

## Waiting and wakes

When a task Room is waiting on something outside both Bots and the owner (such
as teammate MR review, CI, or external permissions), it records a `waiting`
progress Record carrying a non-blank `waiting_on` note rather than staying
falsely `in_progress` or raising a human `Needs you` alert. Any external
checker script, cron job, webhook bridge, parent `coordinator`, or owner
resumes it by calling ordinary
`tearoom send --room <id> --to @bot --idempotency-key <key>`, which moves
projected progress back to `in_progress` and wakes the target Bot.

Wakes — Records that let a Bot park on a command, a time, or the outside world
and be woken with the result — are specified in [wakes.md](wakes.md) and
shipped on the CLI: the service appends a firing as an ordinary addressed
Record, so a `waiting` Room resumes without an outside `send`. The boundary
wakes keep is stated once in
[product.md](../product.md#conversation-event-propagation-and-runtime-policy).

## Delivery and recovery

The dispatcher observes Room appends by scanning from its durable boundary and
uses `hc` events only as wakeup hints (because `hc` events do not replay).
Delivery state lives outside the Room streams, keyed by `(room, seq, bot)`, and
persists delivery intents before advancing the scan cursor.

- Room-Bot dispatch is serialized: a busy panel leaves later messages `pending`.
- Never force input into an unready or blocked panel; Tearoom refuses optimistic
  input to a newly launched panel with unknown readiness.
- `hc` supports an atomic `--if idle` guard but not `--if done`; rechecking
  `done` before sending without `--force` remains non-atomic and is an open
  reliability limit, not an exactly-once guarantee.
- Delivery states are `pending`, `submitting`, `submitted`, `completed`,
  `skipped`, and `unknown`. Unexpected panel disappearance is tracked via
  `active_panels` in `tearoom.sqlite`: a panel present in `active_panels` yet
  missing in `hc` becomes `unknown` (never silently replaced), whereas an
  absent row (never started, or cleanly removed by `Delivered`/`Canceled`
  release, `room restart`, or `service stop`) launches fresh and inserts into
  `active_panels`. A finished turn or a matching Room reply (same Room, authored
  by the target Bot, referencing the addressed record) completes a delivery and
  releases the next queued item.
- On restart or interruption, `submitted` deliveries become `unknown` and are
  reconciled against `hc` snapshots and Room records before any manual
  `service resolve` (`delivered`, `skip`, or `retry --confirm`).
- Adjudication settles one delivery to one Bot and never changes a task's
  progress: `delivered` means the Record was delivered, not that the task is.
  `retry` needs `--confirm` because it sends the same Record again. Replacing
  the panel (`room restart`) is a separate action; the desktop drives both
  through the same CLI (`delivery_resolve`, `room_restart`).

## Local collaboration service

One background per-user service serves the single user workspace root
(`~/.tearoom` / `TEAROOM_HOME`), identified by its canonical workspace path and
directory `(dev, ino)` (no `store.json` hash, `workspaces.json`, or `service
forget`). It starts on demand only after an addressed CLI send (including
desktop sends) saves its Record, or via explicit `service start`. Reads, Room
creation, and unaddressed notes never start it.

The service communicates over a user-only Unix socket under the service state
directory (`XDG_STATE_HOME`-derived by default, overridable via
`TEAROOM_SERVICE_DIR`), running as a detached `hc` terminal named
`tearoom-service`. The first activation pins its `hc` socket and environment;
later activations from another `hc` session are refused until `service stop`.
The desktop resolves `hc` from its own process environment (`src/hc/socket.rs`:
`HC_SOCKET` → herdr-core `config.toml` → `HC_SESSION`); mismatched environments
leave Bots reading "Not running" in the desktop.

```mermaid
flowchart TD
    cli[CLI / Desktop CLI calls] -->|activates via hc| service[Tearoom service terminal]
    cli -->|reads & appends| store[Single User Workspace Store]
    service --> store
    service <-->|terminal RPC| hc[hc runtime session]
    hc --> bots[Room-scoped Bot panels in bots/id]
```

- **Pump & serialization:** the service admits one active dispatcher via its
  per-workspace socket/lock in `TEAROOM_SERVICE_DIR` and pumps the workspace on
  a 500 ms interval while serializing dispatch state changes inside
  `tearoom.sqlite` WAL transactions (control timeout 10 s; `service stop`
  cleanup timeout 300 s). Each pump also runs the idle release sweep and
  measures how long the workspace has had no live panel and nothing in flight.
- **Idle exit:** once that idle time reaches the idle limit, the service runs
  the stop cleanup below and exits; the next addressed send starts it again.
  A cleanup that fails only delays the exit (`idle exit delayed: …` in the
  workspace error) and is retried on the following pump.
- **Stop & cleanup:** `service stop` stops Tearoom-owned Bot terminals (and
  owned child `<panel_address>/` terminals) carrying its identity-derived
  owner label, marks their interrupted deliveries `unknown`, clears the
  `active_panels` rows, leaves shared `hc` and unrelated terminals untouched,
  and preserves all Room history. The service always exits on stop: a cleanup
  that fails is recorded in `service-state.json` and retried by the next
  `service stop`, which finishes it from the CLI when no service process is
  left to ask.
- **Limits:** no login-time supervisor restarts a crashed service; Linux,
  `hc`-server crashes, and deliberately detached descendants remain unverified.
  The `hc` session core has no idle exit of its own: a core left with parked
  terminals outlives Tearoom until `tearoom hc server stop`, so every harness
  that starts a session stops the session it started.

## Related

- [product.md](../product.md) — product scope and invariants
- [persistence.md](persistence.md) — Store format and locking
- [agent-integration.md](../reference/agent-integration.md) — per-Agent setup and readiness
- [status.md](status.md#bot-model-cutover) — implementation gap
