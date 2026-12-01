---
type: index
title: Reference
description: Authoritative CLI, app, LAN face, exit-code, storage-layout, and Agent integration contracts.
tags: [index, reference, contract]
timestamp: 2026-11-30
---

# Reference

Machine-facing contracts for the **Bot, Room, and Record** model. Product scope
lives in [product.md](../product.md), pre-cutover implementation gaps in
[status.md](../architecture/status.md#bot-model-cutover), and proof in
[evaluations.md](../evaluations.md).

| Document | Contract |
|---|---|
| [cli.md](cli.md) | Command surface (`bot`, `room`, `send`, `read`, `collab`, `service`, `hc`, `skill`) |
| [app.md](app.md) | Optional desktop window (Task + Comments rooms and Bot Status pages) |
| [lan-face.md](lan-face.md) | Pre-cutover opt-in LAN HTTP face (deferred outside core cutover) |
| [exit-codes.md](exit-codes.md) | Machine-readable CLI outcomes |
| [storage-layout.md](storage-layout.md) | On-disk format-5 single-workspace layout |
| [agent-integration.md](agent-integration.md) | Per-Agent CLI setup over embedded `herdr-core`, OSC 7501 readiness, review limits |
