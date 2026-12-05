---
type: architecture
title: Implementation status
description: Sole implementation-gap source — what the shipped code implements today against the Bot, Room, and Record target model.
tags: [architecture, status]
timestamp: 2026-12-05
---

# Implementation status

This page is the sole implementation-gap source against
[../product.md](../product.md). Decisions and retirements live in
[../log.md](../log.md), layer boundaries in [layers.md](layers.md), and
executable/hand-run proof in [../evaluations.md](../evaluations.md).

## Bot-model cutover

On 2026-11-30, the product, domain, architecture, and reference docs cut over
cleanly to **Bot, Room, and Record**. On 2026-12-01, the Rust CLI, SQLite
format-5 Store, collaboration runtime, single-workspace service, desktop Tauri
app (`Task + Comments` and `Bot Status`), and automated checks (`make check` and
`make check-browser`) completed the clean-break cutover on `main`. The deferred
LAN/iOS phone face (`src/lan*`, `phone-poll`) was removed from the build per the
[clean-break policy](../product.md#clean-break-policy) until reopened.

| Area | Target specification (docs) | Current shipped code (post-cutover) |
|---|---|---|
| Workspace & format | Single global workspace (`~/.tearoom` / `TEAROOM_HOME`), format-5 hybrid: `tearoom.sqlite` (WAL, `user_version = 5`, including `counters`, `rooms.number`, `rooms.kind`, and `room_tags`) + plain Markdown `bots/<id>/` and `rooms/<id>/files/`. | Shipped in `src/store.rs` and `src/store/{bots,rooms,rooms_query,records,dispatch_db}.rs`, including monotonic `counters`, `rooms.number`, immutable `rooms.kind`, `room_tags`, tag/status/query filtering, a persistent `Arc<Mutex<Connection>>` inside `Store` (setting `journal_mode = WAL` only on DB creation to eliminate macOS APFS `walClose` `F_FULLFSYNC` stalls), and bulk `read_all_records` / `load_all_relations` snapshot queries; retired format-4 `store.json` and format-5 databases missing `counters`/`room_tags`/`rooms.kind` refused with exit code 4 (no in-place migration). |
| Bots & Bot homes | Bot metadata (`id`, unique `name`, `command` argv) in `tearoom.sqlite`; pure Markdown homes under `bots/<id>/`; generated `AGENTS.md`/`CLAUDE.md`; ephemeral workhorses private to Bot execution. | Shipped in `src/store/bots.rs` and `src/collab/bot_home.rs` (+ `src/skill.txt` updated for consolidated CLI, `#number` refs, tags/filters, `--to @owner`, `--progress canceled`, `TEAROOM_PARENT_FILES`, and Gate-ready `Delivered` summaries); desktop edits `SOUL.md`, `MEMORY.md`, and `memory/*.md` via `app/src/bot_commands.rs`. |
| Launch command (`herdr core`) | Required non-empty `command` argv in `tearoom.sqlite` executed verbatim with `TEAROOM_ACTOR` / `TEAROOM_HOME` via `/usr/bin/env`. | Shipped in `src/collab/runtime.rs`; `app/src/agent_discovery.rs` (`available_agents`, `cli_badge_label`) prefills editable full-argv presets without silent bootstrapping. |
| Rooms & authors | Every Room staffed (`roster >= 1`); immutable `kind` — `project` for top-level management + child task Rooms via acyclic `parent`, `direct` for one Bot's conversation with the owner (lookup-or-create, staffed by that Bot alone, never a parent, left out of `--top-level`); workspace-monotonic `#number`, optional starter title from brief, inline/CLI rename, and normalized `tags`; projected `todo`/`in_progress`/`waiting`/`delivered`/`canceled` plus `--to @owner` `Needs you` (asks may carry numbered `ask.options` and clear by reference; `needs_you` lists `ask`/`blocked`/`unknown`); known-author validation (`owner` / `bots` / runtime `tearoom`). | Shipped across `src/core.rs`, `src/mentions.rs`, `src/store/{rooms,rooms_query,records}.rs`, and `src/collab/progress.rs`, including `rooms.kind` (`ensure_direct_room`, parent and roster guards), `rooms.number` (`#N` lookup), `derive_starter_title`, `room_tags`, `--progress canceled`, `project_open_asks`, `needs_you_reasons`, and `--status`/`--tag`/`--query` filtering. |
| Event propagation & panels | One-hop deterministic, coalesced `tearoom` `child_progress` events (`delivered`, `canceled`, `reopened`) to direct `parent`; `Needs you` (`--to @owner`, `blocked`/`error`, `unknown`) routed to owner; `Delivered`/`Canceled` stop idle panels and owned `<panel_address>/` child terminals; `active_panels` missing-panel guard. | Shipped in `src/collab/dispatch/{routing,propagate}.rs` and `src/collab/runtime.rs`, including propagation and idle-panel release on both `delivered` and `canceled`, ignoring `"owner"` in Bot `deliveries`, and waiting for active turns to settle before panel release. Panels are also released once their Room has been idle with nothing in flight for `TEAROOM_IDLE_SECS` (default 1800; `src/collab/dispatch/idle.rs`), rows cleared only after `hc` confirmed the kill. |
| Prompt delivery & framing | Standing rules loaded from Bot home cwd files; lightweight `hc` wake envelopes with `TEAROOM_ROOM_FILES` plus parent Room ID and `TEAROOM_PARENT_FILES` for child task Rooms; content-vs-instruction framing. | Shipped in `src/collab/bot_home.rs` and `src/collab/dispatch/routing.rs` (child wake envelopes include `Parent room` and `TEAROOM_PARENT_FILES`). |
| Wakes | Standing wake Records — a `wake` clause with now/`at`/`every` triggers, an optional command with a `when` gate, `until` and `once`, firings as `tearoom`-authored `wake_event` Records, and a wait implying `waiting` — per [wakes.md](wakes.md). | Shipped on the CLI (2026-12-04), in `src/collab/wakes.rs`, `wake_validation.rs`, `wake_payload.rs`, `wake_records.rs`, and `src/collab/dispatch/wake_*.rs`: `send --json` validates a clause and refuses a mixed payload, a plan that cannot be placed on the calendar, and the runtime's event types; `send --reply-to <room>#<seq> --cancel` ends a wake and a plain reply does not; `room show` reports `openWakes` with `dormant`; the service launches commands as wake-labelled `hc` terminals, fires once per occurrence, reconciles at start, and stays alive while a wake has a recipient or a command out. Not built: the desktop wake card. Story S9 stays `open`: a real-Agent walk on 2026-12-05 passed the hand-over, release, and waking, and found that a process woken by a firing reads the Room without being told in 1 of 3 runs; E10's other clauses have not run with a real Agent. With the mock Agent (`make journeys`, [S9 journey](../../tests/service/s9_wait_and_resume.rs)) the hand-over and resuming from the Room pass, and a worker that follows the envelope alone does not. |
| CLI & desktop face | Single-workspace `bot create|...`, `room create|update|list|show --observe|restart|delete`, `send --progress`, `read`, `service start|status|stop|deliveries|resolve`, `hc` CLI ([cli.md](../reference/cli.md)); desktop **Bot page** (**Chat** | **Tasks** | **Config**; Chat is the Bot's direct Room) + **Task + Comments** with **Progressive Side Peek** floating slide-over cards (quiet Layer-0 card lists, Layer-1 floating Task Side Peek sheets preserving scroll position with collapsed deliverable rows and `⤢` expand, Layer-2 on-demand Terminal Side Peek, zero pill-soup or tutorial prose), high-density grouped rows, global rail search (`Cmd/Ctrl+K`), inline Room rename, tags, composable filters, **Fresh restart**, and **Duplicate as sibling task**; `Needs you` names its three sources on rows and in the task header, structured asks answer by reference, an `unknown` delivery gets a per-delivery adjudication card, and the terminal expands to full screen ([app.md](../reference/app.md)); LAN/iOS face deferred. | Shipped in `src/cli/` (`room show --observe` folds live `blocked`/`error` panels into `needs_you`, a list of reasons; `room create --direct` and `bot delete --confirm`; `runtime.rs` retries transient `hc` `unavailable` / `"nothing was typed"` startup rejections instead of freezing in `unknown`; `copy_link_recipe` quotes `'#N'`; the service exits once idle for `TEAROOM_IDLE_SECS` and `service stop` always ends it, finishing a failed cleanup from the CLI on retry) and `app/` (`make app-test`, `make check-browser`; [evidence](../evaluations.md)): inode-cached persistent WAL `Store`, bulk queries, non-blocking background `hc` blocked-panel cache (`3s` TTL, `800ms` timeout), recursive `app/build.rs` UI watch, CSP-clean boot-error handling, **Progressive Side Peek** (`app/ui/side-peek.js`, `app/ui/peek.css`) with tactile grouped cards (`Needs you` amber tint, selected terracotta accent, `Show N more` history folding), Layer-1 floating Task Side Peek sheets (`⤢` expand, `Esc` layered dismiss, collapsed `▸ filename` attachment cards), Layer-2 terminal split at desktop widths with a narrow-window overlay and full-screen mode, Bot page `Chat`/`Tasks`/`Config` tabs (`app/ui/bot-{page,chat,config}.js`), structured ask cards with receipts and folded child events (`app/ui/comment-list.js`), per-delivery adjudication and the state line (`app/ui/{delivery-card,task-summary}.js`), Project `Tasks`/`Thread` tabs, open-view tab strip (`app/ui/tabs.js`), global rail search + expandable per-Bot active tasks, and automatic stale-drawer cleanup. |
| Automated checks & evals | E1/E2 updated to format 5, known authors, and acyclic `parent`; S1–S10 real-Agent acceptance runs (S9 is shipped on the CLI; the real-Agent walks of the S9 hand-over and the S10 relay trunk ran on 2026-12-05 and left both stories `open`: [../evaluations.md](../evaluations.md)). | `make target-room` (E1, 31 checks), `make target-replay` (E2, 12 checks), `make test` (including `hc_rpc` retryable-rejection contract), `make app-test`, `make journeys` (`tests/service.rs`: the service's own behaviour and the S9 and S10 journeys at process level, with [a mock Agent](../../tests/mock/mock_agent.py) where a real one would run), and `make check-browser` (mocked IPC) pass; 2026-12-03 isolated real Claude Code 2.1.333 batch fan-out (`@lead` → 2 concurrent `@worker` shards → one-hop `child_progress` → `@lead` rollup, zero `unknown` deliveries, automatic idle panel release) and real `agy` CLI/Desktop IPC runs recorded (`E3`–`E11` remain `planned` / `S1`–`S10` `open` in [../evaluations.md](../evaluations.md)). |

## Pre-cutover shipped baseline

What actually compiles, runs, and has test coverage in the current tree prior
to the cutover:

- **Core & Store (`src/core.rs`, `src/store.rs`, `src/store/catalog.rs`):**
  format-4 JSONL Store with cross-process `flock`, keyed append recovery
  (`append-pending.json`), and task-catalog bindings; proven by `make test`,
  `make target-room` (E1), and `make target-replay` (E2).
- **Collaboration & `hc` (`src/collab.rs`, `src/hc.rs`, `src/herdr/`):**
  embedded `herdr-core` runtime, per-Room Herdr sessions, OSC 7501 status
  projection (`terminal_report`), Pi status extension (`scripts/pi-hc-status.ts`),
  Antigravity CLI (`agy`) and Claude Code 2.1.330+ native OSC 7501 observation,
  per-user background service (`service status|stop|forget`), and explicit
  `collab restart` / `collab resolve`. Scripted service cases live in
  `tests/service.rs` (ignored in `make check`).
- **Desktop & Phone app (`app/`, `src/lan.rs`):** Tauri desktop window + iOS
  LAN face behind `app/ui/transport.js`, framed `terminal.attach` xterm.js
  drawer, `collab pair` bearer-token LAN endpoints (`tests/lan.rs` in
  `make check`), and Playwright browser checks (`make check-browser`).
- **Provenance & CI:** `make check` runs `fmt`, `vet`, `test`, `app-test`,
  `target-room`, `target-replay`, `check-evals`, `line-budget`, `docs`, and
  `release-test` (wired in [test.yml](../../.github/workflows/test.yml)).

## Open verification (post-cutover)

Isolated 2026-12-03 runs with real Claude Code 2.1.333 (coordinator batch
fan-out + parallel shard workers + one-hop rollup with zero `unknown`
deliveries) and real `agy` (`gemini-4-hydrogen-low`) exercised S1–S8 plus the
consolidated CLI hierarchy, `#N` references, `tags`, `TEAROOM_PARENT_FILES`,
`--to @owner`, and `canceled` (`E3`–`E9` remain `planned` / `S1`–`S8` `open` in
the automated registry as hand-run journeys, with multi-CLI `E6` pending
interactive sign-in on a second CLI — `agy 1.5.22` currently prompts for sign-in
in interactive PTY mode — and `E7`/`E8`/`E9` full scale runs tracked in
[../evaluations.md](../evaluations.md)). Platform gaps that also remain open:
Linux service/runtime runs, `hc`-server crash recovery, detached child
processes, physical iPhone sideload/process restart over the LAN face, and
signed/notarized desktop bundles. Idle release and service exit are proven at
process level with a scripted stand-in (`tests/service.rs`,
`releases_idle_panels_and_exits_when_the_workspace_is_idle`), not with a real
Agent, and an `hc` core left with parked terminals by a killed harness still
needs `tearoom hc server stop`. The direct Room, structured asks, the three
Needs-you sources, and per-delivery adjudication are proven against the real
CLI and Store (`tests/cli_room.rs`, `tests/app_commands.rs`, store and
projection unit tests) and in the browser against mocked IPC. A supervised
isolated run with a real Codex CLI (2026-12-04) proved asks cleared by
reference, the direct Room, and idle release through the CLI; nothing has run
with a real Agent through the desktop. In that run the Agent asked and replied
in its own terminal instead of writing Records until the brief spelled out the
commands, so the Bot briefing does not yet make that rule stick at low
reasoning effort ([../evaluations.md](../evaluations.md)). A format-5
workspace created before `rooms.kind` existed is refused rather than upgraded.

Real-Agent walks on 2026-12-05 (Codex CLI 0.172.0, `gpt-6-luna`, low effort;
[../evaluations.md](../evaluations.md)) left gaps the implementation does not
cover for a Bot:

- A child task created with `room create --note` wakes nobody. A coordinator
  that treats the note as the assignment waits on a plan that nothing will
  ever resume, and the task sits under `To do`, no different from one saved
  for later.
- A wake firing carries the command's outcome and not what to do next. One
  woken process in three read the Room unprompted; the guide offers the read
  as a command and does not require it.
- The plan convention counts a Record whose first line is exactly `## Plan`.
  A coordinator closing its task wrote `## Plan update` instead, so by that
  rule the current plan stayed the earlier one with both items open.
- `tearoom hc` starts a core regardless of `TEAROOM_HC_AUTOSTART=0`, so a
  status call made after `hc server stop` leaves a core behind.
- A launch that dies between two service pumps is started again without
  raising the delivery's `attempts`. Seen once with a real Agent, then
  confirmed at process level: a command that dies 3 s after each launch is
  started again for at least 30 s with `attempts` at 0 and the delivery
  still `pending`.

The journeys of S9 and S10 run at process level with a mock Agent
([tests/mock/mock_agent.py](../../tests/mock/mock_agent.py)) in `make
journeys`. Their `known_gap_` tests state what the owner expects and fail
until the product closes the gap, so each of these four is pinned:

- `known_gap_s9_a_process_woken_by_the_firing_finishes_from_the_room` — the
  firing envelope does not tell a woken process to read the Room.
- `known_gap_s10_a_coordinator_that_follows_the_guide_example_still_starts_its_batch`
  — a task created with `room create --note` wakes nobody.
- `known_gap_hc_with_autostart_off_fails_and_starts_no_core` — `tearoom hc`
  starts a core regardless of `TEAROOM_HC_AUTOSTART=0`.
- `known_gap_a_command_that_dies_between_passes_ends_unknown_after_three_launches`
  — a launch that dies between two service passes is started again uncounted.

They prove the mechanism — the Room, the wake, the ledger, and the service —
against a program that follows or misreads the Bot guide on purpose. They do
not prove that a real Agent reads the guide as the mock does, which is why S9
and S10 stay `open`. The plan-convention gap (`## Plan update`) has no test:
whether such a Record should count as a plan is a product decision still open.
These process-level tests have run on macOS arm64 only. One older test is
dead: `tests/cli_hc.rs::cli_delivers_a_room_mention_to_hc` still calls
`role init`, which the cutover removed, so it fails when run, and no target
runs it.
