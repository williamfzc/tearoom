---
type: lesson
title: Activity framing, wake hygiene, and local runtime ergonomics in Buzz
description: Source-verified takeaways from block/buzz@81fab771 and block/buzz-app@565d079f on semantic activity feeds, wake restraint, macOS keep-awake, cross-client contracts, and remote boundaries, plus what Tearoom adopts and refuses.
resource: docs/architecture/index.md
tags: [lesson, buzz, wakes, desktop, observability, remote]
timestamp: 2026-12-19
---

# Activity framing, wake hygiene, and local runtime ergonomics in Buzz

## Context

This note captures a read-only source audit of Block's Buzz repositories —
[`block/buzz@81fab771`](https://github.com/block/buzz/tree/81fab771919b78fa860319968e050f4c89a688c8)
and
[`block/buzz-app@565d079f`](https://github.com/block/buzz-app/tree/565d079f7ae01f05dd9b74b630045beaa403bf30)
— against Tearoom's Format-6 boundaries ([product.md](../product.md),
[collaboration.md](../architecture/collaboration.md),
[wakes.md](../architecture/wakes.md), and
[remote-servers.md](../architecture/remote-servers.md)).

## Source-verified patterns in Buzz

### 1. Semantic Activity Feed over raw transcripts

Buzz frames delegated work around **verb, object, and outcome** rather than raw
I/O dumps
([`VISION_ACTIVITY.md`](https://github.com/block/buzz/blob/81fab771919b78fa860319968e050f4c89a688c8/VISION_ACTIVITY.md)):

- **Outcome-first & mutate in place:** one action owns one row that updates
  from pending to executing to done or failed.
- **Never go dark:** silence, waiting, and timeouts are rendered states rather
  than empty space.
- **Curated default, raw on demand:** routine reads recede, writes and failures
  rise, and the raw rail stays a zoom level on the same truth.

### 2. Wake restraint and optional low-cost gating

Buzz applies explicit gating and cleanup rules to subscription and timer wakes:

- **Re-validate queued wakes before running:** `wake()` checks `current()`
  both when starting and while building the prompt so canceled or obsolete
  wakes are skipped without spending a model turn
  ([`wakes.ts`](https://github.com/block/buzz-app/blob/565d079f7ae01f05dd9b74b630045beaa403bf30/src/features/agent-harness/wakes.ts)).
- **Final-occurrence signal & end-of-turn hygiene:** `timerPrompt` flags
  `spent: true` on the last allowed run, `ATTENTION_REVIEW` instructs agents to
  remove obsolete watches and avoid empty acknowledgements, and `VOICE` keeps
  user-facing updates in plain language
  ([`attention-prompt.ts`](https://github.com/block/buzz-app/blob/565d079f7ae01f05dd9b74b630045beaa403bf30/src/features/agent-harness/attention-prompt.ts)).
- **Optional low-cost pre-classifier:** `decisions_ask` exposes a
  concurrency-bounded (4 slots) typed classifier (`yes_no` / `choice` / `score`)
  so cheap screening can sit in front of noisy triggers
  ([`decisions/agent-tool.ts`](https://github.com/block/buzz-app/blob/565d079f7ae01f05dd9b74b630045beaa403bf30/src/features/decisions/agent-tool.ts)).

### 3. Process-bound macOS idle-sleep protection

Buzz holds a single macOS `IOKit` `PreventUserIdleSystemSleep` assertion while
work asks for it and relies on macOS releasing it automatically if the process
exits or crashes
([`keep_awake.rs`](https://github.com/block/buzz-app/blob/565d079f7ae01f05dd9b74b630045beaa403bf30/src-tauri/src/keep_awake.rs)).

### 4. Cross-client mention and naming contracts

Buzz documents a versioned mention contract backed by portable JSON fixtures
([`mentions/README.md`](https://github.com/block/buzz-app/blob/565d079f7ae01f05dd9b74b630045beaa403bf30/src/bundled/mentions/README.md)):

- **Recipient vs. Reference:** separate addressing that notifies/wakes an agent
  from prose references that name an identity without waking it.
- **Contextual disambiguation labels:** qualify duplicate names (for example,
  owner prefix or short suffix) while always storing immutable IDs.

### 5. CLI desktop credential reuse and typed exit codes

`buzz-cli` falls back from an explicit private key to credentials paired from
the local desktop app (`buzz auth desktop pair`), reads large bodies from stdin
(`--content -`), and emits JSON stdout/stderr with semantic exit codes
(`0` ok, `1` user, `2` network, `3` auth, `4` other, `5` write conflict)
([`buzz-cli/README.md`](https://github.com/block/buzz/blob/81fab771919b78fa860319968e050f4c89a688c8/crates/buzz-cli/README.md)).

### 6. Honest availability, session boundaries, diagnostics, and remote delegation

- **Unknown is not Offline:** failed, pending, or disconnected presence reads
  stay `unknown` rather than claiming `offline`, and presence never grants
  lifecycle authority or permission to spawn a duplicate instance
  ([`agent-availability.md`](https://github.com/block/buzz/blob/81fab771919b78fa860319968e050f4c89a688c8/docs/agent-availability.md)).
- **Ordered session-control boundaries:** `SessionControls` lets compact/reset
  operations own a session boundary while subsequent deliveries reserve
  admission and wait cleanly without misdirected cancellation
  ([`session-control.ts`](https://github.com/block/buzz-app/blob/565d079f7ae01f05dd9b74b630045beaa403bf30/src/features/agent-harness/session-control.ts)).
- **Read-only offline session diagnostics:** a local viewer reconstructs Claude
  and Codex JSONL transcripts into wall-time inference/tool/idle lanes and
  token breakdowns without resuming the agent
  ([`session-debugging.md`](https://github.com/block/buzz-app/blob/565d079f7ae01f05dd9b74b630045beaa403bf30/docs/session-debugging.md)).
- **No substrate control channel & owner attestation:** remote agents
  communicate solely through the shared message layer after deploy
  ([`remote-agents.md`](https://github.com/block/buzz/blob/81fab771919b78fa860319968e050f4c89a688c8/docs/remote-agents.md)),
  and NIP-OA `auth` tags attest which human delegated an agent key without
  rewriting event authorship
  ([`NIP-OA.md`](https://github.com/block/buzz/blob/81fab771919b78fa860319968e050f4c89a688c8/docs/nips/NIP-OA.md)).

## Adopted in Tearoom and bounded candidates

### Adopted now

1. **Automatic macOS idle-sleep prevention in `tearoom __service`:**
   `src/cli/service_keep_awake.rs` holds `PreventUserIdleSystemSleep` (no new
   crates, no UI settings, no IPC commands) while local Workers are active, a
   Wake command is actively running (`WakeScheduler::has_running`), or a Bot
   mailbox holds unacknowledged non-attention items. It releases the assertion
   immediately on quiet ticks, recovery pauses/trips, `WorkspacePump` drop,
   `service stop`, or process crash.
2. **Wake hygiene guidance:** `src/skills/wakes.txt` directs Bots to cancel
   obsolete Wakes once resolved and stay quiet when a routine Wake produces
   nothing actionable.

### Bounded future candidates

These require no code today and stay gated on real usage or S11/S12 work:

- **Task Timeline polish:** tighten Worker/Task Activity rows around
  verb-object-outcome phrasing and in-place live progress updates.
- **Remote CLI pairing reuse (S11):** let local `tearoom` reuse hosts paired in
  the desktop app instead of duplicating pairing setup
  ([status.md](../architecture/status.md#server-and-laptop)).
- **Cross-host mention disambiguation:** share portable fixtures for duplicate
  Bot labels across paired deployments and keep body mentions distinct from
  wakeups.
- **Honest host availability:** keep disconnected or failed remote server reads
  distinct from confirmed offline hosts across sleeping-laptop journeys.
- **Offline diagnostics & optional pre-wake screening:** evaluate a read-only
  transcript timeline viewer or lightweight pre-wake classifier only if real
  Agent runs show debugging latency or noisy wake loops justify the cost.
- **Delegation provenance without substrate control (S12):** apply the
  no-substrate-control-channel principle and explicit caller/owner attribution
  when designing cross-deployment peer trust.

## Refused in Tearoom, with reopening conditions

- **Server-centric Nostr Relay + Postgres/Redis/S3 stack:** Refused; Tearoom
  stays local-first on SQLite + Markdown under `~/.tearoom` with direct device
  pairing. Reopen only if direct deployment pairing cannot satisfy a proven
  multi-user requirement.
- **Harness-coupled ACP/MCP runtime replacing embedded `herdr-core` PTY:**
  Refused; persistent PTYs + OSC 7501 support arbitrary CLIs verbatim and
  preserve live terminal rescue for humans and Bots. Reopen only if target CLIs
  converge on a protocol that retains interactive rescue.
- **Multi-surface sprawl (Git forge, voice huddles, canvases, plugin
  marketplace, clearance RBAC):** Refused; Tearoom keeps its four-entity
  budget (Bot, Project, Task, Worker) and local trust model.
- **Holding `PreventUserIdleSystemSleep` for resting warm Bot sessions or quiet
  future cron Wakes:** Refused; only active execution holds the assertion so
  idle laptops still sleep normally. Reopen only if real laptop usage proves
  quiet scheduled cron Wakes must prevent idle sleep.

## Related

- [../architecture/index.md](../architecture/index.md)
- [../architecture/collaboration.md](../architecture/collaboration.md)
- [../architecture/wakes.md](../architecture/wakes.md)
- [../architecture/remote-servers.md](../architecture/remote-servers.md)
- [../architecture/status.md](../architecture/status.md)
