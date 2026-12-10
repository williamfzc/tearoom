---
type: lesson
title: Observability and coordination discipline from /swarm
description: Takeaways from native /swarm skills and UI — two-line live execution visibility, causal timeline routing, pointer-based prompts, and explicit refusals under Tearoom's four-entity model.
resource: docs/reference/app.md
tags: [lesson, observability, workers, ui, swarm]
timestamp: 2026-12-10
---

# Observability and coordination discipline from `/swarm`

## Context

This note captures a design review of Antigravity's `/swarm` protocol
(`native_swarm`, `swarm_pane`, and `swarm_monitor`) and its live desktop board
against Tearoom's Format-6 model ([product.md](../product.md),
[app.md](../reference/app.md), and [DESIGN.md](../../DESIGN.md)).

## Adopted patterns

### 1. Project header completion counter

Showing `<done>/<total> done` alongside active Worker counts in the Project
header lets the owner gauge overall progress at a glance without leaving
Layer 0 or introducing an overview card grid.

### 2. Two-line live Worker visibility and `model · e<seq>` anchors

Each active Worker row separates static intent from live execution:

- **Line 1 (goal):** the first line of the assigned `worker_spawn` prompt, so
  what the Worker owns stays legible even while live output changes.
- **Line 2 (heartbeat):** the live OSC 7501 `panelActivity` string (falling back
  to `Launching...` or `Queued` when waiting to start).
- **Header & settled anchors:** `agent`, optional `model`, and `e<seq>`
  (`prompt_seq` while active, `result_seq` or `prompt_seq` once settled) align
  each run directly to the Task Record ledger.

### 3. Causal Activity timeline with renderer-local `New` boundary

Every Task Record in the **Activity** tab shows its ledger `e<seq>` alongside
`HH:MM` and renders directional routing (`author -> @targets`) without
duplicating `@bot` names between explicit mentions and `woke` recipients. Long
messages collapse behind a 3-line rich excerpt with a subtle bottom fade while
keeping the expandable full body. Reopening a previously visited Task marks the
first unseen non-owner Record with a hairline `New` separator in renderer state
only (never written into SQLite).

### 4. Coordination discipline in generated Bot guides

Generated Bot instructions (`src/collab/bot_home.rs`) encode three habits
proven in `/swarm`:

1. `--to @bot` is a wakeup doorbell, never a CC; use `--quiet` for FYI notes.
2. Cite prior Records by `e<seq>` and files in `$TEAROOM_TASK_FILES` instead of
   copy-pasting long Worker reports into follow-up prompts.
3. Prevent file collisions across parallel code-editing Workers via disjoint
   files or separate `git worktree` `--cwd` paths, and keep review Workers
   read-only.

## Explicit refusals, with reopening conditions

- **Dedicated `Monitor` or `Narrator` LLM Bots:** Refused; Tearoom keeps status
  and stall checks as deterministic projections over SQLite Store rows rather
  than paying ongoing LLM turns to watch or summarize the board. Reopen a
  deterministic `stalled` badge only if silent `in_progress` Tasks become a
  recurring failure mode in real-Agent runs.
- **Sub-channels inside a Project (`#channel`):** Refused; Tasks and one-shot
  Workers already partition context by deliverable without reintroducing nested
  Room trees.
- **Nested Worker spawning (`worker spawn` from inside a Worker):** Refused as
  documented in [workers.md](../architecture/workers.md#refused-in-v1-with-reopening-conditions)
  to avoid slot deadlocks and orphaned helper trees.
- **Peer-to-peer Worker chat bypassing the caller Bot:** Refused; Worker
  settlement callbacks flow through `caller`'s `bot_inbox` so the Bot owns
  Task state, slot budgeting, and escalation to the owner.
- **Four-tab top-level workspace (`Overview / Board / Members / Graph`):**
  Refused; Tearoom's three spatial layers (Board/Chat -> Task Side Peek ->
  Terminal/File Drawer) scale across multiple Projects without fragmenting
  navigation.

## Related

- [../reference/app.md](../reference/app.md)
- [../architecture/workers.md](../architecture/workers.md)
- [../architecture/collaboration.md](../architecture/collaboration.md)
- [orca-event-restraint.md](orca-event-restraint.md)
