---
type: index
title: Reference
description: Authoritative CLI, app, LAN face, exit-code, Format-6 storage-layout, and Agent integration contracts.
tags: [index, reference, contract]
timestamp: 2026-12-08
---

# Reference

Machine-facing contracts for the **Bot, Project, Task, and Worker** model.
Product scope lives in [product.md](../product.md), Format-6 implementation
gaps in [status.md](../architecture/status.md#format-6-cutover), and proof in
[evaluations.md](../evaluations.md).

| Document | Contract |
|---|---|
| [cli.md](cli.md) | Command surface (`bot`, `project`, `task`, `worker`, `service`, `hc`, `skill`) |
| [app.md](app.md) | Optional desktop window (Project Thread/Tasks, Task Side Peek + active Workers, Terminal Side Peek) |
| [lan-face.md](lan-face.md) | Pre-cutover opt-in LAN HTTP face (deferred outside core cutover) |
| [exit-codes.md](exit-codes.md) | Machine-readable CLI outcomes |
| [storage-layout.md](storage-layout.md) | On-disk Format-6 single-workspace layout and SQLite DDL |
| [agent-integration.md](agent-integration.md) | Per-Agent CLI setup over embedded `herdr-core`, OSC 7501 readiness, review independence |
