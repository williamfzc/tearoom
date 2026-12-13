---
type: lesson
title: Event restraint, watch boundaries, and restart recovery in Orca
description: Source-verified takeaways from stablyai/orca@d51f3e10 on waking restraint, read-only watch streams vs execution proof, and restart-recovery boundaries, plus what Tearoom keeps and refuses.
resource: docs/architecture/index.md
tags: [lesson, events, watch, recovery, orca]
timestamp: 2026-12-13
---

# Event restraint, watch boundaries, and restart recovery in Orca

## Context

This note captures a read-only source audit of
[`stablyai/orca@d51f3e10`](https://github.com/stablyai/orca/tree/d51f3e10ebd98a328b61a20247d237682dd127a0)
against Tearoom's Format-6 event paths (`src/cli/project_write.rs`,
`src/store/records.rs`, `src/collab/inbox.rs`, `src/collab/dispatch.rs`,
`src/collab/dispatch/wake_launch.rs`).

## Where Orca is restrained (and what it costs)

### Waking as a first-class budget

Orca decides whether an event deserves a new LLM turn before enqueueing work:

- **Liveness never wakes:** `heartbeat` rows are inserted already read and
  delivered ([`message-insert.ts#L76-L77`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/runtime/orchestration/db/messages/message-insert.ts#L76-L77)).
- **Deliberate worker pauses stay quiet:** `isDeliberateRest` filters rests
  where the worker is already waiting for mail, awaiting an answer to its own
  question, already reported, or waiting on open helper dispatches
  ([`worker-turn-stop-report.ts#L141-L171`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/runtime/orchestration/workers/turn-stops/worker-turn-stop-report.ts#L141-L171)).
- **Expired waits without deadline prompts stay static:** `runtimeBotWaits`
  posts a `wait-ended` card and deletes the wait without launching a turn
  ([`bot-waits.ts#L21-L70`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/bots/bot-waits.ts#L21-L70)).
- **Global passive PR waking was retired:** `BotPrWaker` is a deliberate no-op
  stub ([`bot-pr-events.ts#L1-L13`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/bots/bot-pr-events.ts#L1-L13)).
  Explicit `automations watch-pr` compiles into one `--once` deadline wait
  ([`automation-watch-pr.ts#L72-L96`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/cli/automations/automation-watch-pr.ts#L72-L96)),
  and `PRWatchService` writes status lines strictly between turns without waking
  the Agent ([`pr-event-delivery.ts#L42-L125`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/github/pr-watch/pr-event-delivery.ts#L42-L125)).

### Queue-by-default and idle-only FYI coalescing

- Async bot and group deliveries default to `delivery: 'queue'` so running turns
  are not interrupted
  ([`send-agent-turn.ts#L158`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/runtime/orchestration/turn-delivery/send-agent-turn.ts#L158)).
- `StructuredMailBurstWait` applies a 2-second coalesce delay only when the
  target session is idle and every pending message is normal FYI status;
  action-required mail (`worker_done`, `escalation`, `question`) wakes
  immediately and folds waiting FYIs into the same batch
  ([`structured-mail-coalesce.ts#L5-L30`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/runtime/orchestration/mailbox/structured-mail/structured-mail-coalesce.ts#L5-L30)).
- On restart, `RestoredMailRedrive` refuses to cold-start stopped sessions from
  historical unread mail
  ([`restored-mail-admission.ts#L1-L15`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/runtime/orchestration/mailbox/structured-pointer/restored-mail-admission.ts#L1-L15),
  [`restored-mail-redrive.ts#L8-L12`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/runtime/orchestration/mailbox/notifications/restored-mail-redrive.ts#L8-L12)).

### The complexity cost Tearoom does not pay

Because Orca pushes message bodies into chat queues (`whole_offer_operation_id`)
across structured-chat and PTY lanes, it must reconcile custody across three
layers (`messages`, `structured_mail_sends`, and session `queuedMessages`) and
downgrade ambiguous `unknown` deliveries into pointer-only cards
([`structured-mail-custody.ts#L210-L339`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/runtime/orchestration/mailbox/structured-mail/structured-mail-custody.ts#L210-L339)).
Tearoom avoids that entire reconciliation layer by keeping Records in SQLite as
the single source of truth and sending only short `[TEAROOM HOOK]` doorbells
over `hc`.

## Watch streams vs. execution proof, and restart recovery

### Read streams never prove execution

- `agentSession.subscribe` uses cursor/snapshot/reset catch-up (`snapshot` when
  behind or missing cursor, `reset` on epoch change) and explicitly neither
  keeps an Agent alive nor starts one
  ([`structured-agent-session-subscribe-method.ts#L36`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/runtime/rpc/methods/structured-sessions/subscriptions/structured-agent-session-subscribe-method.ts#L36),
  [`agent-session-subscriber-catch-up.ts#L117-L209`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/native-chat/agent-session-wire/publication/subscribers/agent-session-subscriber-catch-up.ts#L117-L209)).
- Host acceptance (`queued` or envelope acceptance) proves ownership, not
  provider execution
  ([`structured-agent-session-restart-continuation.ts#L34`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/native-chat/agent-session-wire/recovery/structured-agent-session-restart-continuation.ts#L34)).
  Execution proof requires provider-accepted submission and an attributed turn
  ([`bot-run-turn-watch.ts#L66-L108`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/bots/bot-run-turn-watch.ts#L66-L108))
  or verified terminal identity plus durable `worker_done` settlement
  ([`lifecycle-reconciliation.ts#L269-L300`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/runtime/orchestration/workers/lifecycle/lifecycle-reconciliation.ts#L269-L300)).
- External cloud delivery (`ConnectorPollClient`) uses `helloRev` fencing,
  WebSocket only as a poll doorbell, two-phase acks (`received` + `done`) for
  conversations vs `done`-only for triggers, and receipt-only reconciliation so
  `unsettled` deliveries across restarts never re-execute blindly
  ([`connector-delivery-acks.ts#L158-L178`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/connector-cloud/connector-delivery-acks.ts#L158-L178)).

### Three restart-recovery outcomes

1. **Resume execution:** Requires opt-in (`resumeWorkOnRestart` or explicit
   Resume), a durable once-only claim (`stage !== 'restart_resumed'`), and proof
   the session was `working`; sends a verify-before-continuing prompt instead of
   replaying the original prompt
   ([`worker-restart-resume.ts#L34-L104`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/runtime/orchestration/db/worker-dispatch/worker-restart-resume.ts#L34-L104),
   [`agent-session-restart-continuation.ts#L6-L31`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/shared/agent-session/lifecycle/stopping/agent-session-restart-continuation.ts#L6-L31)).
2. **Rebind or reconcile status only:** Workers interrupted while `resting` or
   `prompt`, in `starting` / `start_unknown`, or cut without auto-resume only
   rebind or emit deduplicated status/lost notices without prompting
   ([`restart-resume-holds.ts#L207-L212`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/runtime/orchestration/workers/restart-resume/restart-resume-holds.ts#L207-L212),
   [`restart-worker-stop-report.ts#L92-L148`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/runtime/orchestration/workers/turn-stops/restart-worker-stop-report.ts#L92-L148)).
3. **Stop or hold for human:** Automatic recovery halts when auto-resume is off,
   the pane was deliberately parked (`worktree-sleep`), live exit in another
   pane is unproven
   ([`agent-session-resume-ownership.ts#L177-L228`](https://github.com/stablyai/orca/blob/d51f3e10ebd98a328b61a20247d237682dd127a0/src/main/runtime/session-lifecycle/projection/agent-session-resume-ownership.ts#L177-L228)),
   the user already moved on (`movedOn`), or a second loss occurs.

## Adopted direction and explicit refusals for Tearoom

### Small bounded improvements to keep or adopt

1. **Reconnect settlement for already-reported Workers:** Wire
   `WorkerEventTracker::report_settles(worker.result_seq.is_some())` into
   `Dispatcher::advance_running` (`src/collab/dispatch.rs`) so a Worker that
   already committed `worker_report` settles `done` after a `WorkerPump`
   reconnect instead of timing out to `unconfirmed` and dropping `result_seq`.
   Do **not** settle from `hc.turn > baseline_turn` alone: as documented in
   [../architecture/workers.md](../architecture/workers.md#settlement-rules),
   `hc.turn` also increments on `blocked`/`error`.
2. **Initial `SOUL.md` read and doorbell counts:** Direct new Bot sessions
   (and the initial `[TEAROOM HOOK]`) to read `SOUL.md` first, and include
   per-`kind` unread counts in the doorbell summary.
3. **Idle coalesce and cold-launch throttle (if needed after real-Agent walks):**
   Add a short idle-only coalesce window for non-owner inbox items and a
   per-tick cold-launch cap in `InboxPump`.
4. **Debounced `blocked` / `error` alert (if needed):** Emit at most one
   deduplicated inbox alert per prolonged `blocked`/`error` episode for Workers,
   without adding bidirectional approval cards.
5. **Sleep-settle guard (if needed):** Compare monotonic vs. wall-clock jumps in
   the service loop so `WakeScheduler` pauses briefly after macOS wake before
   spawning commands.

### Refused in Tearoom, with reopening conditions

- **Pushing full payloads through wake hooks (whole-offer → pointer downgrade):**
  Partly adopted (recorded 2026-12-13). The doorbell inlines up to three unread items
  (bounded characters) read from durable Records, so a small complete batch
  skips the `project inbox` round trip; larger or truncated batches still point
  to `project inbox`. Still refused: delivery custody for pushed bodies. The
  inline preview is a convenience copy; `bot_inbox` + ack stays the only
  delivery truth, so no three-layer custody reconciliation is needed. Reopen
  only if Bots act on previews without acknowledging, or larger inline batches
  are measured to save Bot turns.
- **Global passive external event watchers (`BotPrWaker`-style):** Refused;
  future external watches should compile into one-shot `wake` Records with
  `until` and `run`/`when` gates. Reopen only if a multi-target external feed
  cannot be expressed via per-Task or per-Project wakes.
- **Provider-session resurrection and continuation prompts for one-shot
  Workers:** Refused; keep `Lost` settlement + caller Bot decision
  ([../architecture/workers.md](../architecture/workers.md#refused-in-v1-with-reopening-conditions)).
  Reopen only if one-shot Workers are replaced by long-lived stateful Workers.

## Related

- [../architecture/index.md](../architecture/index.md)
- [../architecture/collaboration.md](../architecture/collaboration.md)
- [../architecture/workers.md](../architecture/workers.md)
- [../architecture/wakes.md](../architecture/wakes.md)
- [../architecture/status.md](../architecture/status.md)
