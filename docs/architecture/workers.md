---
type: architecture
title: Workers
description: Task-bound one-shot execution instances over herdr core — instantiation, instance-bound settlement, diagnostic tail, inbox callbacks, and crash recovery.
tags: [architecture, worker, execution, hc, orchestration]
timestamp: 2026-12-13
---

# Workers

This document defines the **Worker** execution plane over `herdr core` (`hc`)
for [product.md](../product.md) and [concepts.md](../domain/concepts.md#worker).
It replaces the unshipped `dispatches.md` draft (which overloaded Bot identity
and Room rosters). Implementation status lives in
[status.md](status.md#format-6-cutover).

## Worker admission policy

Workspace Settings and `tearoom worker policy` own the global catalog of
runtimes that Bots and Wakes may spawn. The default permits only `pi`, with no
model override and no arbitrary custom command. `Store::spawn_worker_with_meta`
revalidates the final argv for Bot and Wake origins, so CLI, desktop IPC, Wake
runtime launch, and recovery through that entry point share one decision. A
rejected launch appends `worker_policy_denied` to the Task with the requested
basename and reason. Policy changes are stored in `workspace_settings`.

This is a guard against mistaken or unapproved Agent selection, not an OS
sandbox. Local Bots can still execute other programs through their shell, and
`--as owner` is not a cryptographic identity boundary. Hard restrictions need
PATH, credential, filesystem, or OS-user isolation.

## Why Workers exist

A **Bot** is a persistent collaborator with `SOUL.md`, `MEMORY.md`, and a
Project-scoped conversation session (`(Project, Bot)`). Doing heavy, parallel,
or multi-step execution inside that Project session fills its context window
with tool noise, blocks concurrent tasks behind one serial queue, and forces
awkward compromises.

A **Worker** is a temporary, stateless, **one-shot** execution instance — like
an instance created from a class — bound strictly to one **Task**:

- Instantiated from an Agent CLI command (via a detected preset or explicit
  argv), a `prompt`, and an optional [working directory](../domain/concepts.md#worker).
- Runs in its own `hc` terminal without inheriting a Bot session or home.
- Writes interim notes and one explicit `worker report` onto its bound **Task**.
- On settlement, freezes its result (or records `empty` with a bounded
  diagnostic terminal snapshot for troubleshooting), atomically inserts one
  callback entry for an eligible Bot caller, and tears down its `hc` terminal.
  Any follow-up fix or independent review spawns a fresh Worker reading Task
  history and `tasks/<id>/files/`.

## Instantiation and addressing

A Bot (from a Project session) or the owner instantiates a Worker via:

```text
tearoom worker spawn --task <task> (--agent <preset> [--model <model>] | --command <program> [--arg <arg>...]) --prompt <text> [--cwd <dir>] [--idempotency-key <key>]
```

- **Preset & model passthrough:** `--agent <preset>` resolves locally detected
  presets (`claude`, `codex`, `agy`, `pi`, `opencode`) and optional `--model
  <model>` appends the CLI's native model flag verbatim so callers do not hand-
  assemble raw argv just to switch models. The `pi` preset also carries the
  bundled lifecycle extension; Wake Workers use the same resolver, and old
  stored bare-Pi commands are repaired at launch.
- **Launch-with-prompt mode for non-OSC CLIs:** when `--command` (or its
  `--arg` list) contains the literal `{prompt}` placeholder, Tearoom substitutes
  the compiled Worker execution envelope directly into `argv` at launch time
  instead of waiting for OSC 7501 `idle` and pasting via `terminal.send`. The
  Worker transitions straight to `running` on spawn and settles strictly on
  process exit (or explicit `worker stop`) using `worker report` and exit code.
  This is the zero-adapter path for non-interactive CLIs (`opencode run`,
  `claude -p`, `trae`, `freebuff`, custom model scripts); see
  [agent-integration.md](../reference/agent-integration.md#onboarding-custom-models-and-unsupported-clis).

- **Caller binding:** for a Bot, `TEAROOM_TASK` takes precedence over
  `TEAROOM_PROJECT`. With neither set, the Bot's Direct Project is used.
  Owner launches have no Bot caller. See [callback routing](../domain/concepts.md#worker).
- **Task status guard & atomic transition:** `worker spawn` runs through the
  Store's single Task transition boundary:
  - Refuses closed Tasks (`delivered` or `canceled`).
  - If the Task is `todo`, atomically updates `tasks.status = 'in_progress'`
    and appends a `task_status` audit Record alongside the `workers` row and
    `worker_spawn` Record in one SQLite `BEGIN IMMEDIATE` transaction.
  - Supports `--idempotency-key` so a Bot retrying after a crash receives the
    original `worker_id` instead of spawning a duplicate Worker.
- **No Bot roster coupling:** a Worker never needs to belong to any Project
  roster and never signs Records under a Bot `id`; its immutable `worker_id`
  (`w-<8hex>`) is its author on `task_records`.
- **Environment:** the `hc` process starts with `TEAROOM_WORKER=<worker-id>`,
  `TEAROOM_TASK=<task-id>`, `TEAROOM_TASK_FILES=<workspace>/tasks/<task-id>/files`,
  and `TEAROOM_HOME` (when non-default). Its terminal carries labels
  `tearoom.workspace`, `tearoom.task`, and `tearoom.worker=<worker-id>`.

## Worker prompt envelope and write rules

The Worker's first prompt is a compact execution envelope:

1. The standing rule: *nobody reads this terminal; report your result with
   `tearoom worker report --text "..."` and end your turn; if you need a
   decision, make it your report.*
2. The bound Task (`#number`, title, description pointer, `TEAROOM_TASK_FILES`,
   `tearoom task read --task <id>`).
3. The caller's `prompt` clearly framed as task content.

Strict write guards on `TEAROOM_WORKER`:

- A Worker may write only to its own bound `task_id`, using `author =
  <worker-id>`. Writes are accepted while `workers.state == 'running'`; an
  inline-prompt command containing `{prompt}` may also report while its state
  is `launching`, because the process can report before the launch reply moves
  it to `running`. Once settled, every subsequent write from that `worker_id`
  is refused (exit 1).
- Writing to any other Task, writing to any Project, mutating `tasks.status`,
  creating wakes, canceling other Workers, or calling `worker spawn` is refused
  (exit 1). Intra-turn parallelism uses the Agent's own subagents; cross-turn
  splits are returned to the Bot via `worker report`.
- These guards apply to Tearoom operations. An Agent process still has
  the OS user's filesystem permissions. Workers must leave Bot memory alone.

## Lifecycle and settlement

```text
pending ─► launching ─► running ──► done | empty | failed | canceled | lost | unconfirmed
                                          │
                                          └─► terminal killed (except unconfirmed/blocked)
```

### Settlement rules

A Worker is settled **once**, checked in strict priority order on each service
tick so explicit cancellation always wins:

| Priority | Ending | Evidence |
|---|---|---|
| 1 | `canceled` | Explicit `worker stop`, or the bound Task transitions to `delivered` or `canceled` (stop intent persisted in SQLite inside the status transaction). Terminal is killed immediately. |
| 2 | `lost` | The `hc` terminal disappeared after launch was accepted while `running`. |
| 3 | `failed` / exit settlement | Process exited: `failed` if non-zero before the run ever started; if exited non-zero after writing a report, exit code/signal evidence is preserved explicitly in `worker_done` (never hidden as clean success); otherwise `done` with a `worker report` or `empty` without one. |
| 4 | `done` or `empty` (live completion) | Bound to the exact `hc` terminal instance (`address`), pre-submit baseline, and verified end signal (`working` → clean `idle`/`done` without intervening unrecovered `blocked`/`error`). Settles `done` with `result_seq` if a `worker report` landed, or `empty` if none landed. |
| 5 | `unconfirmed` | Two minutes after prompt submission, the run never started and the terminal is still live (skipped for non-OSC one-shot presets that settle strictly by process exit or cancel). Terminal is left intact for owner inspection until Task close or explicit stop. |

Critical `herdr-core` invariants verified against the pinned `herdr-core`
source:

- **`hc.turn` alone is NOT sufficient for settlement:** `herdr-core` increments
  a terminal's turn counter every time root status leaves `working` —
  including `working → blocked`, `error`, and `clear`. Polling that misses a
  brief `blocked` transition could mistake a higher `turn` + `idle` for clean
  completion. Settlement therefore binds to the exact terminal `address`,
  pre-submit baseline, and verified clean end transitions; any `blocked`/`error`
  boundary resets tracking until the terminal is observed `working` again and
  then cleanly ending (or exits).
- **`blocked` / `error` never settles a Worker:** a terminal stuck on login,
  permissions, or an interactive prompt stays `launching` or `running`, raises
  `Needs you` (`blocked`) on the Task for the owner, and — once per
  `(worker_id, turn, state)` episode — appends an idempotent `worker_blocked`
  audit Record (with `activity` and a bounded `diagnostic_tail`) and enqueues a
  `worker_blocked` item into `caller`'s `bot_inbox` so the managing Bot wakes
  up. The managing Bot (or owner) can inspect the live terminal with
  `tearoom worker read --worker <id>` and send text, named keys, or an interrupt
  via `tearoom worker input --worker <id> (--text <text> | --key <key>... | --interrupt)`
  (audited as `worker_input` on the Task), stop the Worker via `worker stop`,
  or escalate to `@owner` on the Task. Workers themselves are refused from
  reading or sending input to Worker terminals.
- **Diagnostic tail is troubleshooting evidence only, never formal result:**
  `hc terminal.read` returns a screen/scrollback slice with no turn boundary
  (it may contain prompts, approval menus, or raw tool logs). When a Worker
  exits non-zero (`failed`) or ends without calling `worker report` (`empty`),
  Tearoom reads and persists a bounded `diagnostic_tail` (trimmed meaningful
  trailing lines) before `terminal.rm` cleanup, never promoted into `result_seq`
  or formal acceptance evidence. If `diagnostic_tail` or `blocked` activity
  matches an explicit usage or rate limit, Tearoom records a shared advisory
  cooldown in `workspace_settings` (`worker_cooldowns`) surfaced by
  `tearoom worker policy show` (`cooldowns` / `recommendedAgent`) and in the
  caller inbox summary, without introducing implicit automatic retries.
- **Startup stall:** after 20 seconds of continuously observed live `unknown`
  during startup, an idempotent `worker_startup_stall` Task Record and eligible
  caller notification request inspection. This is not settlement or permission
  to resubmit or kill the process. A state change, missing panel, observation
  failure, or lost event stream resets the timer; restart begins a fresh timer,
  while the persisted Worker key prevents duplicate warnings. The existing
  120-second final deadline remains. On `unconfirmed` or `lost`, the available
  bounded terminal tail is diagnostic evidence, not a result.
- **Presets without reliable OSC 7501 status:** CLIs that do not emit reliable
  OSC 7501 lifecycle signals run in launch-with-prompt mode (`{prompt}` in
  `argv`), settling strictly on process exit (or explicit `worker stop`).
  Interactive CLIs without OSC 7501 and without `{prompt}` are never guessed as
  complete from silence.
- **Single-transaction settlement:** freezing `result_seq`, appending the
  `tearoom`-authored `worker_done` Record (idempotency key `worker:<wid>`),
  updating `workers.state`, and inserting the callback item into `bot_inbox`
  (with `source_key = worker:<wid>`) commit in one SQLite `BEGIN IMMEDIATE`
  transaction. Terminal teardown runs outside the transaction — `terminal.kill`
  followed by `terminal.rm` for live terminals, or direct `terminal.rm` for
  already-finished terminals — and is retried on subsequent ticks until `hc`
  confirms the terminal is removed (`cleaned_up = 1`). `unconfirmed` Workers
  intentionally skip automatic teardown (`cleaned_up = 0`) so their terminal
  can be inspected until explicit `worker stop` or Task close, and do not block
  service idle self-exit.

## Callback to `caller`'s `bot_inbox`

When a Worker settles (`done`, `empty`, `failed`, `canceled`, `lost`, or
`unconfirmed`), settlement appends one `worker_done` Record to `task_records`
and — if `caller` is a `(project_id, bot_id)` still on that Project — inserts
one unread item into `bot_inbox` (`source_key = worker:<wid>`). The Bot's
aggregated doorbell hook notifies the `(Project, Bot)` session to run
`tearoom project inbox --project <p>`
([collaboration.md](collaboration.md#mailbox-bot_inbox-and-doorbell-hooks)).

If `caller` is `owner`, or the calling Bot has left the Project, `worker_done`
is still recorded on the Task and zero `bot_inbox` rows are created. When the
calling Bot itself issued `worker stop`, `worker_done` is still recorded on the
Task with `notify_suppressed = "self_canceled"` and the redundant self-wakeup
in `bot_inbox` is skipped; stops issued by `owner`, another Bot, or Task close
still wake the caller Bot.
Notification policy and caller eligibility also apply to startup warnings;
recording or queuing one does not prove that the Bot received or acted on it.

## Concurrency slots, crash recovery, and service lifetime

- **Slots:** at most **8** active (`launching`/`running`) Workers per Task and
  **16** per workspace, with at most **2** interactive Workers cold-starting in
  `launching` simultaneously in `Dispatcher::pump` so concurrent PTY launches
  stagger cleanly. Excess `pending` Workers wait cleanly in FIFO order; they
  are never refused.
- **Durable launch intent & restart reconciliation:** launch intent is written
  to `workers` *before* calling `hc`, using a deterministic terminal name
  derived from `(workspace, worker_id)`. On service restart:
  - A live panel matching the name is adopted with its `address` and baseline
    intact.
  - A `running` Worker whose panel vanished becomes `lost`.
  - A `launching` intent with no panel becomes `unconfirmed` (never silently
    re-launched).
  - A run interrupted mid-prompt is never re-prompted: if already `working`, it
    is tracked from its live instance; otherwise `unconfirmed`.
- **Service lifetime:** any `pending`, `launching`, `running`, or uncleaned
  settled Worker keeps the local service alive until cleaned up; `service stop`
  kills all Tearoom-owned Worker terminals and marks interrupted `running`
  Workers `lost`.

## Refused in v1, with reopening conditions

- **Warm grace window (`120s` `idle`) and `worker send` follow-up.** Refused in
  v1 because Bot inbox batching can outlive a 2-minute window and warm reuse
  introduces expiry-vs-claim races and cross-turn report ambiguity. Follow-up
  fixes spawn a fresh Worker reading Task history and `tasks/<id>/files/`.
  Reopen once real-Agent journeys show cold-start context reload is the
  dominant bottleneck, adding atomic SQLite turn-claim locking.
- **Nested Worker spawning (`worker spawn` from inside a Worker, including
  synchronous `--wait`).** Even `max_depth = 1` deadlocks when all 8 Task
  slots fill with waiting parent Workers. Intra-turn parallelism stays inside
  the Agent's own subagents; cross-turn splits return to the Bot. Reopen only
  with dedicated slot reservation and cascade-cancel semantics.

## State machine and invariants

Worker persistence and execution live in `src/store/workers.rs`,
`src/store/worker_launch.rs`, and `src/collab/dispatch.rs`:

| State | Event | Guard | Next state / Side effect |
|---|---|---|---|
| `pending` | `Dispatcher::pump` | Task open, `!stop_requested`, task/workspace slot free, interactive `launching < 2` | CAS `launching` (`claim_worker_launch`), then `runtime.launch_worker` |
| `launching` | `advance_launch` (`idle \| done`) | `!stop_requested`, `baseline_turn.is_some()` | CAS `running` (`set_worker_running` + `worker_started`), then `submit_worker` |
| `launching` | `advance_launch` (concurrent `stop_requested`) | `set_worker_running` CAS misses and `stop_requested == true` | Settle `canceled` and `teardown` cleanly without error |
| `launching` | `report_worker` | Inline-prompt command and `!stop_requested` | Append `worker_report` Record and update `result_seq`; the launch reply still completes the transition to `running` |
| `running` | `report_worker` | `!stop_requested` | Append `worker_report` Record, update `result_seq` |
| `running` | `advance_running` (`idle \| done` or exit) | Clean turn end / exit observed | Atomic `settle_worker` re-reads `result_seq`; a successful exit is `done` if a report committed before settlement, otherwise `empty`; non-zero exit or signal is `failed` |
| Any active | `stop_worker` or Task close | `stop_requested = 1` | Next tick settles `canceled` (clearing `result_seq`) and `teardown` |

Invariants:
- **I-WORKER-STARTUP (Safety):** A startup warning does not submit, settle, or
  stop a Worker; at most one warning is recorded per Worker across restarts.
- **I-WORKER-1 (Safety):** Terminal states (`done`, `empty`, `failed`, `canceled`, `lost`, `unconfirmed`) never re-enter active states; `settle_worker` is idempotent.
- **I-WORKER-2 (Safety):** Once `stop_requested == true`, new reports are refused. Replaying an existing report returns its sequence without changing the latest or settled result.
- **I-WORKER-3 (Liveness):** Concurrent `stop_requested` during `launching → running` converges cleanly to `canceled` + `cleaned_up = true` without aborting `Dispatcher::pump`.
- **I-WORKER-4 (Safety):** `working → blocked → idle` never implicitly settles a Worker; only an armed `working → idle`/`done` edge or process exit settles it.
- **I-WORKER-5 (Liveness):** Inline-prompt Workers may report while `launching`, covering a command that finishes before the `hc` launch reply; interactive Workers still require `running`.
- **I-WORKER-6 (Safety):** Settlement makes its `done`/`empty` decision from `result_seq` read in the same transaction as `worker_done`; a stale Dispatcher snapshot cannot discard a committed report.
- Task, Project, and Bot-owned Project deletion all refuse while a Task's Workers still hold terminals. The shared deletion guard lives in `src/store/scope_deletion.rs`.

## Proof plan

- **Unit & mock runtime:** `worker spawn` atomically moves `todo` →
  `in_progress` and refuses closed Tasks; `TEAROOM_WORKER` write isolation
  refuses cross-Task/Project writes, post-settlement reports, and nested
  spawns; `working → blocked → idle` never false-settles; missing report
  settles `empty` with diagnostic tail separate from `result_seq`; non-zero
  exit preserves exit evidence; Task closure persists stop intent and cleans up
  terminals; slot caps queue cleanly.
- **Crash recovery:** the [lost launch reply test](../../tests/service/crash.rs)
  counts mock process starts independently of terminal retention and checks
  that one report and settlement refer to the original Worker after restart.
  Further failure cases include a crash before `hc` acknowledgement
  (`unconfirmed`, no duplicate launch), kill mid-prompt (no duplicate prompt),
  kill after settlement commit before terminal kill (callback preserved in
  `bot_inbox`, terminal swept on restart), concurrent `task status --set
  delivered` vs `worker spawn` serialized cleanly in SQLite.
- **Process-level & real Agent (`make journeys` + S3/S4/S8):** verify with at
  least two real Coding Agent CLIs covering cold start, parallel Workers,
  aggregated inbox callback, distinct-CLI review Worker, and zero leftover `hc`
  terminals.
