---
type: architecture
title: Layers and dependency direction
description: Package ownership and dependency direction for Bot, Room, and Record and the herdr-core runtime.
resource: src/
tags: [architecture, boundaries, layering, clean-break]
timestamp: 2026-12-01
---

# Layers and dependency direction

Dependencies point strictly inward, and every production source file obeys the
300-line budget (`make line-budget` with an empty `scripts/line-baseline.txt`).
Pre-cutover modules still present in the current tree (`src/tasks.rs`,
`src/herdr/`, `src/lan/`, `src/store/{catalog,encoding,recovery}.rs`,
`src/cli/{tasks,roles,room_roles,room_herdr}.rs`, `src/collab/{state,herdr}.rs`,
`src/collab/dispatch/{mediation,task}.rs`,
`app/src/{workspace,role_setup,room_creation,room_roles,task_directory}.rs`) are
tracked for clean-break deletion in [status.md](status.md#bot-model-cutover).

| Layer | Package or owner | Responsibility |
|---|---|---|
| Domain | `src/core.rs` | Bot, Room (optional acyclic `parent`), and Record types; known-author rule; content compaction and idempotency fingerprints |
| Persistence | `src/store.rs`, `store/{bots,rooms,records,dispatch_db}.rs` | Single global workspace root, format-5 hybrid Store (`tearoom.sqlite` WAL + `bots/` & `rooms/<id>/files/`), atomic SQLite transactions |
| Application | `src/collab.rs`, `collab/{bot_home,progress,runtime}.rs`, `collab/dispatch/{routing,propagate}.rs` | Bot-home cwd file generation (`AGENTS.md`/`CLAUDE.md`), `hc` panel lifecycle & idle release on delivery, prompt delivery & trust framing, one-hop child→parent state-event propagation, delivery recovery, progress projection |
| Application | `src/mentions.rs` | Addressing parser and single owner of Bot-name validity |
| Outside | `src/hc.rs` | Embedded `herdr-core` JSON-RPC client |
| Outside | `src/cli.rs`, `cli/{bots,rooms,room_info,room_bots,room_delete,send_read,collaboration,service*}.rs`, `src/main.rs` | CLI parsing and output, single-workspace service control, process entry |
| Outside | `app/src/{lib,dashboard,bot_commands,room_commands,agent_discovery,terminal,cli_runner}.rs`, `app/ui/` | Optional desktop Tauri window; `cli_runner.rs` is the single place the desktop locates and invokes the `tearoom` CLI |

## Layer boundaries

- **Domain (`src/core.rs`):** imports no project package; never imports a
  scheduler, launcher, or Agent runtime.
- **Persistence (`src/store.rs`):** enforces format 5, single-Room appends,
  cycle-free `parent` pointers, and known-author checks inside atomic SQLite
  WAL transactions. It never filters records by author/addressing,
  authenticates processes, caches child lists, or mixes delivery/panel state
  into the `records` table.
- **Application (`src/collab.rs`):** depends on `core` and `store`; neither may
  depend on `collab`. Owns Bot-home generated files, `hc` panel routing,
  child→parent state-event propagation, and progress projection.
- **Outside (`cli/`, `app/`, `hc.rs`):** peer human and machine interfaces that
  own formatting and UI transport, never shared invariants. Design both for
  **intent parity** rather than cloning UI interactions
  ([product.md](../product.md#interfaces-app-and-cli)). All invariant-bearing
  desktop mutations invoke the `tearoom` CLI so validation, service activation,
  and refusal wording keep one owner. `tearoom hc update` stays disabled so the
  embedded runtime cannot replace the Tearoom binary.

## Clean-break dependency checks

1. `core` has no import path to persistence, collaboration, or CLI.
2. Persistence ships one format (format 5) with no dual Store or compatibility
   layer.
3. No Store operation authenticates processes or enforces permission-based
   admission; only known-author validation applies on append.
4. `src/hc.rs` stays a pure terminal JSON-RPC client with no Room semantics.
5. CLI, app, tests, and docs use one vocabulary (`Bot`, `Room`, `Record`) with
   no retired aliases.
6. Collaboration state stays outside core Record streams.

## Related

- [persistence.md](persistence.md)
- [collaboration.md](collaboration.md)
- [status.md](status.md#bot-model-cutover)
- [../domain/concepts.md](../domain/concepts.md)
