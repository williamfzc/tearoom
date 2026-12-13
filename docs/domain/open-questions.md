---
type: decision
title: Open questions
description: Settled architectural choices and unsettled design/runtime questions under the Bot, Project, Task, and Worker model, with reopening conditions.
tags: [domain, decision, open]
timestamp: 2026-12-13
---

# Open questions

Each entry here needs real usage evidence before adding code or concepts.
Dated cutover decisions live in [../log.md](../log.md).

## Settled on 2026-12-05 (Format-6 cutover)

- **Four orthogonal entities (`Bot`, `Project`, `Task`, `Worker`) replace overloaded `Room`.**
  Separating control-plane conversations (`Project`, one `hc` session per
  `(Project, Bot)`) from work items (`Task`) and disposable execution instances
  (`Worker`) eliminates the collision between `Direct Room`, nested Task Rooms,
  Task rosters, `(Task, Bot)` panels, and Bot-aliased dispatches. Reopen only
  if a multi-level Project hierarchy proves necessary beyond flat Projects +
  Tasks.
- **No separate `Direct Room` entity.** A 1-Bot Project is a direct chat; a
  multi-Bot Project is a group. Reopen only if 1-Bot Projects need semantics
  that cannot be expressed cleanly as a single-member Project.
- **Workers are stateless CLI instances, decoupled from Bot memory.** A Worker
  is instantiated from an Agent CLI command/preset + Prompt + cwd and bound to
  one Task; it never reads or writes any Bot's `MEMORY.md` and requires no
  membership roster. Reopen if reusable Worker-specific instruction profiles
  become a repeated daily need beyond Bot-supplied prompts or shared skill
  files.
- **Strict one-shot Workers in v1 (no warm grace / `worker send` yet).**
  A Worker executes one bounded job, writes its result (or settles `empty` with
  a raw diagnostic tail), enqueues a callback in `caller`'s `bot_inbox`, and
  tears down its `hc` terminal. Follow-up or review work spawns a fresh Worker
  reading Task history and `tasks/<id>/files/`. Reopen warm grace (`120s`
  `idle` + `worker send`) once real-Agent journeys prove context reload is the
  dominant bottleneck, adding atomic turn-claim vs expiry locking.
- **No nested Worker spawning through Tearoom (`worker spawn` refused inside
  `TEAROOM_WORKER`).** Even a `max_depth = 1` synchronous `--wait` can
  deadlock when all Task slots fill with waiting parents. Intra-turn
  parallelism uses the Agent's own subagents; cross-turn splits return to the
  Bot. Reopen only with explicit slot-reservation and cascade-cancel design.
- **Bot mailbox (`bot_inbox`) with read-only `project inbox` and explicit
  `ack`.** Multiple unread Project mentions, Worker callbacks, and Wake firings
  coalesce into one doorbell push hook per `(Project, Bot)` session. Reading
  never advances state; the Bot explicitly acknowledges handled items after
  recording the outcome or continuation on the Task, eliminating per-message
  `unknown`
  adjudication for Bot notifications while keeping strict `unconfirmed`/`lost`
  guards for Worker execution.
- **Explicit `tasks.status` with `waiting_wake_seq` and atomic `task_records`
  audit.** Status lives on `tasks` (indexed for fast filtering across 100+
  Tasks), every mutation runs through one Store transition guard appending a
  `task_status` Record atomically, and at most one blocking Wake binds
  `tasks.waiting_wake_seq` so late or replaced Wakes never resume the wrong
  wait. `Needs you` remains live-derived.
- **Worker escalation boundary (reopened 2026-12-10).** Worker terminal
  blockers (`blocked`/`error`) still keep the Worker live and surface `Needs you`
  for the owner, and now also notify the spawning caller Bot via `bot_inbox`
  (`worker_blocked`, deduplicated per `(worker_id, turn, state)`) alongside a
  `worker_blocked` Task audit Record. The managing Bot can inspect the live
  screen (`worker read`), unblock it (`worker input` with `--text`, `--key`, or
  `--interrupt`, audited as `worker_input`), stop it (`worker stop`), or
  escalate human-only prompts (login, credentials, high-risk approval) to
  `@owner` on the Task. Business/design questions still return via
  `worker report`. Reopen Bot-to-Bot or Wake terminal intervention only if
  real usage requires cross-Bot terminal control.

## Standing boundaries

- **No separate `model` or `agent` column on `bots`.** Both model flags and the
  CLI executable live verbatim in `command` argv (UI forms prefill presets from
  detected local CLIs). Reopen only if non-command metadata is required.
- **No external Herdr app session management.** Tearoom embeds `herdr-core`
  (`tearoom hc`) and renders live terminals directly in the desktop drawer.
- **No usage or quota display.** Installed CLIs do not emit usage over OSC
  7501. Reopen when a lifecycle report carries one.
- **No service protocol version field.** CLI and service ship in one binary; a
  stale running service gets `tearoom service stop`.
- **Desktop and service resolve `hc` independently.** Mismatched process
  environments leave panels reading "Not running" in desktop
  ([collaboration.md](../architecture/collaboration.md#local-collaboration-service)).
  Reopen on a second report of a silent desktop.
- **No `Needs you` derived from silence.** An Agent that emits no status cannot
  be distinguished from a silent healthy process. Reopen when every supported
  CLI emits startup/trust/sign-in conditions over OSC 7501.
- **No separate `Tag`/`Label` catalog entity.** `Task.tags` uses free-form
  normalized lowercase tags with autocomplete from existing tags. Reopen only
  if bulk tag renaming or custom tag descriptions become a real daily pain
  point.
- **No event bus, HTTP listener, or external connectors in Wakes.** 5-field
  `cron` + IANA `tz`, isolated Worker targets, and Record-backed
  `pause`/`resume`/`trigger` controls were reopened on 2026-12-07
  ([wakes.md](../architecture/wakes.md), [log.md](../log.md)); external feeds
  still enter via command exits or `tearoom project send`.
- **No screen-scraping Agent brand detection.** Tearoom aligns with
  `herdr-core`'s explicit OSC 7501 protocol, `{prompt}` exit-settled Workers,
  and opt-in `hc` templates (`ready: quiet`) rather than guessing readiness from
  screen text
  ([agent-integration.md](../reference/agent-integration.md#onboarding-custom-models-and-unsupported-clis)).
- **No post-delivery owner Ack gate.** A Task transitions directly to
  `delivered` with evidence; the owner reviews, replies, or reopens.

## Browser remote access

The [browser remote access contract](../reference/app.md#browser-remote-access)
defines the shipped pairing modes. Keep [client connections](../architecture/remote-servers.md#deployment-boundaries)
direct. Reopen forwarding or a dedicated relay only after a real off-network
journey fails on the available private network and the design settles access
and revocation at each hop.

The [browser transport](../../app/ui/src/ipc/httpTransport.ts) uses same-origin
cookies, relative RPC and event URLs, and the page host for terminals.
The [loopback trial](../evaluations.md#hand-run-evidence) confirmed two
independent tabs and one external client using two device grants. Chromium
blocked a direct read of the other origin from a gateway page. How can one client
reach two paired origins while retaining per-host authorization, origin
checks and independent revocation? Test reads, writes, event reconnect and
logout from one page against two live endpoints. Include a sleeping laptop.
Keep separate direct browser links available until this passes.

## Shared Bot home memory across concurrent Projects

The same Bot participating in two Projects runs two independent `(Project, Bot)`
`hc` sessions sharing `bots/<id>/MEMORY.md` and `memory/`. (Workers no longer
touch `MEMORY.md`, which removes the highest-concurrency contention.) Tearoom
still does not lock `MEMORY.md` between concurrent Project sessions; reopen if
cross-Project writes corrupt memory.

## Serving beyond one machine

[Deployment communication](../product.md#deployment-and-access) is in scope.
Before accepting a message from another deployment, decide how peers identify
and revoke each other, which conversation may receive it, how its source is
shown, and how retries after a lost reply avoid duplicate Records. Pairing an
owner's browser grants no peer authority. Bot and Worker definitions carry
no placeholder `device` field.
Reopen cross-machine Worker execution only with an explicit remote target,
transport, remote `hc` boundary, and scoped callback trust model without
reintroducing removed v1 bearer tokens.

## Retention and history compaction

Project and Task Record streams grow monotonically; measure real workspace
growth before designing archival or compaction.
