---
type: architecture
title: Implementation status
description: Implementation boundaries and remaining acceptance for the Format-6 main crate and desktop cutover.
tags: [architecture, status]
timestamp: 2026-12-08
---

# Implementation status

This page is the sole implementation-gap source against
[../product.md](../product.md). Decisions and retirements live in
[../log.md](../log.md), layer boundaries in [layers.md](layers.md), and
executable/hand-run proof in [../evaluations.md](../evaluations.md).

## Format-6 cutover

The main Rust crate and [desktop app](../reference/app.md) use the Format-6
Bot, Project, Task, and Worker contracts. The desktop uses the same Store and
CLI and presents decoupled Projects (pure Task boards in the upper rail), Bots
Direct Chat (lower rail + decoupled Settings modal), and a Task Side Peek with
Completion criteria, inline `Status`/`Assignees` controls, a conditional
active-Worker bar, Decision cards, and a unified chronological Timeline.

| Boundary | Automated proof | Remaining acceptance |
|---|---|---|
| Store and CLI | Format gate, entity and Record contract, status and inbox transactions, caller-controlled replay | Real-Agent journey evidence |
| Desktop | Tauri IPC integration and Chromium renderer scenarios for first run → focused Thread composer, rail hierarchy, Task card and peek focus return, asks/Wakes, Worker lifecycle, board disclosures, and terminal overlays | Native desktop and real-Agent journey evidence |
| Bot sessions | Mock Agents and embedded hc exercise aggregated knocks (including `done` resting sessions and opt-in `ready: quiet` templates via native `hc` env launch), explicit acknowledgment, crash recovery, idle release, and Plan takeover | Real-Agent readiness (`agy`, `opencode`, custom `hc` templates) and multi-turn walks |
| Workers | Mock Agents and embedded hc exercise one-shot report, `{prompt}` exit-settled custom CLI Workers, `--model` passthrough, the blocked boundary, and recovery across a lost launch reply | Real-Agent and distinct-CLI reviewer walks |
| Wakes | Project clocks (`now`/`at`/`in`/`every`/`cron`+IANA `tz`), command lifecycle, isolated `worker` wakes with `notify` restraint, `pause`/`resume`/`trigger` controls, `tearoom wake` CLI, Task wait binding, and replaced-Wake regression coverage | Real-Agent wait, release, resume, and scheduled Worker routine walk |

Automated checks and historical Format-5 evidence are indexed in
[evaluations.md](../evaluations.md). S1–S10 require fresh Format-6 real-Agent runs.

## Known open gaps

- Real-Agent hand-run validation for the 2026-12-07 `herdr-core` compatibility
  and Wake upgrades (`agy` turn-2 `done` knock, bundled `opencode` OSC 7501
  plugin, custom `hc` `ready: quiet` template Bot, `{prompt}` custom CLI
  Worker, and live `cron` + isolated `worker` Wake routine) remains open;
  unit, Tauri IPC, and embedded-`hc` service integration proofs pass.
- LAN, iOS, and multi-machine remote execution remain deferred.
- Linux service/runtime verification, automatic hc-server crash recovery,
  detached child process cleanup, and signed/notarized desktop bundles remain
  open. Confirmed manual hc restart is available through
  `tearoom service restart-hc --confirm` and Settings → **Runtime & recovery**.
- The Format-6 desktop has not been walked in the native Tauri window: its IPC
  runs in Tauri's test runtime and its renderer in Chromium against controlled
  IPC. The [IPC suite](../../app/tests/app_commands.rs) attaches and detaches
  live Bot, Worker, and Wake terminal fixtures against embedded hc.
- One renderer behavior lags the product: a Task's title, description, and
  tags are edited through one form rather than in place.
- The [desktop frontend cutover](desktop-frontend.md) is in progress on the
  migration branch. The Vite bundle uses typed workspace reads and IPC, and
  mounts React surfaces for the shell, navigation, Project Board, Bot page,
  Task sections, Settings, Terminal and shared editor. The coordinator still
  mounts imperative forms, Record timelines, media and recovery controls.
  Replacing the remaining hosts and pane and menu primitives is open, as is
  native acceptance on the integrated renderer.
- The desktop polls full Record histories to derive open asks, including the
  direct-chat ask counts in the Bot rail. Poll cost grows with Record count.
  `task list --project` can use the Project and status index. A workspace-wide
  status filter still scans Tasks. Reopen on a visibly slow workspace.
