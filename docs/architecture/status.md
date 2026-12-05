---
type: architecture
title: Implementation status
description: Sole implementation-gap source — what the shipped Format-5 code implements today against the Format-6 Bot, Project, Task, and Worker target model.
tags: [architecture, status]
timestamp: 2026-12-05
---

# Implementation status

This page is the sole implementation-gap source against
[../product.md](../product.md). Decisions and retirements live in
[../log.md](../log.md), layer boundaries in [layers.md](layers.md), and
executable/hand-run proof in [../evaluations.md](../evaluations.md).

## Format-6 cutover

On 2026-12-05, the product, domain, architecture, and reference docs cut over
cleanly to **Bot, Project, Task, and Worker** (Format 6,
`PRAGMA user_version = 6`). The currently shipped Rust CLI, SQLite Store,
runtime service, and Tauri desktop app on `main` still run the **Format-5
(`Bot / Room / Record`) baseline** summarized below. Code cutover proceeds in
four clean-break phases (Store → Runtime/Workers → CLI → Desktop).

| Area | Target specification (Format-6 docs) | Current shipped code (Format-5 baseline on `main`) |
|---|---|---|
| Workspace & format | Single global workspace (`~/.tearoom` / `TEAROOM_HOME`), Format-6 hybrid: `tearoom.sqlite` (`user_version = 6`) with `bots`, `projects`, `project_bots`, `tasks` (explicit `status`, `status_note`, `waiting_wake_seq`), `task_tags`, `project_records`, `task_records`, `bot_inbox`, `bot_knocks`, `active_bot_panels`, `workers`, `wake_runs`, `wake_progress` + plain files `bots/<id>/`, `projects/<id>/files/`, `tasks/<id>/files/`. Format-5 and older workspaces refused with exit 4. | Shipped Format-5 (`user_version = 5`) in `src/store.rs` and `src/store/{bots,rooms,rooms_query,records,dispatch_db,wake_db,wake_rows}.rs` using overloaded `rooms` (`kind = project|direct`, `parent`, `coordinator`), `room_bots`, `room_tags`, `records`, `deliveries`, `active_panels`, `wake_runs`, `wake_progress`, and `rooms/<id>/files/`. Persistent WAL connection and bulk queries shipped. |
| Bots & Bot homes | Global Bots (`id`, unique `name`, verbatim `command` argv) in `tearoom.sqlite`; `bots/<id>/` (`SOUL.md`, `MEMORY.md`, `memory/`, generated `AGENTS.md`/`CLAUDE.md`); free-floating across Projects/Tasks via CLI; Workers never touch Bot homes. | Shipped in `src/store/bots.rs` and `src/collab/bot_home.rs`; `src/skill.txt` still teaches Format-5 `room`/`send`/`read` commands and needs cutover to `project`/`task`/`worker`. |
| Projects & Bot sessions | Flat top-level `projects` (1-Bot Project = direct chat with explicit `mentions` persisted on write; multi-Bot Project = explicit `@Bot` wake); no `Direct Room` entity; at most one `hc` session per `(Project, Bot)`; read-only `bot_inbox` + explicit `ack` + single aggregated `[TEAROOM HOOK]` doorbell knock in flight; idle release (`TEAROOM_IDLE_SECS=1800`); per-Bot `## Plan` takeover. | Shipped per-`(Room, Bot)` panels across `Direct`, `Management`, and `Child Task` Rooms in `src/collab/dispatch.rs`, `src/collab/dispatch/{routing,idle,propagate}.rs`, and `src/collab/runtime.rs`, including 3-launch dead-panel cap, `TEAROOM_HC_AUTOSTART=0` passthrough gate, and `## Plan ` firing-envelope prompt. |
| Tasks & explicit status | First-class `tasks` belonging to a Project (`title`, `description`, `tags`, explicit indexed `status`, `status_note`, `waiting_wake_seq`), single-guard atomic `tasks.status` + `task_records` audit writes, `tasks/<id>/files/`, zero Bot roster or `(Task, Bot)` panels, live-derived `Needs you`. | Not yet cut over: tasks are currently child `rooms` (`parent IS NOT NULL`) with `room_bots` rosters, persistent `(Task, Bot)` panels, full-stream `project_progress` replay, and one-hop `child_progress` propagation (`src/collab/progress.rs`, `src/collab/dispatch/propagate.rs`). |
| Workers (execution plane) | Task-bound one-shot temporary Agent instances (`workers`), instantiated from Agent CLI preset or explicit argv + prompt + cwd (`tasks/<id>/files/` default), isolated from Bot `MEMORY.md`, instance-bound settlement (never `hc.turn` alone), honest `empty` with diagnostic tail only, atomic callback into `caller`'s `bot_inbox`, immediate terminal teardown on settlement or Task closure, `blocked`/`error` routed to Owner `Needs you`. | Not implemented yet. |
| Wakes | Standing Wake Records in Projects (`wakes.md`) with optional `task` link atomically moving `tasks.status` `in_progress` ↔ `waiting`, waking `(Project, Bot)` via push hook. | Shipped on Format-5 Rooms in `src/collab/wakes.rs`, `wake_*.rs`, `src/collab/dispatch/wake_*.rs`, and `src/store/wake_*.rs` (desktop wake card not built). Needs mechanical re-scoping from `room_id` to `project_id` + atomic `task` status link. |
| CLI & desktop face | Consolidated Format-6 CLI (`bot`, `project`, `task`, `worker`, `service`, `hc`, `skill`) per [cli.md](../reference/cli.md); desktop Progressive Side Peek (`Project Thread/Tasks` → `Task Side Peek + Workers` → `Terminal Side Peek`) per [app.md](../reference/app.md); LAN/iOS face deferred. | Shipped Format-5 CLI (`bot`, `room`, `send`, `read`, `service`, `hc`, `skill`) in `src/cli/` and Format-5 Progressive Side Peek desktop in `app/` (`make app-test`, `make check-browser` passing on Format-5). |
| Automated checks & evals | E1/E2 updated to Format-6 (`Bot`, `Project`, `Task`, `Worker`); S1–S10 real-Agent journeys proven on Format-6 ([../evaluations.md](../evaluations.md)). | Format-5 automated suite green (`make target-room` E1, `make target-replay` E2, `make test`, `make app-test`, `make journeys`, `make check-browser`, `make docs`, `make check-evals`, `make line-budget`). S1–S10 remain `open` pending Format-6 cutover and real-Agent walks. |

## Format-5 baseline (Bot-model cutover)

What compiles, runs, and passes `make check` on `main` right now prior to the
Format-6 code cutover:

- **Core & Store (`src/core.rs`, `src/store.rs`, `src/store/*.rs`):** Format-5
  SQLite WAL Store (`bots`, `rooms`, `room_bots`, `room_tags`, `records`,
  `idempotency`, `dispatch_cursors`, `deliveries`, `active_panels`, `wake_runs`,
  `wake_progress`) with persistent `Arc<Mutex<Connection>>`, proven by
  `make test`, `make target-room` (E1), and `make target-replay` (E2).
- **Collaboration, Wakes & `hc` (`src/collab/`, `src/hc/`):** embedded
  `herdr-core` client + framed PTY attach, OSC 7501 status projection
  (`terminal_report`), Pi status extension (`scripts/pi-hc-status.ts`),
  per-user background service with 500 ms pump, idle release and service
  self-exit, 3-launch dead-panel cap, CLI wakes scheduler, and `TEAROOM_HC_AUTOSTART=0`
  gate; proven at process level by `make journeys` (`tests/service.rs` +
  `tests/service/` with [tests/mock/mock_agent.py](../../tests/mock/mock_agent.py)).
- **Desktop app (`app/`):** Tauri desktop window with three-layer Progressive
  Side Peek, xterm.js terminal drawer, background blocked-panel cache,
  `make app-test`, and `make check-browser`.
- **Provenance & CI:** `make check` runs `fmt`, `vet`, `test`, `app-test`,
  `journeys`, `target-room`, `target-replay`, `check-evals`, `line-budget`,
  `docs`, and `release-test`.

## Known open gaps carried into Format-6 cutover

- **Real-Agent acceptance (S1–S10):** all ten journeys require fresh real-Agent
  runs after Format-6 code ships. Earlier Format-5 hand-run walks (2026-12-02
  through 2026-12-05) are preserved as historical evidence in
  [../evaluations.md](../evaluations.md).
- **Format-5 friction eliminated by Format-6:** the 2026-12-05 real-Agent walk
  gap where `room create --note` created a silent `todo` Room that woke nobody
  is eliminated structurally because Tasks no longer pretend to be Bot chat
  rooms — Bots explicitly run `task create` followed by `worker spawn`.
- **Platform gaps:** Linux service/runtime verification, `hc`-server crash
  recovery, detached child process cleanup, signed/notarized desktop bundles,
  and the deferred LAN/iOS face remain open.
- **Dead test to clean up in Phase 4:** `tests/cli_hc.rs::cli_delivers_a_room_mention_to_hc`
  still references the retired pre-Format-5 `role init` command and should be
  replaced during the Format-6 CLI cutover.
