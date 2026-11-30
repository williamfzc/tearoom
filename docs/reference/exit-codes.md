---
type: reference
title: Exit codes
description: Authoritative machine-readable CLI outcomes.
resource: src/cli.rs
tags: [reference, contract, cli, agents]
timestamp: 2026-11-30
---

# Exit codes

## Contract

| Code | Meaning |
|---|---|
| 0 | Operation succeeded; an empty `read` is still success |
| 1 | Invalid command, validation error (including unknown `author`, cyclic `parent`, or non-`local` `device`), unknown room/bot reference, or store/runtime error including an idempotency conflict |
| 4 | Workspace cannot be opened (missing or incompatible format version) |

Agents should branch on the documented code rather than parse prose. Code `4`
must never be treated as success because workspace state is unknown. No legacy
exit class is reserved for compatibility.
