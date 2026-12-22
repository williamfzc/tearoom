---
type: index
title: Architecture
description: Layer ownership, Format-6 persistence, Project Bot sessions, task-bound Workers, Wakes, and implementation status.
tags: [index, architecture]
timestamp: 2026-12-12
---

# Architecture

Architecture explains how [product.md](../product.md) is realized; executable
proof lives in [../evaluations.md](../evaluations.md).

| Document | Concern |
|---|---|
| [layers.md](layers.md) | Package ownership, dependency direction, and clean-break Format-6 boundaries |
| [collaboration.md](collaboration.md) | `(Project, Bot)` `hc` sessions, push-hook delivery & trust framing, Task recovery, idle release, delivery recovery, local service |
| [workers.md](workers.md) | Task-bound stateless one-shot Workers — instantiation, turn-counter settlement, callback hooks, cooldowns, crash reconciliation |
| [wakes.md](wakes.md) | Standing Wake Records that let a Bot park on a command or time and be woken with the result |
| [persistence.md](persistence.md) | Single-workspace Format-6 SQLite + filesystem persistence, atomic `tasks.status` + audit Records, clean-break discipline |
| [desktop-frontend.md](desktop-frontend.md) | `pnpm` + Vite + TypeScript + React desktop UI architecture and the clean-break cutover record |
| [mcp.md](mcp.md) | Stdio MCP Apps (SEP-1865) server, embedded single-file Board bundle, shared workspace dispatch, and Phase 2 items |
| [remote-servers.md](remote-servers.md) | Deployment boundaries, headless `tearoom server`, device pairing, multi-host clients, and the mesh acceptance test |
| [status.md](status.md) | Sole implementation-gap source ([Format-6 cutover](status.md#format-6-cutover)) |

## Open-source references

- **`herdr-core`** is embedded directly (`tearoom hc`) as Tearoom's persistent
  PTY runtime, framed `terminal.attach` transport, `events.subscribe` event
  stream, OSC 7501 agent status protocol, and `~/.config/herdr-core/templates/`
  template layer ([Collaboration](collaboration.md),
  [Agent integration](../reference/agent-integration.md)).
  [`herdr-core` source](https://github.com/herdrdev/herdr-core) · [Herdr](https://herdr.dev)
- **Orca** informs the clean split between persistent Bots (control-plane
  coordinators with homes and memory), task-bound temporary one-shot Workers
  (with callback hand-back),
  Automations ([Wakes](wakes.md), [Workers](workers.md),
  [Orca event & recovery study](../lessons/orca-event-restraint.md)), and the
  `Host-as-Workspace` server separation ([Remote servers](remote-servers.md)).
  [Orca source](https://github.com/stablyai/orca) · [Bots quickstart](https://orca.dev/docs/bots)
- **Pi Durable** informs crash recovery: persist intent before calling `hc`,
  commit the outcome atomically with the event Record, and reconcile uncertain
  calls on restart without repeating ambiguous side effects.
  [Pi Durable package](https://github.com/earendil-works/pi/tree/main/packages/durable) · [Persist and Resume](https://github.com/earendil-works/pi/blob/main/packages/durable/README.md#persist-and-resume)
- **DeepSeek's `dsh-superagent` prototype** informs the Router/Bot-to-Worker
  split: keeping long-running coordination threads isolated from task-bound
  worker sessions and surfacing human-in-the-loop blockers cleanly.
  [Prototype source](https://github.com/deepseek-ai/dsh-superagent-prototype) · [Execution design](https://github.com/deepseek-ai/dsh-superagent-prototype/blob/main/docs/003-execution.md)
- **Temporal** separates completed activities recorded in history from external
  work whose completion was not yet persisted; replay reuses recorded
  completions and requires idempotency for external effects
  ([Wake proof plan](wakes.md#proof-plan-e10)).
  [Temporal source](https://github.com/temporalio/temporal) · [Activity Definition](https://docs.temporal.io/activity-definition)
- **Restate** journals delegated calls and results so recovery continues the
  original handoff cleanly ([Worker proof plan](workers.md#proof-plan)).
  [Restate source](https://github.com/restatedev/restate) · [Multi-Agent Orchestration](https://docs.restate.dev/ai/patterns/multi-agent)
- **Buzz** informs outcome-first activity framing, wake hygiene, process-bound
  macOS idle-sleep prevention, honest `unknown` vs `offline` availability, and
  remote delegation provenance without substrate control channels
  ([Buzz study](../lessons/buzz-workspace-and-harness.md)).
  [`block/buzz` source](https://github.com/block/buzz) · [`block/buzz-app` source](https://github.com/block/buzz-app)
