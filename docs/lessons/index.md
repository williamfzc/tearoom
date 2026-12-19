---
type: index
title: Lessons
description: Durable engineering lessons supporting the target Room kernel.
tags: [index, lessons]
timestamp: 2026-08-30
---

# Lessons

Lessons preserve reasoning that supports the target design. They do not replace
[product.md](../product.md), the implementation-gap record in
[architecture/status.md](../architecture/status.md), the target contracts in
[reference/](../reference/index.md), or the proof registry in
[../evaluations.md](../evaluations.md). A lesson that describes a legacy
implementation is evidence for migration, not a normative contract.

| Document | Rule |
|---|---|
| [invariants-belong-in-the-store.md](invariants-belong-in-the-store.md) | A shared rule lives below every client |
| [cross-process-locking.md](cross-process-locking.md) | Verify filesystem coordination with independent processes |
| [flag-parsing.md](flag-parsing.md) | Accept the argument order callers naturally emit |
| [borrowed-from-consensus.md](borrowed-from-consensus.md) | Order once, make retries safe, and use freshness only for real protocol preconditions |
| [rival-falsification.md](rival-falsification.md) | Build the cheapest rival and measure before claiming an advantage |
| [orca-event-restraint.md](orca-event-restraint.md) | Gate waking before opening turns, separate read streams from execution proof, and keep recovery bounded |
| [swarm-observability-and-discipline.md](swarm-observability-and-discipline.md) | Surface two-line live Worker intent, causal Activity routing, and pointer-only Bot coordination without new entities |
| [buzz-workspace-and-harness.md](buzz-workspace-and-harness.md) | Frame activity by outcome, protect active local runs from idle sleep, keep unknown availability honest, and refuse heavy server sprawl |

These are retained because the wrong implementation can look correct until a second client or process appears.
