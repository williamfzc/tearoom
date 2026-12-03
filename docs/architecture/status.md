---
type: architecture
title: Implementation status
description: Sole implementation-gap source — what the shipped code implements today against the Bot, Room, and Record target model.
tags: [architecture, status]
timestamp: 2026-12-03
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
| Workspace & format | Single global workspace (`~/.tearoom` / `TEAROOM_HOME`), format-5 hybrid: `tearoom.sqlite` (WAL, `user_version = 5`, including `counters`, `rooms.number`, and `room_tags`) + plain Markdown `bots/<id>/` and `rooms/<id>/files/`. | Shipped in `src/store.rs` and `src/store/{bots,rooms,rooms_query,records,dispatch_db}.rs`, including monotonic `counters`, `rooms.number`, `room_tags`, tag/status/query filtering, a persistent `Arc<Mutex<Connection>>` inside `Store` (setting `journal_mode = WAL` only on DB creation to eliminate macOS APFS `walClose` `F_FULLFSYNC` stalls), and bulk `read_all_records` / `load_all_relations` snapshot queries; retired format-4 `store.json` and missing `counters`/`room_tags` schemas refused with exit code 4. |
| Bots & Bot homes | Bot metadata (`id`, unique `name`, `command` argv) in `tearoom.sqlite`; pure Markdown homes under `bots/<id>/`; generated `AGENTS.md`/`CLAUDE.md`; ephemeral workhorses private to Bot execution. | Shipped in `src/store/bots.rs` and `src/collab/bot_home.rs` (+ `src/skill.txt` updated for consolidated CLI, `#number` refs, tags/filters, `--to @owner`, `--progress canceled`, `TEAROOM_PARENT_FILES`, and Gate-ready `Delivered` summaries); desktop edits `SOUL.md`, `MEMORY.md`, and `memory/*.md` via `app/src/bot_commands.rs`. |
| Launch command (`herdr core`) | Required non-empty `command` argv in `tearoom.sqlite` executed verbatim with `TEAROOM_ACTOR` / `TEAROOM_HOME` via `/usr/bin/env`. | Shipped in `src/collab/runtime.rs`; `app/src/agent_discovery.rs` (`available_agents`, `cli_badge_label`) prefills editable full-argv presets without silent bootstrapping. |
| Rooms & authors | Every Room staffed (`roster >= 1`); top-level management Rooms + child task Rooms via acyclic `parent`; workspace-monotonic `#number`, optional starter title from brief, inline/CLI rename, and normalized `tags`; projected `todo`/`in_progress`/`waiting`/`delivered`/`canceled` plus `--to @owner` `Needs you`; known-author validation (`owner` / `bots` / runtime `tearoom`). | Shipped across `src/core.rs`, `src/mentions.rs`, `src/store/{rooms,rooms_query,records}.rs`, and `src/collab/progress.rs`, including `rooms.number` (`#N` lookup), `derive_starter_title`, `room_tags`, `--progress canceled`, `project_owner_ask`, and `--status`/`--tag`/`--query` filtering. |
| Event propagation & panels | One-hop deterministic, coalesced `tearoom` `child_progress` events (`delivered`, `canceled`, `reopened`) to direct `parent`; `Needs you` (`--to @owner`, `blocked`/`error`, `unknown`) routed to owner; `Delivered`/`Canceled` stop idle panels and owned `<panel_address>/` child terminals; `active_panels` missing-panel guard. | Shipped in `src/collab/dispatch/{routing,propagate}.rs` and `src/collab/runtime.rs`, including propagation and idle-panel release on both `delivered` and `canceled`, ignoring `"owner"` in Bot `deliveries`, and waiting for active turns to settle before panel release. |
| Prompt delivery & framing | Standing rules loaded from Bot home cwd files; lightweight `hc` wake envelopes with `TEAROOM_ROOM_FILES` plus parent Room ID and `TEAROOM_PARENT_FILES` for child task Rooms; content-vs-instruction framing. | Shipped in `src/collab/bot_home.rs` and `src/collab/dispatch/routing.rs` (child wake envelopes include `Parent room` and `TEAROOM_PARENT_FILES`). |
| CLI & desktop face | Single-workspace `bot create|...`, `room create|update|list|show --observe|restart|delete`, `send --progress`, `read`, `service start|status|stop|deliveries|resolve`, `hc` CLI ([cli.md](../reference/cli.md)); desktop **Task + Comments** + **Bot Status** with **Progressive Side Peek** floating slide-over cards (quiet Layer-0 card lists, Layer-1 floating Task / Bot Memory & Config Side Peek sheets preserving scroll position with collapsed deliverable rows and `⤢` expand, Layer-2 on-demand Terminal Side Peek overlay, zero pill-soup or tutorial prose), high-density grouped rows, global rail search (`Cmd/Ctrl+K`), inline Room rename, tags, composable filters, **Fresh restart**, and **Duplicate as sibling task** ([app.md](../reference/app.md)); LAN/iOS face deferred. | Shipped in `src/cli/` (`room show --observe` folds live `blocked`/`error` panels into `needs_you`; `runtime.rs` retries transient `hc` `unavailable` / `"nothing was typed"` startup rejections instead of freezing in `unknown`; `copy_link_recipe` quotes `'#N'`) and `app/` (`make app-test`, `make check-browser` 27/27): inode-cached persistent WAL `Store`, bulk queries, non-blocking background `hc` blocked-panel cache (`3s` TTL, `800ms` timeout), recursive `app/build.rs` UI watch, CSP-clean boot-error handling, Orca-density single-line grouped rows with `Needs you` first and `Show N more` history folding, open-view tab strip (`app/ui/tabs.js`), global rail search + expandable per-Bot active tasks, full-width `.room-preview-host`, deduplicated comment preview chips, live observed activity strip, and automatic stale-drawer cleanup. **Open UI overhaul:** implementing the approved v2 **Progressive Side Peek** floating card & slide-over sheet redesign (`Layer 0 → Layer 1 → Layer 2`, collapsed deliverable cards, on-demand Bot Memory & Config sheet, restrained card tokens) in `app/ui/`. |
| Automated checks & evals | E1/E2 updated to format 5, known authors, and acyclic `parent`; S1–S8 real-Agent acceptance runs. | `make target-room` (E1, 31 checks), `make target-replay` (E2, 12 checks), `make test` (including `hc_rpc` retryable-rejection contract), `make app-test`, `make check-browser` (27/27), and `tests/service.rs` pass; 2026-12-03 isolated real Claude Code 2.1.333 batch fan-out (`@lead` → 2 concurrent `@worker` shards → one-hop `child_progress` → `@lead` rollup, zero `unknown` deliveries, automatic idle panel release) and real `agy` CLI/Desktop IPC runs recorded (`E3`–`E9` remain `planned` / `S1`–`S8` `open` in [../evaluations.md](../evaluations.md)). |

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
signed/notarized desktop bundles.
