---
type: index
title: Architecture
description: Layer ownership, single-workspace persistence, herdr-core collaboration delivery, wakes, and implementation status.
tags: [index, architecture]
timestamp: 2026-12-05
---

# Architecture

Architecture explains how [product.md](../product.md) is realized; executable
proof lives in [../evaluations.md](../evaluations.md).

| Document | Concern |
|---|---|
| [layers.md](layers.md) | Package ownership, dependency direction, clean-break checks |
| [collaboration.md](collaboration.md) | Bot panels, prompt delivery & trust framing, one-hop child→parent state events, the plan Record, recovery, local service |
| [wakes.md](wakes.md) | Wake Records that let a Bot park on a command, a time, or the outside world and be woken with the result (shipped on the CLI) |
| [dispatches.md](dispatches.md) | One-shot workers a Bot sends into a task — a dispatch Record, a dedicated worker panel, and one event that wakes the dispatcher (design, not implemented) |
| [persistence.md](persistence.md) | Single workspace Store seam, format-5 append/read contract, clean-break cutover |
| [status.md](status.md) | Sole implementation-gap source ([Bot-model cutover](status.md#bot-model-cutover)) |

## Open-source references

- **Orca** informs how Tearoom presents Bot attention and delegates work. See
  [Wakes](wakes.md) for scheduled checks that let a Bot end its turn and
  [Dispatches](dispatches.md) for one-shot workers that report back to their
  dispatcher. [Orca source](https://github.com/stablyai/orca) · [Bots quickstart](https://orca.dev/docs/bots)
- **Pi Durable** is a reference for crash recovery. Its scheduler resumes from
  committed checkpoints, reuses an existing submission on duplicate request IDs,
  and requires idempotency for replayable external effects. For Tearoom's wake
  occurrences and worker runs, the pattern to study is storing intent before
  calling `hc`, committing the outcome with the event, and reconciling uncertain
  calls on restart. The Agent still starts fresh from Room history.
  [Pi Durable package](https://github.com/earendil-works/pi/tree/main/packages/durable) · [Persist and Resume](https://github.com/earendil-works/pi/blob/main/packages/durable/README.md#persist-and-resume)
- **DeepSeek's dsh-superagent prototype** is a reference for routing an incoming
  request to an isolated worker, returning its result to the originating
  conversation, and surfacing requests that need a person. Its router and worker
  split is useful when comparing Tearoom's dispatch and callback design.
  [Prototype source](https://github.com/deepseek-ai/dsh-superagent-prototype) · [Execution design](https://github.com/deepseek-ai/dsh-superagent-prototype/blob/main/docs/003-execution.md)
- **Temporal** separates completed Activities recorded in Event History from
  external work that may have succeeded before its completion was recorded.
  Replay reuses recorded completions. An unrecorded completion may be retried,
  which makes external idempotency a separate concern. This is a reference for
  the lost launch reply case in the [Wake proof plan](wakes.md#proof-plan-e10).
  [Temporal source](https://github.com/temporalio/temporal) · [Activity Definition](https://docs.temporal.io/activity-definition)
- **Restate** journals the routing decision, delegated call, and result so
  recovery can continue the original handoff. Tearoom's equivalent decision
  is the target already named by the dispatch Record. The callback recovery
  case is in the [Dispatch proof plan](dispatches.md#proof-plan).
  [Restate source](https://github.com/restatedev/restate) · [Multi-Agent Orchestration](https://docs.restate.dev/ai/patterns/multi-agent)
