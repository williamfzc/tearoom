---
type: decision
title: Open questions
description: Unsettled design and runtime questions under the Bot, Room, and Record model, with reopening conditions.
tags: [domain, decision, open]
timestamp: 2026-11-30
---

# Open questions

Each entry here needs real usage evidence before adding code or concepts.
Settled cutover decisions are recorded in [../log.md](../log.md).

## Standing v1 boundaries

- **No model catalog or validation.** `model` in `bot.json` is an optional
  trimmed string mapped to the Agent's own flag. Reopen when a person needs a
  fetched provider model list.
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
  be distinguished from a silent healthy process. Reopen when every supported
  CLI reports startup/trust/sign-in conditions over OSC 7501.

## Prompt delivery quirks across terminal CLIs

Standing instructions arrive from Bot home cwd files (`AGENTS.md`, `CLAUDE.md`)
and wakes go through `herdr core`
([collaboration.md](../architecture/collaboration.md#prompt-delivery-and-trust-framing)).
Different CLIs still vary on multiline paste handling (for example Claude Code
rejecting bare pasted blocks without a lead line) and startup update/trust
menus. How much input adaptation belongs in `herdr core` versus Tearoom's
adapter — without building a large per-agent catalog — remains open until
multi-Agent runs expose concrete failures.

## Recurring schedules and external webhooks

Lightweight one-shot wakes (by target time/duration or another Room reaching
`Delivered`, persisted in `wakes.json`) cover `Waiting` tasks and rolling
follow-ups without leaking orphan jobs
([collaboration.md](../architecture/collaboration.md#waiting-and-one-shot-wakes)).
Full recurring cron schedules and external connector/webhook triggers stay out
of scope until rolling one-shot wakes prove insufficient.

## Structured owner decision cards and inline media previews

Task Rooms already store attachments under `rooms/<id>/files/` and route
`Needs you` directly to the owner. Whether to add first-class interactive
choice buttons on `Needs you` prompts (similar to Orca's `--ask` / `--option`
cards) and inline image/log previews in comment cards stays open until real
Task + Comments usage shows where markdown links fall short.

## Shared Bot home memory across concurrent Rooms

The same Bot working in two Rooms runs independent panels that share one
`MEMORY.md` / `memory/` tree. Tearoom does not lock `MEMORY.md` or push live
`SOUL.md` diffs into running panels. Reopen if concurrent multi-Room runs
corrupt memory or stall on stale instructions.

## Serving beyond one machine (`device`)

`device` in `bot.json` accepts only `local` today. Any future remote execution
must state its own transport, remote `hc` boundary, and trust model without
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
