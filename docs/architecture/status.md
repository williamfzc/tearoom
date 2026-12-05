---
type: architecture
title: Implementation status
description: Implementation boundaries and remaining acceptance for the Format-6 main crate and desktop cutover.
tags: [architecture, status]
timestamp: 2026-12-05
---

# Implementation status

This page is the sole implementation-gap source against
[../product.md](../product.md). Decisions and retirements live in
[../log.md](../log.md), layer boundaries in [layers.md](layers.md), and
executable/hand-run proof in [../evaluations.md](../evaluations.md).

## Format-6 cutover

Milestone 1 cuts the main Rust crate over to Format 6. The
[storage layout](../reference/storage-layout.md) and [CLI reference](../reference/cli.md)
define the workspace and command contracts. The Tauri desktop still uses the
Format-5 command surface and is the next milestone.

| Boundary | Milestone 1 proof | Remaining acceptance |
|---|---|---|
| Store and CLI | Format gate, entity and Record contract, status and inbox transactions, caller-controlled replay | Desktop command integration |
| Bot sessions | Mock Agents and embedded hc exercise aggregated knocks, explicit acknowledgment, crash recovery, idle release, and Plan takeover | Real-Agent readiness and multi-turn walks |
| Workers | Mock Agents and embedded hc exercise one-shot report and exit settlement, the blocked boundary, and recovery across a lost launch reply | Real-Agent and distinct-CLI reviewer walks |
| Wakes | Project clocks and command lifecycle, Task wait binding and replaced-Wake regression coverage | Real-Agent wait, release, and resume walk |

Automated checks and historical Format-5 evidence are indexed in
[evaluations.md](../evaluations.md). S1–S10 require fresh Format-6 real-Agent runs.

## Known open gaps

- The pinned hc send guard accepts `idle`, so a CLI that stays in `done`
  requires manual intervention or a verified readiness adapter for another
  automated knock. See [Agent integration](../reference/agent-integration.md).
- Desktop and browser journeys stay with the desktop cutover. LAN and iOS are deferred.
- Linux service/runtime verification, hc-server crash recovery, detached
  child process cleanup, and signed/notarized desktop bundles remain open.
