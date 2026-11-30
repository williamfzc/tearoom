---
type: index
title: Tearoom knowledge base
description: Entry point to Tearoom's product design, implementation status, contracts, and evidence.
tags: [index]
timestamp: 2026-11-30
---

# Tearoom documentation

[**product.md**](product.md) is the sole source of product facts: Bot, Room,
Record, invariants, refusals, and completion standard. This index only routes
readers.

## Source hierarchy

- [product.md](product.md) — authoritative product facts
- [architecture/status.md](architecture/status.md#bot-model-cutover) — sole implementation-gap source
- [evaluations.md](evaluations.md) — executable proof and hand-run evidence
- [reference/](reference/index.md) — machine-facing CLI, app, storage, and Agent contracts
- [log.md](log.md) — historical decisions and retirements (not normative)

## Where to go

| Path | What lives there |
|---|---|
| [product.md](product.md) | Authoritative product: Bot, Room, Record, state-event propagation, invariants, refusals |
| [evaluations.md](evaluations.md) | Proof source: S1–S7 journeys, E1–E8 registry, hand-run evidence |
| [domain/](domain/index.md) | Entity fields, S1–S7 user stories, and open questions |
| [architecture/](architecture/index.md) | Layers, persistence, `herdr core` delivery & event propagation, and status |
| [reference/](reference/index.md) | CLI, desktop/phone app, LAN face, exit codes, storage layout, Agent integration |
| [operations/](operations/index.md) | Build and release runbooks |
| [lessons/](lessons/index.md) | Durable engineering lessons |
| [log.md](log.md) | Dated decision and retirement log |

## Reading order

1. [product.md](product.md) — product facts
2. [domain/concepts.md](domain/concepts.md) — Bot, Room, and Record rules
3. [architecture/status.md](architecture/status.md) — implementation gap
4. [evaluations.md](evaluations.md) — proof and hand-run evidence
5. [reference/index.md](reference/index.md) — machine-facing contracts
6. [operations/index.md](operations/index.md) — build and release runbooks, when needed
