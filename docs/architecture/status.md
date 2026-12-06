---
type: architecture
title: Implementation status
description: Implementation boundaries and remaining acceptance for the Format-6 main crate and desktop cutover.
tags: [architecture, status]
timestamp: 2026-12-06
---

# Implementation status

This page is the sole implementation-gap source against
[../product.md](../product.md). Decisions and retirements live in
[../log.md](../log.md), layer boundaries in [layers.md](layers.md), and
executable/hand-run proof in [../evaluations.md](../evaluations.md).

## Format-6 cutover

The main Rust crate and [desktop app](../reference/app.md) use the Format-6
Bot, Project, Task, and Worker contracts. The desktop uses the same Store and
CLI and provides the Project, Task, and terminal layers. It is one work window:
the rail expands Projects into Tasks, the Thread is the Project canvas, and the
Task Side Peek orders decisions and deliverables before execution detail.

| Boundary | Automated proof | Remaining acceptance |
|---|---|---|
| Store and CLI | Format gate, entity and Record contract, status and inbox transactions, caller-controlled replay | Real-Agent journey evidence |
| Desktop | Tauri IPC integration and Chromium renderer scenarios for first run → focused Thread composer, rail hierarchy, Task card and peek focus return, asks/Wakes, Worker lifecycle, board disclosures, and terminal overlays | Native desktop and real-Agent journey evidence |
| Bot sessions | Mock Agents and embedded hc exercise aggregated knocks, explicit acknowledgment, crash recovery, idle release, and Plan takeover | Real-Agent readiness and multi-turn walks |
| Workers | Mock Agents and embedded hc exercise one-shot report and exit settlement, the blocked boundary, and recovery across a lost launch reply | Real-Agent and distinct-CLI reviewer walks |
| Wakes | Project clocks and command lifecycle, Task wait binding and replaced-Wake regression coverage | Real-Agent wait, release, and resume walk |

Automated checks and historical Format-5 evidence are indexed in
[evaluations.md](../evaluations.md). S1–S10 require fresh Format-6 real-Agent runs.

## Known open gaps

- The Task Side Peek does not show a Project ask that mentions the Task: owner
  asks remain in the Thread until an ask↔Task link exists. The Task card's
  subtitle therefore reports the Task's own `Needs you` reasons and status.
- The pinned hc send guard accepts `idle`, so a CLI that stays in `done`
  requires manual intervention or a verified readiness adapter for another
  automated knock. See [Agent integration](../reference/agent-integration.md).
- LAN and iOS are deferred.
- Linux service/runtime verification, hc-server crash recovery, detached
  child process cleanup, and signed/notarized desktop bundles remain open.
- The Format-6 desktop has not been walked in the native Tauri window: its IPC
  runs in Tauri's test runtime and its renderer in Chromium against controlled
  IPC. The [IPC suite](../../app/tests/app_commands.rs) attaches and detaches
  live Bot, Worker, and Wake terminal fixtures against embedded hc.
- Three renderer behaviors lag the product: a Task's title, description, and
  tags are edited through one form rather than in place; the Thread renders
  paragraphs, fenced code, and inline code only — headings, lists, emphasis,
  and links show as literal text ([app.md](../reference/app.md) states both);
  and the Bot page shows no active attention summary, which
  [product.md](../product.md#desktop-workspace) and story S1 require while
  the [app.md](../reference/app.md) Bot page bullet omits it.
- Each desktop poll serializes the open Project's Records twice and reads every
  Project's Records to derive asks, so its cost grows with Record count.
  `task list --project` can use the Project and status index. A workspace-wide
  status filter still scans Tasks. Reopen on a visibly slow workspace.
