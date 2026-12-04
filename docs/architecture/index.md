---
type: index
title: Architecture
description: Layer ownership, single-workspace persistence, herdr-core collaboration delivery, wakes, and implementation status.
tags: [index, architecture]
timestamp: 2026-12-04
---

# Architecture

Architecture explains how [product.md](../product.md) is realized; executable
proof lives in [../evaluations.md](../evaluations.md).

| Document | Concern |
|---|---|
| [layers.md](layers.md) | Package ownership, dependency direction, clean-break checks |
| [collaboration.md](collaboration.md) | Bot panels, prompt delivery & trust framing, one-hop child→parent state events, recovery, local service |
| [wakes.md](wakes.md) | Wake Records that let a Bot park on a command, a time, or the outside world and be woken with the result (design, not implemented) |
| [persistence.md](persistence.md) | Single workspace Store seam, format-5 append/read contract, clean-break cutover |
| [status.md](status.md) | Sole implementation-gap source ([Bot-model cutover](status.md#bot-model-cutover)) |
