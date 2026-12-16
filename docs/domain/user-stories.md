---
type: domain
title: Collaboration journeys
description: The twelve user-facing journeys (S1–S12) and acceptance criteria for Bots, Projects, Tasks, Workers, push-hook delivery, Wakes, Task recovery, and multi-runtime operation.
tags: [user-stories, collaboration, acceptance, remote]
timestamp: 2026-12-17
---

# Collaboration journeys

These twelve journeys define how the owner, Bots, and Workers use Tearoom end
to end: S1–S10 cover single-deployment collaboration, while S11–S12 extend them
to operating remote Tearoom runtimes and peer runtime collaboration.
[product.md](../product.md) owns product scope and invariants; this document
owns story triggers and observable acceptance criteria;
[evaluations.md](../evaluations.md) owns proof status and hand-run evidence;
[remote-servers.md](../architecture/remote-servers.md) owns remote deployment
architecture and transport contracts.

## S1: Set up and manage your team of Bots

**When** the owner opens Tearoom for the first time or updates their team,
**they can** create and freely edit global Bots with immutable IDs, mutable
names/configs, persistent homes, and editable `herdr core` launch commands.

**Accept when:**

- On first launch with no Bots or Projects, the desktop opens directly to the
  empty workspace. The owner can choose **New Bot** or **New Project** as an
  independent first action. Locally detected Agents prefill **New Bot**.
- Each Bot has an immutable `id` (`bots/<id>/`) and fully editable `name`,
  `SOUL.md` (first paragraph shown as its purpose), and full `command` argv
  (prefilled with unattended presets and executed verbatim). Renaming a Bot
  updates its display name and `@name` address without breaking past records or
  Project membership.
- Tearoom keeps generated cwd instruction files (`AGENTS.md`, `CLAUDE.md`)
  inside `bots/<id>/` pointing at `SOUL.md`, `MEMORY.md`, and Tearoom CLI
  conventions without overwriting `SOUL.md` or `MEMORY.md`.
- Selecting a Bot in the desktop opens its **Direct Chat** with its own
  **Settings** for Agent, launch command, and role. The Bot's identity and memory remain
  durable in its workspace home and are available through the CLI and stored files.
- Changing launch fields affects only newly started `(Project, Bot)` sessions;
  missing or unavailable executables are reported clearly rather than silently
  substituted.

## S2: Organize workstreams in Projects and break out Tasks

**When** the owner works across distinct workstreams, **they can** keep pure
Task Projects in the desktop, open a separate Direct Chat for each Bot, and use
the CLI to configure optional 1-Bot or multi-Bot Project groups with isolated
per-Bot `hc` sessions.

**Accept when:**

- The owner can open a Task from its Project board or a reference in Bot Direct
  Chat, check the decision or deliverable in the Task Side Peek, and close it
  to return focus to the triggering control.
- The owner can create an empty Project in the desktop. Through the CLI they
  can optionally attach one or more Bots (one Bot for a Bot-backed Project or
  multiple Bots for a group), reference any user Project or Task by its short
  workspace `#number`, rename them, and filter Tasks by `status` (`todo`,
  `in_progress`, `waiting`, `delivered`, `canceled`), `needs_you`, `tags`, and
  keyword — with no Git repository binding required.
- Within a Project, each Bot has at most one `hc` session; the same Bot in two
  Projects has two isolated `hc` sessions that never block or bleed context
  into each other.
- In a Bot Direct Chat, owner messages wake that Bot. In a multi-Bot Project
  configured through the CLI, only explicitly `@`-addressed Bots receive a
  lightweight push-hook wake and pull full context via `tearoom project read`.
  A zero-Bot Project remains owner-managed until Bots are added.
- From any Project session, a Bot can CRUD Tasks (`task create|update|status|list|show`)
  and use the [Task's Project folder](../reference/cli.md#projects) for shared
  context, even when the Task arrives in Direct Chat.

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
  (see [Worker working directory](concepts.md#worker)), and lets the
  spawning Bot end its turn immediately.
- Observe that the Worker runs with `TEAROOM_WORKER=<wid>` and
  `TEAROOM_TASK=<tid>`, leaves Bot memory alone under the
  [Worker rules](../architecture/workers.md#worker-prompt-envelope-and-write-rules),
  places deliverables in
  `tasks/<id>/files/`, and reports its result via `tearoom worker report`.
- When the Worker finishes, Tearoom freezes its explicit report as `result_seq`
  (or settles honestly as `empty` with a raw diagnostic terminal tail if no
  report was written), appends a `tearoom`-authored `worker_done` Record,
  and tears down the Worker terminal. For an eligible Bot caller, settlement
  atomically enqueues one [callback](concepts.md#worker) and delivery wakes
  the calling Bot.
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
  **Needs your answer** (`ask` — unresolved owner decision with optional
  numbered `ask.options`, cleared by owner reply by reference), **Blocked
  terminal** (`blocked` — live `blocked`/`error` Bot or Worker terminal,
  cleared only in the terminal), and **Runtime attention** (`attention` — a Bot
  session failing launch/inbox knock retries with unacknowledged items).
  Historical `unconfirmed` or `lost` Workers remain inspectable without raising
  `Needs you`.
- A blocked Worker never settles as finished and never wakes its calling Bot
  with a false completion; it surfaces directly to the owner on the Task card
  (`Needs you (blocked)`) and delivers a deduplicated `worker_blocked`
  notification to its calling Bot's `bot_inbox` so the Bot can inspect
  (`worker read`), send input (`worker input`), stop (`worker stop`), or
  escalate to `@owner`.
- Business questions a Worker cannot decide are returned via `worker report` to
  its calling Bot, which decides (spawning a follow-up Worker) or escalates
  cleanly to the owner as a structured `ask`.
- Clicking `>_` on any Bot (in Project) or Worker (in Task) opens the Layer-2
  Terminal Side Peek (`hc attach`), supports interactive unblock, full screen,
  **Stop** (for a running Worker), and closes cleanly via `Esc` without
  stopping running processes. Session recovery stays on the attention banner
  (**Fresh restart**, **Retry delivery**).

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

- `tearoom project show` and `tearoom task show` print a `joinRecipe` carrying
  the exact target ID/number and workspace environment (`TEAROOM_HOME`,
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

## S9: Wait or run recurring routines without holding a Bot session

**When** a Bot's next step depends on a long-running command, a scheduled time,
or a recurring `cron` routine, **it or the owner can** register a standing
**Wake** Record, let `(Project, Bot)` sessions go idle, and either wake the Bot
with the outcome or run an isolated one-shot Worker with quiet-by-default
notification ([wakes.md](../architecture/wakes.md)).

**Accept when:**

- **Hand over a command, clock, or `cron` routine:** the Bot or owner creates a
  wake (`tearoom wake create` or `--json` Record) with a command wait, one-shot
  `at`/`in`, `every`, or 5-field `cron` + IANA `tz`, optional zero-LLM `run` +
  `when` precheck, and either `--to @bot` or an isolated `--worker-*` target. If
  linked to an `in_progress` Task, a one-shot wait atomically sets
  `tasks.status = waiting` with `status_note`.
- **Wake with the result or run isolated & quiet:** precheck commands run in a
  dedicated wake `hc` terminal independent of Bot sessions while Bot sessions
  release on idle; non-matching prechecks wake zero LLM turns. When a wake
  fires, Tearoom writes one `tearoom`-authored `wake_event` Record, restores any
  linked `waiting` Task to `in_progress`, and either knocks the target
  `(Project, Bot)` session or spawns an isolated one-shot Worker honoring
  `notify` (`on_failure` stays quiet on clean routines; failures surface cleanly).
- **Owner control & clean teardown:** open wakes are visible (`tearoom wake
  list` and the desktop Wakes view) and explicitly pauseable, resumable,
  triggerable on demand, or cancelable via append-only control Records; closing
  a linked Task closes its one-shot waits; service restart reconciles all
  `wake_runs` rows and leaves no orphan terminal behind.

## S10: A fresh Bot session resumes an open Task

**When** a Bot session is replaced while a Task is waiting for a batch,
**the next session can** follow the [Task recovery contract](../architecture/collaboration.md#resume-from-tasks)
and deliver without asking the owner to restate the work.

**Accept when:**

- The fresh Bot finds the waiting Task and its continue condition from
  the Task activity, then applies a newer owner constraint or answered
  question from the Project conversation.
- An early result records progress and leaves the Task waiting. The final
  required result lets the Bot integrate and deliver once, with evidence.
  Already-dispatched work stays attached to its original Task and Worker.
- The Bot acknowledges handled inbox items after the Task activity records
  the progress or delivery. The journey succeeds with an empty history of
  dedicated Plan records.

## S11: Operate a remote Tearoom runtime alongside local from desktop, browser, or CLI

**When** the owner runs Tearoom on more than one machine — such as a local
laptop plus an always-on Linux devbox running `tearoom server serve` — **they
can** pair and operate the remote runtime from their local desktop app, phone
browser, or CLI without mixing state, losing live terminals, or routing writes
to the wrong machine ([remote-servers.md](../architecture/remote-servers.md)).

**Accept when:**

- **Explicit pairing with Store continuity:** running `tearoom server pair` on
  the remote runtime produces a single-use, time-bounded invite. Redeeming it
  from the local desktop app, a browser, or a bearer CLI client binds the
  connection to the remote runtime's stable `workspace_id`. Replayed or expired
  invites are refused; revoking a device (`tearoom server pair revoke`) fails
  subsequent HTTP and active WebSocket traffic immediately (`401`) without
  affecting other paired runtimes.
- **Combined multi-runtime workspace without silent cross-routing:** the local
  desktop rail merges Local and paired remote `Needs you`, Bots, and Projects
  under quiet home labels (omitting redundant labels when unambiguous) with
  home-scoped drafts, tabs, and terminal attachments. Identical Bot names or
  Project `#1` numbers on two runtimes stay strictly isolated; creating a Task
  inside a Project targets that Project's runtime without asking, while
  ambiguous creation (such as a new Bot or Project when remote runtimes are
  connected) asks which runtime owns it.
- **Real remote Agent execution and live terminal control:** from the local
  desktop app, phone browser, or CLI client, the owner can message a remote
  Bot, observe its lifecycle state and SSE updates, attach to its live `hc`
  terminal over `/ws/terminal` (including touch keybar controls on mobile),
  intervene or retry delivery when needed, and close/detach or sleep the laptop
  while the remote Agent and `hc` PTY keep running uninterrupted.
- **Honest failure boundaries:** if a remote runtime goes offline, is revoked,
  or is replaced by a different Store at the same address (`409` `workspace_id`
  mismatch), the client surfaces the status clearly, blocks writes and draft
  replays against the changed target, keeps Local and other paired runtimes
  fully usable, and never silently falls back to another runtime.

## S12: Collaborate across two Tearoom runtimes without a client in the path

**When** a Project on runtime A needs input from a Bot whose home, credentials,
and `hc` sessions live on an independent runtime B, **both runtimes can**
exchange addressed collaboration messages directly as peers — even with all
desktop and phone clients closed
([A Project with a remote Bot](../architecture/remote-servers.md#a-project-with-a-remote-bot-proposal)).

**Accept when:**

- **Single-home ownership and minimal grant:** runtime A references B's Bot by
  home and immutable ID without creating a runnable copy of B's Bot, copying
  credentials, or sharing a SQLite database. Both runtimes explicitly authorize
  the Project/Bot direction; unauthorized Projects, Bot identities, or revoked
  grants are rejected (including on retry), and the grant conveys no terminal,
  file, Task assignment, or Worker launch authority on B.
- **Client-free durable round trip:** with all desktop and mobile clients
  closed, a message (owner- or Bot-authored, preserving actual sender) on A's
  Project durably records its delivery intent, is accepted once into B's local
  inbox to wake B's Bot, and A retrieves and appends B's reply in A's Project
  order before acknowledging receipt. Identical local Project numbers (such as
  `#1` on both runtimes) never collide.
- **Honest disconnect and deduplicated recovery:** if B is unreachable, A stays
  usable and leaves delivery visibly unconfirmed rather than reporting success
  or letting another runtime take over. If an acknowledgment is dropped after A
  appends B's reply, reconnecting deduplicates cleanly so A records one reply
  and triggers no duplicate Bot wake. The flow holds symmetrically with A and B
  reversed.
