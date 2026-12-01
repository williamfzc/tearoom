---
type: architecture
title: Implementation status
description: Sole implementation-gap source — what the shipped code implements today against the Bot, Room, and Record target model.
tags: [architecture, status]
timestamp: 2026-11-30
---

# Implementation status

This page is the sole implementation-gap source against
[../product.md](../product.md). Decisions and retirements live in
[../log.md](../log.md), layer boundaries in [layers.md](layers.md), and
executable/hand-run proof in [../evaluations.md](../evaluations.md).

## Bot-model cutover

On 2026-11-30, the product, domain, architecture, and reference docs cut over
cleanly to **Bot, Room, and Record** (single global workspace, Bot homes with
editable `herdr core` `command` argv, top-level project management Rooms +
child task Rooms via optional acyclic `parent`, one-hop child→parent
state-event propagation, idle panel release on delivery, and known-author
validation). The **currently shipped Rust binary, desktop/phone app, and tests
still implement the pre-cutover Role / Room-tree / dual-Store codebase**. Per
the [clean-break policy](../product.md#clean-break-policy), implementation will
replace the pre-cutover surfaces directly with no compatibility layer or
in-place migration.

| Area | Target specification (docs) | Current shipped code (pre-cutover) |
|---|---|---|
| Workspace & format | Single global workspace (`~/.tearoom` / `TEAROOM_HOME`), format-5 hybrid: `tearoom.sqlite` (WAL, `user_version = 5`) for `bots`, `rooms`, `records`, `idempotency`, and dispatch tables, plus plain files for `bots/<id>/` (pure Markdown) and `rooms/<id>/files/`; no Git directory binding, no `herdr.json`, no JSON metadata/WAL/lock sidecar files. | Dual format-4 JSONL Stores: per-project `.tearoom` trees plus `$XDG_STATE_HOME/tearoom/tasks` (`store.json`, `records.jsonl`, `idempotency.jsonl`, `append-pending.json`, `dispatch.json`, `flock` locks, `task-directory.json`, `work/`, `worktrees/`, `herdr.json`). |
| Bots & Bot homes | Bot metadata (`id`, unique `name`, `command` argv) in `tearoom.sqlite`; pure Markdown homes under `bots/<id>/` (`SOUL.md`/`MEMORY.md`/`memory/`, Tearoom-generated `AGENTS.md`/`CLAUDE.md`); local execution implicit (no `device` or `agent` field); home is always cwd; ephemeral workhorses run privately under the Bot's own execution. | `Role` stored in workspace `collaboration.json`; `--cwd` / bound task directory; no `SOUL.md`/`MEMORY.md`/generated cwd instruction files; no mutable display name behind immutable `id`. |
| Launch command (`herdr core`) | Required non-empty `command` argv in `tearoom.sqlite` executed verbatim (creation UI prefills Agent yolo/unattended and model flags, fully editable); no separate `model`/`agent` field or silent flag injection. | `--command` + repeated `--arg` plus separate `model` field (`Role::model_args`); desktop hides raw argv behind presets and silently runs `bootstrap_agents`. |
| Rooms & authors | Every Room staffed (`roster >= 1`); top-level management Rooms (explicitly created, no hidden default `General` Room) + child task Rooms via `parent`; projected `todo`/`in_progress`/`waiting`/`delivered`; `Record.author` validated against `owner` / `bots` rows (`tearoom` runtime-only). | Arbitrary tree (`room move`, `tree`, `--subtree`); unstaffed `todo` task Rooms allowed; no `waiting` stage; `--as` is an unverified free-form label and may be empty. |
| Event propagation & panels | One-hop deterministic, coalesced `tearoom` lifecycle events (`delivered`, `reopened`) to direct `parent` (no cascade); `Needs you` (`blocked`/`error`/`unknown`) routes to owner; `Delivered` stops idle panels; no internal timer scheduler or external Herdr GUI binding. | Silence mediation (`--mediator`) in same Room; external Herdr GUI session/pane bindings (`herdr.json`, `room open`); no child→parent state-event propagation; panels stay running after `Delivered`. |
| Prompt delivery & framing | Standing rules loaded from Bot home cwd files; lightweight `hc` wake envelopes (*PTY writes prove handoff, not consumption*); content-vs-instruction framing. | Role instructions sent as pasted text on first wake; no explicit content-vs-instruction framing. |
| CLI & desktop face | Single-workspace `bot`/`room`/`send` (with `--progress`)/`read`/`collab`/`service` CLI ([cli.md](../reference/cli.md)); desktop uses **Task + Comments** Room views + per-Bot **Status** home pages ([app.md](../reference/app.md)); LAN/iOS face deferred outside core cutover. | Shipped `role`/`task`/`--task-list`/`room move`/`tree`/`collab pair` commands; desktop still uses chat bubbles, **Projects** file picker, **Bind directory**, worktree picker, unstaffed To do, silent `bootstrap_agents`, and iOS LAN transport. |
| Automated checks & evals | E1/E2 and S1–S7 updated to format 5, Bots, known authors, and one-hop state-event propagation. | `scripts/target-room.sh` (E1) still tests Room trees + missing signatures; desktop browser checks and prior E5 hand-runs exercise the pre-cutover UI/CLI. |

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

All seven acceptance journeys (**S1–S7**) stay `open` until re-verified with
real Agents after the cutover ships (see [../evaluations.md](../evaluations.md)).
Platform gaps that also remain open: Linux service/runtime runs, `hc`-server
crash recovery, detached child processes, physical iPhone sideload/process
restart over the LAN face, and signed/notarized desktop bundles.
