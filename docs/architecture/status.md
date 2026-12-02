---
type: architecture
title: Implementation status
description: Sole implementation-gap source — what the shipped code implements today against the Bot, Room, and Record target model.
tags: [architecture, status]
timestamp: 2026-12-02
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
| Workspace & format | Single global workspace (`~/.tearoom` / `TEAROOM_HOME`), format-5 hybrid: `tearoom.sqlite` (WAL, `user_version = 5`, including `counters`, `rooms.number`, and `room_tags`) + plain Markdown `bots/<id>/` and `rooms/<id>/files/`. | Shipped in `src/store.rs` and `src/store/{bots,rooms,rooms_query,records,dispatch_db}.rs`; retired format-4 `store.json` and legacy versions refused with exit code 4. **Pending (2026-12-02):** `counters`, `rooms.number`, `room_tags`, and tag/status/query filtering in `src/store/rooms*.rs`. |
| Bots & Bot homes | Bot metadata (`id`, unique `name`, `command` argv) in `tearoom.sqlite`; pure Markdown homes under `bots/<id>/`; generated `AGENTS.md`/`CLAUDE.md`; ephemeral workhorses private to Bot execution. | Shipped in `src/store/bots.rs` and `src/collab/bot_home.rs`; desktop edits `SOUL.md`, `MEMORY.md`, and `memory/*.md` via `app/src/bot_commands.rs`. **Pending (2026-12-02):** update generated `AGENTS.md`/`CLAUDE.md` and `src/skill.txt` for `room update --title`, `--to @owner`, `--progress canceled`, `#number` refs, tags/filters, `TEAROOM_PARENT_FILES`, Gate-ready `Delivered` summaries, and consolidated CLI commands. |
| Launch command (`herdr core`) | Required non-empty `command` argv in `tearoom.sqlite` executed verbatim with `TEAROOM_ACTOR` / `TEAROOM_HOME` via `/usr/bin/env`. | Shipped in `src/collab/runtime.rs`; `app/src/agent_discovery.rs` (`available_agents`) prefills editable full-argv presets without silent bootstrapping. |
| Rooms & authors | Every Room staffed (`roster >= 1`); top-level management Rooms + child task Rooms via acyclic `parent`; workspace-monotonic `#number`, optional starter title from brief, inline/CLI rename, and normalized `tags`; projected `todo`/`in_progress`/`waiting`/`delivered`/`canceled` plus `--to @owner` `Needs you`; known-author validation (`owner` / `bots` / runtime `tearoom`). | Shipped across `src/store/{rooms,rooms_query,records}.rs` and `src/collab/progress.rs` (required `--title`, no `number`, `tags`, `canceled`, or `--to @owner` yet). **Pending (2026-12-02):** `rooms.number` (`#N` resolution), optional title derivation from `--note`/brief, `Room.tags` (`room_tags`), `--progress canceled`, `--to @owner` `Needs you` projection, and `--status`/`--tag`/`--query` filtering. |
| Event propagation & panels | One-hop deterministic, coalesced `tearoom` `child_progress` events (`delivered`, `canceled`, `reopened`) to direct `parent`; `Needs you` (`--to @owner`, `blocked`/`error`, `unknown`) routed to owner; `Delivered`/`Canceled` stop idle panels and owned `<panel_address>/` child terminals; `active_panels` missing-panel guard. | Shipped in `src/collab/dispatch/{routing,propagate}.rs` and `src/collab/runtime.rs` (`delivered`/`reopened` only; `Delivered` idle-panel release waits for active turns to finish). **Pending (2026-12-02):** propagate and release idle panels on `canceled`; ignore `"owner"` mentions in `deliveries` creation. |
| Prompt delivery & framing | Standing rules loaded from Bot home cwd files; lightweight `hc` wake envelopes with `TEAROOM_ROOM_FILES` plus parent Room ID and `TEAROOM_PARENT_FILES` for child task Rooms; content-vs-instruction framing. | Shipped in `src/collab/bot_home.rs` and `src/collab/dispatch/routing.rs` (`TEAROOM_ROOM_FILES` only). **Pending (2026-12-02):** include `parent` Room ID and `TEAROOM_PARENT_FILES` in child Room wake envelopes. |
| CLI & desktop face | Single-workspace `bot create|...`, `room create|update|list|show --observe|restart|delete`, `send --progress`, `read`, `service start|status|stop|deliveries|resolve`, `hc` CLI ([cli.md](../reference/cli.md)); desktop **Task + Comments** + **Bot Status** with inline Room rename, tags, composable filters, inline media/HTML walkthrough previews, **Fresh restart**, and **Duplicate as sibling task** ([app.md](../reference/app.md)); LAN/iOS face deferred. | Shipped in `src/cli/` and `app/` (`make app-test`, `make check-browser`) using `bot init`, `room init|bots`, `collab run|deliveries|resolve|restart`, minimalist Light/Dark desktop views (`app/ui/`) with Participants/Waiting controls, and corrected `agy` `--dangerously-skip-permissions` discovery (`app/src/agent_discovery.rs`). **Pending (2026-12-02):** CLI hierarchy cutover (retire `collab` and `room bots`, rename `init` → `create`, move restart to `room restart` and deliveries/resolve/start to `service`) and desktop inline Room rename, tag/filter bar, inline `rooms/<id>/files/` previews, `Fresh restart`, activity freshness, Agent CLI badges, and `Duplicate as sibling task`. |
| Automated checks & evals | E1/E2 updated to format 5, known authors, and acyclic `parent`; S1–S7 real-Agent acceptance runs. | `make target-room` (E1, 31 checks), `make target-replay` (E2, 12 checks), `make test`, `make app-test`, `make check-browser` (14/14), and `tests/service.rs` pass; 2026-12-02 isolated real-`agy` CLI & Desktop IPC runs exercised S1–S7 (E3/E5 core paths passed end-to-end; multi-CLI/Agent-swap/external-takeover clauses stay `open` in [../evaluations.md](../evaluations.md)). |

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

Isolated 2026-12-02 CLI and Desktop IPC runs with real `agy`
(`gemini-4-hydrogen-low`) exercised S1–S7 end-to-end (`E3`, `E5` core paths
passed; `E3`–`E8` remain `planned` / `S1`–`S7` `open` in the automated registry
as hand-run journeys, with multi-CLI `E6`, Agent-swap `E7`, and external-Agent
takeover `E8` pending a responsive second CLI — see
[../evaluations.md](../evaluations.md)). Platform gaps that also remain open:
Linux service/runtime runs, `hc`-server crash recovery, detached child
processes, physical iPhone sideload/process restart over the LAN face, and
signed/notarized desktop bundles.
