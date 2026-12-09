---
type: decision
title: Open questions
description: Settled architectural choices and unsettled design/runtime questions under the Bot, Project, Task, and Worker model, with reopening conditions.
tags: [domain, decision, open]
timestamp: 2026-12-07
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
  acting (or writing its `## Plan`), eliminating per-message `unknown`
  adjudication for Bot notifications while keeping strict `unconfirmed`/`lost`
  guards for Worker execution.
- **Explicit `tasks.status` with `waiting_wake_seq` and atomic `task_records`
  audit.** Status lives on `tasks` (indexed for fast filtering across 100+
  Tasks), every mutation runs through one Store transition guard appending a
  `task_status` Record atomically, and at most one blocking Wake binds
  `tasks.waiting_wake_seq` so late or replaced Wakes never resume the wrong
  wait. `Needs you` remains live-derived.
- **Worker escalation boundary.** Terminal blockers (`blocked`/`error`) route
  directly to the owner as `Needs you`; business/design questions return via
  `worker report` to `caller` so the Bot decides (and spawns a follow-up
  Worker) or escalates to the owner cleanly. Reopen direct Worker-to-owner
  structured asks if Bot mediation proves slow in practice.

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

A proposed phone browser view would control the desktop's current Tearoom
workspace. Start with reading Project and Task activity, sending messages,
answering Decisions, and updating Task status through the existing operations.
Leave the terminal, local files, Agent configuration, and runtime controls
outside the first browser surface. The desktop remains the execution host.

The desktop would issue a short-lived, single-use QR invitation. The phone
would show a confirmation code after scanning, and the owner would approve
that code on the desktop. Redeem the invitation once and issue a separate,
revocable browser session over HTTPS. Closing the pairing window would cancel
pending invitations, and disconnecting a phone would end its session.
See [RFC 10027](https://www.rfc-editor.org/rfc/rfc10027.html) for cross-device
pairing and [OWASP session management](https://cheatsheetseries.owasp.org/cheatsheets/Session_Management_Cheat_Sheet.html)
for browser session controls.

Choose the connection path before implementation. Direct LAN access needs a
certificate trusted by the phone and only works on the same network. A private
overlay such as [Tailscale Serve](https://tailscale.com/docs/features/tailscale-serve)
can supply trusted HTTPS if the phone already joins it. Browser-only access
over mobile data needs a reachable HTTPS endpoint, such as a relay the desktop
connects to outbound. That option reopens the trust decision in
[product scope](../product.md#what-it-refuses). The first acceptance check must
include the chosen network path, a reused or expired invitation, and desktop
revocation of an active phone session.

## Shared Bot home memory across concurrent Projects

The same Bot participating in two Projects runs two independent `(Project, Bot)`
`hc` sessions sharing `bots/<id>/MEMORY.md` and `memory/`. (Workers no longer
touch `MEMORY.md`, which removes the highest-concurrency contention.) Tearoom
still does not lock `MEMORY.md` between concurrent Project sessions; reopen if
cross-Project writes corrupt memory.

## Serving beyond one machine

Local execution is implicit today, so Bot and Worker definitions carry no
placeholder `device` field. When cross-machine execution is needed, design an
explicit remote execution target, transport, remote `hc` boundary, and trust
model without reintroducing removed v1 bearer tokens.

## Retention and history compaction

Project and Task Record streams grow monotonically; measure real workspace
growth before designing archival or compaction.
