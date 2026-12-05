---
type: domain
title: Collaboration journeys
description: The ten user-facing journeys (S1–S10) and acceptance criteria for Bots, ephemeral workhorses, project management Rooms, task Rooms, hc delivery, large-batch orchestration, waiting without a panel, and taking a plan over.
tags: [user-stories, collaboration, acceptance]
timestamp: 2026-12-05
---

# Collaboration journeys

These ten journeys define how the owner and Bots use Tearoom end to end; S10
is specified ahead of the walk that would close it.
[product.md](../product.md) owns product scope and invariants; this document
owns story triggers and observable acceptance criteria;
[evaluations.md](../evaluations.md) owns proof status and hand-run evidence.

## S1: Set up and manage your team of Bots

**When** the owner opens Tearoom for the first time or updates their team,
**they can** create and freely edit global Bots with immutable IDs, mutable
names/configs, persistent homes, and editable `herdr core` launch commands.

**Accept when:**

- On first launch with no Bots, the desktop guides creation of the first Bot
  using locally detected Agents to prefill defaults, saving nothing until the
  owner confirms (no silent auto-generated Bots and no hidden auto-created
  Rooms).
- Each Bot has an immutable `id` (`bots/<id>/`) and fully editable `name`,
  `SOUL.md` (first paragraph shown as its purpose), and full `command` argv
  (prefilled with unattended presets such as skip-permissions/yolo and model
  flags, executed verbatim). Renaming a Bot updates its display name and
  `@name` address without breaking past records or Room rosters.
- Tearoom keeps generated cwd instruction files (`AGENTS.md`, `CLAUDE.md`)
  inside `bots/<id>/` pointing at `SOUL.md`, `MEMORY.md`, and Tearoom CLI
  conventions without overwriting `SOUL.md` or `MEMORY.md`. Generated guidance
  keeps task-specific scratch out of `MEMORY.md` so parallel tasks do not
  overwrite long-term notes.
- Selecting a Bot in the desktop opens its **Bot page** on **Chat**: a direct
  conversation with that Bot in its own direct Room, opened by the first
  message and never listed as a project or a task. A **Needs you** strip on
  top summarises each of its tasks that wait for the owner. **Tasks** shows its
  live active-work count and every task Room it belongs to grouped by status
  (`Needs you`, `In progress`, `Waiting`, `To do`, `Delivered`); **Config**
  edits `name`, `command` argv, `SOUL.md`, `MEMORY.md`, and `memory/`.
- Deleting a Bot that has a direct conversation takes that conversation with
  it, so it asks for confirmation first.
- Changing launch fields affects only newly started panels; missing or
  unavailable executables are reported clearly rather than silently substituted.

## S2: Organize projects in management Rooms and break out child tasks

**When** the owner works across distinct workstreams (for example different
products, research tracks, or personal work), **they can** keep a top-level
management Room per project, break concrete work into child task Rooms
underneath, and receive task-lifecycle summaries without child chatter
polluting the management Room.

**Accept when:**

- The owner can create top-level management Rooms (each staffed with at least
  one Bot and an optional `coordinator`), reference any Room by its short
  workspace `#number` (`#108`), rename any Room inline in desktop or via
  `room update --title`, and filter each project's child task list by status
  (`Needs you`, `In progress`, `Waiting`, `To do`, `Delivered`, `Canceled`),
  `tags`, Bot, and keyword — with no Git repository or directory binding.
- From a management Room, a Bot can list and filter child task Rooms
  (`room list --parent <id> [--status ...] [--tag ...] [--query ...]`), create
  a child task Room staffed with chosen Bots and optional `--tag`s, and send
  its first addressed assignment through the CLI.
- Child task Room wakes include lightweight pointers to the direct `parent`
  Room ID and `TEAROOM_PARENT_FILES` (`rooms/<parent-id>/files/`) so Bots can
  consult shared project context without stuffing parent history into the PTY;
  ordinary discussion inside a child task Room still stays strictly local and
  never appears in the parent management Room.
- When a child task Room explicitly records `Delivered`, `Canceled`, or
  `Reopened`, the runtime writes one deterministic, coalesced
  `tearoom`-authored state event into the direct parent Room (never cascading
  further upward) carrying the summary/reason and wakes the parent's
  `coordinator` if one is designated.

## S3: Start and deliver a task with one Bot

**When** the owner creates a task Room under a project and assigns it to a Bot,
**that Bot can** run in its own home directory, navigate to any repository the
task names, optionally delegate heavy execution to its own child processes,
subagents, or `hc` terminals, finish the work with zero human relays, and
reach recorded acceptance.

**Accept when:**

- Creating a task Room from desktop (`@` Bot selection) or CLI requires at
  least one Bot and accepts an optional title (when omitted with a brief/note,
  derives a starter title from the brief's first line) and optional `tags`;
  both owner and Bots can refine the title later without breaking references.
  **Save as To do** creates the Room and optional first brief without waking
  any Bot and returns a stable Room `id`; **Assign** appends the first
  addressed assignment and moves projected progress to **In progress**.
- The task Room opens as a structured **Task + Comments** view (header with
  inline-editable title, parent link, progress stage, inline tag pills/editor,
  roster Bots, and initial brief; full-width Markdown comments below), so
  single-Bot parallel execution reads cleanly without chat-bubble self-talk.
  The Room menu also offers **Duplicate as sibling task** to spin up a parallel
  comparison/racing task under the same project with another Bot.
- The Bot starts in `bots/<id>/` with `TEAROOM_ACTOR=<bot-id>`, reads the Room,
  stores task-scoped scratch and evidence in `rooms/<id>/files/` (keeping
  `bots/<id>/` clean), does the work (using any direct child processes,
  subagents, or optional `tearoom hc` terminals without polluting the Bot
  library or Room roster), and writes signed progress and evidence back to the
  same Room. An explicit `--to @self` assignment from a parent Room wakes the
  Bot's child Room panel normally.
- When work is blocked on an external condition (such as teammate review, CI,
  or external permissions), the Bot records `Waiting` with a `waiting_on` note;
  any later addressed `tearoom send` (from the owner, a parent coordinator, or
  an external checker script) moves it back to **In progress** and wakes the
  Bot.
- Recording explicit acceptance with evidence moves the task to **Delivered**
  (and recording `--progress canceled` with a reason moves an abandoned task to
  **Canceled** without deleting its history); both stop idle `hc` panels.
  Comment cards render native inline previews for images/videos and one-click
  local previews for `.html` walkthrough files inside `rooms/<id>/files/` so
  the owner can review delivery in under a minute. **History** / status filters
  find tasks by `#number`, title, tag, or outcome and jump directly to the
  acceptance/cancellation record even beneath newer messages. Recording an
  explicit **Reopen** returns either state to **In progress**.

## S4: Collaborate and review with multiple Bots in one Room

**When** work needs multiple Bots (such as a builder and an independent
reviewer backed by different Agent CLIs), **they can** share one Room stream,
discover who can help, exchange targeted wakes, and complete review/revision
cycles without human relays.

**Accept when:**

- Bots can inspect the Room roster and workspace Bots with their `SOUL.md`
  purposes and launch commands to choose whom to address.
- All records in the Room are shared and validated against known authors; only
  explicit `@Bot` addressing wakes that Bot's Room-scoped panel (plain names in
  text never wake). Adding a Bot to the roster wakes nobody; removing the final
  Bot is refused.
- Builder and reviewer run in separate `hc` panels in the same Room; the
  reviewer evaluates shared evidence, requests revisions by addressing the
  builder, and records a pass/fail verdict without the builder certifying its
  own work.
- The same Bot working in two Rooms gets two separate panels and conversations
  sharing one Bot home.

## S5: Inspect live work and intervene without leaving the Room

**When** Bots are working or an Agent hits a trust, sign-in, permission, or
delivery snag, **the owner can** see accurate observed state from the
conversation and intervene directly in the Bot's live terminal.

**Accept when:**

- Each Bot's status pill shows only observed lifecycle/activity states plus
  elapsed/freshness signals (without deriving `Needs you` from silence);
  working animations stop when work stops and respect reduced motion.
- `Needs you` surfaces directly to the owner in the UI under three names,
  each cleared only by its own action, and one task can carry several at once
  (never waking a parent Bot to handle a human prompt): **Needs your answer**
  for an unresolved explicit `--to @owner` ask (cleared by the owner reply that
  references it, or by closing the task), **Blocked terminal** for a live
  `blocked`/`error` panel quoting only what the terminal reported, and
  **Uncertain delivery** for an `unknown` delivery. Lists show the reason and
  open the asking Room record or affected Bot's terminal.
- A structured ask shows its numbered choices inside the task; choosing one (or
  writing an answer) replies by reference, wakes the asking Bot, and leaves the
  answered card in place as a receipt. Several open asks clear one at a time.
- An `unknown` delivery shows an adjudication card scoped to that one delivery
  and Bot: **Mark delivered** (a settled delivery, not a delivered task),
  **Skip**, or **Retry** behind a second explicit confirmation. Replacing the
  panel stays a separate action.
- A delivered task keeps its delivery Record pinned with **Reopen** and
  **Reply**; there is no confirm-delivery step, and only a recorded
  `delivered` is drawn as a delivery.
- Clicking a Bot's avatar opens its interactive `hc` terminal drawer (showing
  actual cwd, Git branch when available, and an explicit **Fresh restart**
  action backed by `room restart`), lets the owner clear interactive prompts,
  switch between Bots in the Room, expand to full screen and back without
  detaching, and close the drawer without losing composer drafts, scroll
  position, or running Agents. A panel that is not running is shown plainly as
  **Not running** with the way to start it again.

## S6: Resume across sessions, Agents, and interruptions

**When** a day passes, an Agent CLI is swapped behind a Bot, or the runtime /
panel stops mid-delivery, **work continues cleanly from durable Room history
without silent data loss or blind duplicate side effects.**

**Accept when:**

- A day later, a new process — optionally a different Agent behind the same
  Bot — reads only the Room and answers the goal, prior work, whether
  acceptance is met, and the next step.
- After a runtime or panel interruption, durable dispatch state reconciles
  Room records against `hc` snapshots before retrying: previously used missing
  panels and interrupted submissions surface as `unknown` for explicit
  resolution (`service resolve`: `delivered` / `skip` / `retry --confirm`) or
  `room restart`, never silently repeating uncertain side effects.
- A panel released after the idle limit is not an interruption: the next
  addressed message starts a fresh process from Room history and is never
  reported `unknown`. Only a panel that disappears unexpectedly with a
  delivery in flight becomes `unknown`.

## S7: External assistant joins a Room from the CLI

**When** the owner coordinates with an external assistant running outside
Tearoom, **they can** copy one join recipe from the Room so that assistant
reads the Room, uses or registers a known Bot identity, updates the roster, and
drives worker Bots while the owner watches in desktop.

**Accept when:**

- The desktop offers one **Copy room link** action per Room whose pasted CLI
  recipe targets that exact Room in the single workspace (carrying
  `TEAROOM_HOME` when a non-default root is active).
- Using only that recipe, the external assistant reads Room history, registers
  or uses a known Bot identity, adjusts the roster, and sends shared or
  addressed records that wake worker Bots identically to desktop assignments.
- Every appended record passes known-author checks and renders in the desktop
  with reply references, progress projections, and delivery states intact.

## S8: Orchestrate large batches of parallel Agents in an orderly way

**When** the owner runs dozens of parallel tasks, shards, or verification runs
across multiple Bots (the core ambition of Tearoom), **they can** fan out work
from management Rooms into structured child task Rooms, monitor high-volume
progress at a glance, intervene only on real exceptions, and keep history and
runtime resources bounded without adding entities beyond Bot, Room, and Record.

**Accept when:**

- **Structured batch fan-out:** from a top-level management Room, the owner or
  a coordinator Bot can split a large workload into many tagged child task Rooms
  (`#N`, normalized `tags`, shared parent brief in `TEAROOM_PARENT_FILES`) and
  dispatch them concurrently across one or more Bots — while each Bot may also
  delegate inner execution to its own private child processes, subagents, or
  `hc` terminals without polluting the Bot library or Room roster.
- **Exception-first triage (`Needs you` stays above the noise):** when 10–100+
  child Rooms exist across `In progress`, `Waiting`, `To do`, `Delivered`, and
  `Canceled`, only unresolved `--to @owner` asks, live `blocked`/`error` panels,
  or `unknown` deliveries rise to the top-level `Needs you` count and section —
  never drowned out by healthy concurrent shards or completed history — and
  each row names its source so the owner knows whether to answer, open the
  terminal, or adjudicate.
- **High-density, scannable views and fast switching:** Bot page and Project
  views group Rooms cleanly by stage with compact, single-line scannable rows
  (status dot, `#number`, title, tags/CLI context, and relative freshness) and
  collapsible history overflow, paired with fast filtering/search across
  `#number`, title, tags, `waiting_on`, and Bot, so the owner can scan 15–20+
  parallel items at once and jump across active Rooms and the coordinator Room
  without losing context.
- **Bounded noise and bounded runtime resources:** ordinary chatter inside each
  child shard Room stays strictly local while only explicit `Delivered`,
  `Canceled`, and `Reopened` transitions propagate one hop (coalesced) to the
  direct parent management Room; idle `hc` panels and owned child terminals
  release automatically on `Delivered` or `Canceled`, or once a Room has been
  idle for the idle limit, so large completed batches and abandoned
  conversations do not leak dozens of idle Agent processes.
- **CLI-driven hygiene and recurring sweeps:** external scripts or scheduled
  coordinator turns can query open/waiting/stalled Rooms (`room list --parent
  --status --tag --query`), normalize titles and tags (`room update`), and
  nudge or resume stalled items (`send --to @bot --idempotency-key <key>`)
  idempotently through the CLI; a recurring wake
  ([wakes.md](../architecture/wakes.md), shipped on the CLI) does the same
  from inside the Room — all without cron syntax or a fourth Tearoom entity.

## S9: Wait without holding a panel, then resume

**When** an Agent's next step depends on something that is not a message — a
binary that runs for hours, a time tomorrow morning, or an event outside
Tearoom — **it can** hand the wait to the Room, let its panel go idle, and be
woken with the result, so a plan spans hours or days without a live process
per Agent and without the owner relaying by hand. Specified in
[wakes.md](../architecture/wakes.md) and shipped on the CLI on 2026-12-04;
the real-Agent walk that would close this story has not run yet.

**Accept when:**

- **Hand over a command:** with one write the Agent leaves a wake — a Record
  naming a command and who to wake — and ends its turn. The Room runs the
  command; the Agent's panel is released on idle as usual and the command
  keeps running.
- **Wake with the result:** when the command ends, the Room holds exactly one
  system Record stating what happened — the exit code, or why it was killed,
  timed out, or lost, how long it ran, and the tail of its output — addressed
  to the Agent, which wakes and continues from Room history. An outcome the
  system could not observe is reported as unknown, never guessed.
- **Come back at a time:** a wake may name a time instead of a command
  ("resume tomorrow at nine") or repeat on an interval; each firing is one
  ordinary addressed Record. Occurrences missed while the service was down
  are caught up at most once or reported as missed, never silently dropped
  and never in bursts.
- **Check without polling by Agent:** a repeating wake runs a command first
  and wakes the Agent only when the exit says something happened.
- **Wait from outside:** an event in another system reaches the Room as a
  blocking command's exit or as an ordinary addressed `tearoom send`;
  Tearoom itself polls no outside system.
- **State stays truthful:** a task parked on a wake shows `Waiting` with the
  wait as its `waiting_on` and is `In progress` again when the firing lands;
  closing the task closes its remaining waits, as it clears its asks.
- **The owner stays in charge:** the Room shows each open wake, its schedule,
  and any running command; one reply to the wake's Record ends it and its
  command. Deleting the Room or the Bot that wrote it ends the wake too.
- **Nothing is left behind:** a service restart reconciles every open wake
  with the process layer, `service stop` ends running commands, and no
  terminal outlives its wake.

## S10: A new panel takes the plan over

**When** a coordinator's panel is replaced mid-plan — it went idle, the
service restarted, the Bot was replaced — **it can** pick the plan up from
the Room alone: find the current plan, read what was decided after it, and
go on under the owner's latest constraint, so a plan spans days and many
panels without the owner restating anything. The convention is specified in
[collaboration.md](../architecture/collaboration.md) (the plan Record) and
taught in the Bot briefing; the walk that would close this story has not
run yet.

**Accept when:**

- **The plan has one current version:** the coordinator writes a plan
  Record — the first line, trimmed, is `## Plan` or begins with `## Plan`
  followed by a space, so `## Plan update`, `## Plan: integration` and
  `## Plan (2)` count, and `## Planned work` does not — whenever a decision
  changes the next step, or it hands the task to the next turn or another
  Bot. The current
  plan is the one with the greatest seq in the Task Room, and saving it
  wakes nobody.
- **A new panel finds the current Plan from the Room alone:** told only
  the Room, a fresh Agent reads the tail and, when the tail holds no
  plan, widens it and finally reads from the Room's start; it finds the
  current plan, reads what came after it including the owner's
  decisions, checks the results the plan references, and states the next
  step and what it is still waiting on — without asking the owner to
  restate anything.
- **The owner's latest constraint wins:** a constraint published after the
  last plan is found by reading the Records after it and is applied. Where
  it touches dispatched work, the next plan says whether that work stays
  usable, needs review, or is canceled and sent again.
- **An answered ask stays answered:** an ask the owner already answered by
  reference is read and applied — the coordinator finds the owner's reply
  to the right ask and does not ask again.
- **A batch is waited on as a batch:** when the next step needs several
  dispatched jobs, the plan names every dispatch of the batch and the
  condition to continue. The first result back does not trigger an early
  integration; the one that completes the batch finds the condition met
  and integrates once.
- **Nothing is repeated:** no job is dispatched twice, the owner answers
  no question twice, and the integration happens once, with a delivery the
  owner can check by reference.
- **A stop is nameable:** when the work stops, the coordinator says what it
  is waiting for or what it could not find, by reference.
