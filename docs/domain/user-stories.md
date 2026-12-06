---
type: domain
title: Collaboration journeys
description: The ten user-facing journeys (S1–S10) and acceptance criteria for Bots, Projects, Tasks, Workers, push-hook delivery, Wakes, and Plan takeover.
tags: [user-stories, collaboration, acceptance]
timestamp: 2026-12-05
---

# Collaboration journeys

These ten journeys define how the owner, Bots, and Workers use Tearoom end to
end. [product.md](../product.md) owns product scope and invariants; this
document owns story triggers and observable acceptance criteria;
[evaluations.md](../evaluations.md) owns proof status and hand-run evidence.

## S1: Set up and manage your team of Bots

**When** the owner opens Tearoom for the first time or updates their team,
**they can** create and freely edit global Bots with immutable IDs, mutable
names/configs, persistent homes, and editable `herdr core` launch commands.

**Accept when:**

- On first launch with no Bots, one setup step uses locally detected Agents to
  prefill the first Bot and its first Project; one explicit **Create Bot and
  start chatting** confirmation saves both and lands in the Project Thread with the
  composer ready for the owner's first request.
- Each Bot has an immutable `id` (`bots/<id>/`) and fully editable `name`,
  `SOUL.md` (first paragraph shown as its purpose), and full `command` argv
  (prefilled with unattended presets and executed verbatim). Renaming a Bot
  updates its display name and `@name` address without breaking past records or
  Project membership.
- Tearoom keeps generated cwd instruction files (`AGENTS.md`, `CLAUDE.md`)
  inside `bots/<id>/` pointing at `SOUL.md`, `MEMORY.md`, and Tearoom CLI
  conventions without overwriting `SOUL.md` or `MEMORY.md`.
- Selecting a Bot in the desktop opens its **Bot page** showing its active
  Projects, attention summary, editable `name`/`command`, `SOUL.md`,
  `MEMORY.md`, `memory/`, and delete action. Direct conversation happens inside
  a 1-Bot Project with no separate direct-chat entity.
- Changing launch fields affects only newly started `(Project, Bot)` sessions;
  missing or unavailable executables are reported clearly rather than silently
  substituted.

## S2: Organize workstreams in Projects and break out Tasks

**When** the owner works across distinct workstreams (including a 1-Bot
personal Project for direct chat or multi-Bot Projects for products), **they
can** keep one Project per workstream with isolated per-Bot `hc` sessions and
manage filterable Tasks underneath.

**Accept when:**

- The owner can follow a Task card from a Project message, check the
  decision or deliverable in the Task Side Peek, and close it to return to the
  same place in the Thread with focus on the triggering control. The same Task
  is reachable from the expanded Project in the rail.
- The owner can create Projects staffed with one or more Bots (1 Bot = direct
  chat; N Bots = multi-Bot group), reference any Project or Task by its short
  workspace `#number`, rename them inline or via CLI, and filter Tasks by
  `status` (`todo`, `in_progress`, `waiting`, `delivered`, `canceled`),
  `needs_you`, `tags`, and keyword — with no Git repository binding required.
- Within a Project, each Bot has at most one `hc` session; the same Bot in two
  Projects has two isolated `hc` sessions that never block or bleed context
  into each other.
- In a 1-Bot Project, owner messages default to waking that Bot; in a multi-Bot
  Project, only explicitly `@`-addressed Bots receive a lightweight push-hook
  wake and pull full context via `tearoom project read`.
- From any Project session, a Bot can CRUD Tasks (`task create|update|status|list|show`)
  and consult shared project context in `projects/<id>/files/`
  (`TEAROOM_PROJECT_FILES`).

## S3: Execute and deliver a Task through isolated Workers

**When** a Bot (or the owner) breaks out a Task and instantiates a one-shot
Worker on it, **that Worker can** run cleanly in its own `hc` session, report
its result to the Task, enqueue a callback in the spawning Bot's inbox, tear
down cleanly, and reach recorded delivery with zero human relays.

**Accept when:**

- Creating a Task starts it in `todo` without waking any process. Calling
  `worker spawn --task <t> (--agent <preset> | --command ...) --prompt "..."`
  atomically transitions a `todo` Task to `in_progress` (appending a
  `task_status` audit Record), launches a dedicated Worker `hc` session
  (default `cwd` = `tasks/<id>/files/`, or explicit `--cwd`), and lets the
  spawning Bot end its turn immediately.
- The Worker runs with `TEAROOM_WORKER=<wid>` and `TEAROOM_TASK=<tid>`, never
  reads or writes any Bot's `MEMORY.md`, places deliverables in
  `tasks/<id>/files/`, and reports its result via `tearoom worker report`.
- When the Worker finishes, Tearoom freezes its explicit report as `result_seq`
  (or settles honestly as `empty` with a raw diagnostic terminal tail if no
  report was written), appends a `tearoom`-authored `worker_done` Record,
  enqueues one callback item into `caller`'s `bot_inbox` atomically, knocks on
  `(Project, Bot)` with a push hook, and tears down the Worker terminal.
- Recording `task status --set delivered` (or `canceled`) with evidence/reason
  updates `tasks.status` atomically with an audit Record, marks stop intent on
  active Workers, and refuses new spawns; inline previews in the desktop render
  images, videos, and `.html` walkthroughs from `tasks/<id>/files/`. Recording
  `reopened` returns the Task to `in_progress`.

## S4: Collaborate across multiple Bots and perform independent Worker review

**When** work needs multiple Bots in a Project (e.g., `@pm` and `@arch`) or
independent build-and-review across distinct Agent CLIs on one Task, **they
can** collaborate through targeted `@Bot` pushes and distinct Worker instances
without human relays.

**Accept when:**

- In a multi-Bot Project, explicit `@Bot` addressing wakes only the targeted
  Bot's `(Project, Bot)` session with a push hook; plain names in text never
  wake.
- On a single Task, a Bot can spawn a builder Worker (e.g., `codex`), receive
  its completion callback, then spawn an independent reviewer Worker (e.g.,
  `claude`) bound to the same Task to read `tasks/<id>/files/` and `task read`
  history and report an evidence-based pass/fail verdict.
- If review finds issues, the Bot spawns a fresh fix Worker on the same Task
  reading the review Record and `tasks/<id>/files/`, never letting the builder
  certify its own work.

## S5: Inspect live work and intervene without leaving the Task or Project

**When** Bots or Workers are running or hit a trust, sign-in, permission, or
delivery snag, **the owner can** see accurate observed state and intervene
directly in the live `hc` terminal.

**Accept when:**

- Status pills show only observed lifecycle states (`Working`, `Ready`,
  `Needs you`, `Not running`, etc.) without deriving `Needs you` from silence.
- `Needs you` is derived live under three separately named and cleared sources:
  **Needs your answer** (`ask` — unresolved `--to @owner` ask with optional
  numbered `ask.options`, cleared by owner reply by reference), **Blocked
  terminal** (`blocked` — live `blocked`/`error` Bot or Worker terminal,
  cleared only in the terminal), and **Runtime attention** (`attention` — a Bot
  session failing launch/inbox knock retries with unacknowledged items, or an
  `unconfirmed`/`lost` Worker).
- A blocked Worker never settles as finished and never wakes its calling Bot
  with a false completion; it surfaces directly to the owner on the Task card.
- Business questions a Worker cannot decide are returned via `worker report` to
  its calling Bot, which decides (spawning a follow-up Worker) or escalates
  cleanly to the owner as a structured `ask`.
- Clicking `>_` on any Bot (in Project) or Worker (in Task) opens the Layer-2
  Terminal Side Peek (`hc attach`), supports interactive unblock, full screen,
  **Fresh restart** (for Bots) or **Stop** (for Workers), and closes cleanly
  via `Esc` without stopping running processes.

## S6: Resume across sessions, Agents, and interruptions

**When** a day passes, an Agent CLI is swapped behind a Bot, or the service /
panel stops mid-delivery or mid-Worker turn, **work continues cleanly from
durable Store history without silent data loss or blind duplicate execution.**

**Accept when:**

- A day later, a fresh Bot session — optionally backed by a different Agent CLI
  — reads Project history, active Tasks, and `tasks/<id>/files/` and resumes
  cleanly.
- After a runtime or panel interruption, durable inbox and Worker state
  reconciles against `hc` snapshots before retrying: unacknowledged `bot_inbox`
  items remain durable and trigger one clean doorbell knock once the Bot
  session is ready (never dropped on crash after a read); interrupted Worker
  launches/prompts reconcile by stable terminal name and surface `lost` or
  `unconfirmed` without ever silently re-running an uncertain execution prompt.
- Planned idle release of a `(Project, Bot)` session or normal teardown of a
  settled Worker is normal lifecycle, never `attention` or `lost`.

## S7: External assistant joins the workspace from the CLI

**When** the owner coordinates with an external assistant running outside
Tearoom (such as a terminal Claude Code or Codex session), **they can** copy
one CLI recipe from a Project or Task so that assistant reads history, CRUDs
Tasks, spawns Workers, and inspects results while the desktop stays in sync.

**Accept when:**

- The desktop offers **Copy CLI link** on Projects and Tasks carrying the exact
  target ID/number and workspace environment (`TEAROOM_HOME`,
  `TEAROOM_SERVICE_DIR`, `HC_SOCKET`, `HC_SESSION` when non-default).
- Using only that recipe, the external assistant reads Project/Task records,
  creates or updates Tasks, spawns Workers, and sends addressed Project
  messages identically to in-workspace Bots.

## S8: Orchestrate large batches of parallel Tasks and Workers cleanly

**When** the owner or a Bot fans out 20–100+ parallel Tasks or concurrent
Workers across a Project, **they can** run them concurrently, keep Bot context
clean, triage only real exceptions, and bound live terminal processes.

**Accept when:**

- **High-volume fan-out with clean Bot context:** a single `(Project, Bot)`
  session creates dozens of tagged Tasks, spawns parallel Workers (bounded by
  slot caps: 8 per Task, 16 per workspace, queued cleanly without refusal), and
  ends its turn. Worker tool chatter stays inside isolated Worker sessions;
  multiple settled callbacks coalesce into one doorbell push hook to `bot_inbox`
  so the Bot handles batches in one turn and explicitly acknowledges them.
- **Exception-first triage:** `Needs you` aggregates only live open asks,
  blocked Bot/Worker terminals, and runtime attention items above healthy
  parallel work, naming each source clearly.
- **Bounded process resources:** Workers tear down immediately on settlement
  (or Task `delivered`/`canceled`), and idle Bot sessions auto-release after
  `TEAROOM_IDLE_SECS`, so large batches never leak idle Agent processes.
- **Fast indexed queries:** filtering 100+ Tasks by `project`, `status`,
  `tags`, and `query` reads directly from indexed `tasks` rows without
  replaying full Record histories.

## S9: Wait without holding a Bot session, then resume

**When** a Bot's next step depends on a long-running command, a scheduled time,
or an external event, **it can** register a standing **Wake** Record, let its
`(Project, Bot)` session go idle, and be woken with the outcome when the wake
fires ([wakes.md](../architecture/wakes.md)).

**Accept when:**

- **Hand over a command or time:** the Bot writes a wake Record (command wait,
  one-shot `at`/`in`, or recurring `every` with optional `run` + `when` gate
  and `once` / `until`) and ends its turn. If linked to an `in_progress` Task,
  a one-shot wait atomically sets `tasks.status = waiting` with `status_note`.
- **Wake with the result:** the command runs in its own wake `hc` terminal,
  independent of any Bot's Project session, while the Bot session releases on
  idle. When it finishes
  (or the clock hits), Tearoom writes exactly one `tearoom`-authored
  `wake_event` Record (exit code/signal/duration/20-line tail, or `deadline` /
  `missed` / `failed`), restores any linked `waiting` Task to `in_progress`,
  and pushes a wake hook to the target `(Project, Bot)` session.
- **Owner control & clean teardown:** open wakes are visible and explicitly
  cancelable (`--reply-to <seq> --cancel`); closing a linked Task closes its
  one-shot waits; service restart reconciles all `wake_runs` rows and leaves no
  orphan terminal behind.

## S10: A fresh Bot session takes the Plan over

**When** a `(Project, Bot)` session is replaced mid-plan — it went idle, the
service restarted, or the owner ran `Fresh restart` — **the next session can**
pick the plan up from durable Project and Task state alone, apply the owner's
latest constraint, and finish without repeating dispatched work.

**Accept when:**

- **One current Plan per Bot:** each coordinating Bot maintains its own
  `## Plan` Record in the Project thread (first trimmed line is `## Plan` or
  begins with `## Plan `, saved unaddressed so it wakes nobody) naming stage
  goal/acceptance, active constraints by reference, open Task/Worker/Wake batch
  references, and the next-step continue condition. In a multi-Bot Project,
  each Bot reads the latest `## Plan` authored by itself or the owner so peers
  never overwrite each other's Plan.
- **Fresh session takeover:** woken by a doorbell hook on `bot_inbox`, a fresh
  `(Project, Bot)` session reads `project inbox` (read-only), reads the Project
  tail (widening as needed) to find its latest `## Plan`, reads newer Records
  after it (including owner constraints and answered asks), inspects referenced
  Tasks/Workers via `task show` / `worker list`, acts (using idempotency keys
  on `worker spawn`), updates its Plan if needed, and then calls
  `project inbox ack --up-to <inbox_seq>` without asking the owner to restate
  anything.
- **Batch discipline & no duplicates:** when a step waits on multiple Tasks or
  Workers, early callbacks do not trigger premature integration; the callback
  that satisfies the batch integrates once, and no already-spawned Worker is
  dispatched twice.
