---
type: domain
title: Collaboration journeys
description: The seven user-facing journeys (S1–S7) and acceptance criteria for Bots, ephemeral workhorses, project management Rooms, task Rooms, and hc delivery.
tags: [user-stories, collaboration, acceptance]
timestamp: 2026-11-30
---

# Collaboration journeys

These seven journeys define how the owner and Bots use Tearoom end to end.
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
  owner confirms (no silent auto-generated Bots). Once the first Bot is saved,
  Tearoom ensures the default `General` top-level management Room exists with
  that Bot on its roster.
- Each Bot has an immutable `id` (`bots/<id>/`) and fully editable `name`,
  `SOUL.md` (first paragraph shown as its purpose), `agent`, full `command`
  argv (prefilled with unattended presets such as skip-permissions/yolo flags),
  optional `model`, and `device` (`local` today). Renaming a Bot updates its
  display name and `@name` address without breaking past records or Room
  rosters.
- Tearoom keeps generated cwd instruction files (`AGENTS.md`, `CLAUDE.md`)
  inside `bots/<id>/` pointing at `SOUL.md`, `MEMORY.md`, and Tearoom CLI
  conventions without overwriting `SOUL.md` or `MEMORY.md`. Generated guidance
  keeps task-specific scratch out of `MEMORY.md` so parallel tasks do not
  overwrite long-term notes.
- Selecting a Bot in the desktop opens its **Bot Status** page showing its
  live active-work count and every task Room it belongs to grouped by status
  (`Needs you`, `In progress`, `Waiting`, `To do`, `Delivered`), plus a
  **Files & Config** tab for `bot.json`, `SOUL.md`, `MEMORY.md`, and `memory/`.
- Changing launch fields affects only newly started panels; missing or
  unavailable executables are reported clearly rather than silently substituted.

## S2: Organize projects in management Rooms and break out child tasks

**When** the owner works across distinct workstreams (for example different
products, research tracks, or personal work), **they can** keep a top-level
management Room per project (plus the default `General` fallback), break
concrete work into child task Rooms underneath, and receive task-lifecycle
summaries without child chatter polluting the management Room.

**Accept when:**

- The owner can create top-level management Rooms (each staffed with at least
  one Bot and an optional `coordinator`) and view each project's child task
  list (`Active` / `History`) directly beneath it — with no Git repository or
  directory binding.
- From a management Room, a Bot can list child task Rooms
  (`room list --parent <id>`), create a child task Room staffed with chosen
  Bots, and send its first addressed assignment through the CLI.
- Ordinary discussion inside a child task Room stays strictly local and never
  appears in the parent management Room.
- When a child task Room explicitly records `Delivered` or `Reopened`, the
  runtime writes one deterministic, coalesced `tearoom`-authored state event
  into the direct parent Room (never cascading further upward) and wakes the
  parent's `coordinator` if one is designated.

## S3: Start and deliver a task with one Bot

**When** the owner creates a task Room under a project and assigns it to a Bot,
**that Bot can** run in its own home directory, navigate to any repository the
task names, optionally delegate heavy execution to its own child processes,
subagents, or `hc` terminals, finish the work with zero human relays, and
reach recorded acceptance.

**Accept when:**

- Creating a task Room from desktop (`@` Bot selection) or CLI requires at
  least one Bot. **Save as To do** creates the Room and optional first brief
  without waking any Bot and returns a stable Room `id`; **Assign** appends the
  first addressed assignment and moves projected progress to **In progress**.
- The task Room opens as a structured **Task + Comments** view (header with
  title, parent link, progress stage, roster Bots, and initial brief; full-width
  Markdown comments below), so single-Bot parallel execution reads cleanly
  without chat-bubble self-talk.
- The Bot starts in `bots/<id>/` with `TEAROOM_ACTOR=<bot-id>`, reads the Room,
  stores task-scoped scratch and evidence in `rooms/<id>/files/` (keeping
  `bots/<id>/` clean), does the work (using any direct child processes,
  subagents, or optional `tearoom hc` terminals without polluting the Bot
  library or Room roster), and writes signed progress and evidence back to the
  same Room. An explicit `--to @self` assignment from a parent Room wakes the
  Bot's child Room panel normally.
- When work is blocked on an external condition (such as teammate review, CI,
  or another Room finishing), the Bot records `Waiting` with a `waiting_on`
  note and registers a persisted one-shot wake (by time/duration or target
  Room `Delivered`) so the service resumes it reliably without `sleep` polling
  or false `Needs you` noise.
- Recording explicit acceptance with evidence moves the task to **Delivered**,
  stops its idle `hc` panels (along with owned child workhorse terminals), and
  drops any remaining stale one-shot wakes; **History** finds the task by title
  or outcome and jumps directly to the acceptance record even beneath newer
  messages. Recording an explicit **Reopen** returns it to **In progress**.

## S4: Collaborate and review with multiple Bots in one Room

**When** work needs multiple Bots (such as a builder and an independent
reviewer backed by different Agent CLIs), **they can** share one Room stream,
discover who can help, exchange targeted wakes, and complete review/revision
cycles without human relays.

**Accept when:**

- Bots can inspect the Room roster and workspace Bots with their `SOUL.md`
  purposes and `agent` types to choose whom to address.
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

- Each Bot's status pill shows only observed lifecycle/activity states; working
  animations stop when work stops and respect reduced motion.
- `Needs you` surfaces directly to the owner in the UI for a live
  `blocked`/`error` panel or an `unknown` delivery (never waking a parent Bot
  to handle a human prompt) and opens the affected Bot's terminal or Room
  record.
- Clicking a Bot's avatar opens its interactive `hc` terminal drawer (showing
  actual cwd and Git branch when available), lets the owner clear interactive
  prompts, switch between Bots in the Room, and close the drawer without losing
  composer drafts, scroll position, or running Agents.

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
  resolution (`delivered` / `skip` / `retry --confirm`) or `collab restart`,
  never silently repeating uncertain side effects.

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
