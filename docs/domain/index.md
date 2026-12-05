---
type: index
title: Domain
description: Tearoom's Bot, Room, and Record concepts, S1–S10 journeys, and open design questions.
tags: [index, domain]
timestamp: 2026-12-05
---

# Domain

Three entities: **Bot**, **Room** (with optional acyclic `parent` for project
management Rooms and child task Rooms), and **Record** (append-only, known
authors). [product.md](../product.md) owns product scope;
[status.md](../architecture/status.md) owns implementation gaps;
[evaluations.md](../evaluations.md) owns proof.

| Document | Concern |
|---|---|
| [concepts.md](concepts.md) | Entity fields, Bot home semantics, write/read contract, boundary behaviour, trust model |
| [user-stories.md](user-stories.md) | Ten acceptance journeys (S1–S10; S10 is specified ahead of the walk that would close it) |
| [open-questions.md](open-questions.md) | Unsettled design and runtime questions |
