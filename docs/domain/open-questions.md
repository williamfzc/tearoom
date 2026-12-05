---
type: decision
title: Open questions
description: Unsettled design and runtime questions under the Bot, Room, and Record model, with reopening conditions.
tags: [domain, decision, open]
timestamp: 2026-12-04
---

# Open questions

Each entry here needs real usage evidence before adding code or concepts.
Settled cutover decisions are recorded in [../log.md](../log.md).

## Standing v1 boundaries

- **No separate `model` or `agent` field.** Both model flags and the CLI
  program live directly in the Bot's `command` argv in `tearoom.sqlite` (UI
  creation forms may still prefill presets from detected local CLIs). Reopen
  only if a separate non-command metadata need emerges.
- **No external Herdr app session management.** Tearoom embeds `herdr-core`
  (`tearoom hc`) and renders live terminals directly in the desktop drawer;
  maintaining `herdr.json` session/tab bindings for the separate Herdr GUI app
  is retired. Reopen only if standalone Herdr session sync is genuinely needed.
- **No usage or quota display.** Installed CLIs do not emit usage over OSC
  7501. Reopen when a lifecycle report carries one.
- **No service protocol version field.** CLI and service ship in one binary; a
  stale running service gets `tearoom service stop`. Reopen when the service
  must outlive a release across upgrades.
- **Desktop and service resolve `hc` independently.** Mismatched process
  environments leave Bots showing "Not running" in desktop
  ([collaboration.md](../architecture/collaboration.md#local-collaboration-service)).
  Reopen on a second report of a silent desktop.
- **No `Needs you` derived from silence.** An agent that emits no status cannot
  be distinguished from a silent healthy process (the UI may still display
  elapsed activity/freshness signals for human judgment). Reopen when every
  supported CLI reports startup/trust/sign-in conditions over OSC 7501.
- **No separate `Tag`/`Label` catalog entity.** `Room.tags` uses free-form
  normalized lowercase tags (with optional `prefix:value` convention,
  deterministic muted colors, and autocomplete from existing tags) rather than
  a fourth `Tag` catalog with CRUD, custom colors, or label-group tables.
  Reopen only if bulk tag renaming or custom tag descriptions become a real
  daily pain point.

## Built-in timers, conditional checkers, and external webhooks

Settled on 2026-12-04: the owner reopened the 2026-12-01 refusal of an internal
scheduler, because real daily work waits on commands, times, and outside
events. Wakes — Records that schedule a command, a time, or an outside event
and wake a Bot with the result — are specified in
[wakes.md](../architecture/wakes.md) (shipped on the CLI the same day). That page owns
the refusals that survived and their reopening conditions: no cron language, no
event bus or network listener, no ledger beside the Records, no chaining. The
decision is recorded in [../log.md](../log.md).

## LAN phone face and mobile approvals

The pre-cutover opt-in LAN HTTP face and iOS phone build
([lan-face.md](../reference/lan-face.md)) are deferred outside the core
format-5 cutover so core Bot/Room/Record work is not coupled to a second HTTP
and iOS surface. Reopen once the desktop + CLI Bot model stabilizes.

## Structured owner decision cards and post-delivery owner Ack

Inline previews for images, videos, and local `.html` walkthrough reports under
`rooms/<id>/files/` are part of the target desktop contract
([app.md](../reference/app.md#desktop-behavior)). The two owner-review
questions that stayed open beside them were settled on 2026-12-04
([../log.md](../log.md)):

- **Structured asks: accepted.** An ask is an ordinary Record addressed to
  `owner` that may carry `ask.options`; the owner answers with one Record that
  references it. No card format, command flag, or entity was added — the
  contract is in [concepts.md](concepts.md#room) and
  [storage-layout.md](../reference/storage-layout.md#record-content-wire-shapes).
- **Post-delivery owner Ack: refused for now.** A Bot records `Delivered` with
  its evidence and the owner has **Reopen** and **Reply**; there is no
  confirm-delivery step, no PASS banner, and therefore no acknowledgement state
  to keep consistent. Reopen when Tasks sit `Delivered` without the evidence
  their brief asked for, or when unreviewed deliveries pile up faster than
  Reopen and reply can clear them at 20–100+ Rooms.

## Shared Bot home memory across concurrent Rooms

The same Bot working in two Rooms runs independent panels that share one
`MEMORY.md` / `memory/` tree. Tearoom does not lock `MEMORY.md` or push live
`SOUL.md` diffs into running panels. Reopen if concurrent multi-Room runs
corrupt memory or stall on stale instructions.

## Serving beyond one machine

Local execution is implicit today, so Bot metadata carries no placeholder
`device` field or `--device local` flag. When cross-machine execution is
needed, add an optional execution target (defaulting to local when absent) and
state its own transport, remote `hc` boundary, and trust model without
reintroducing the removed v1 hosted control plane, owner tokens, or per-Actor
bearer credentials (removed 2026-11-07; see [../log.md](../log.md)).

## Retention and multi-level UI

Record streams grow forever; measure real workspace growth before designing
compaction or snapshots. Similarly, the Store already allows arbitrary acyclic
`parent` chains while the UI shows two levels (project management Room → task
Rooms); reopen deeper UI nesting only if real multi-project use demands it.

## Delivery recovery and wake scanning

The Store has no push channel; the dispatcher scans from its durable boundary
and reconciles against `hc` snapshots after interruption. Validate interruption
and ambiguous spawn/send recovery across multiple real Agent products before
claiming S6 proven.
