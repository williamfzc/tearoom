---
type: reference
title: App contract
description: Authoritative contract for the optional Tauri desktop window under the Format-6 Bot, Project, Task, and Worker model.
tags: [reference, app, desktop, contract]
timestamp: 2026-12-06
---

# App contract

The desktop app (`app/`) is the optional visual interface over Tearoom's single
user workspace (`~/.tearoom` / `TEAROOM_HOME`), paired with the CLI under the
[intent-parity principle](../product.md#interfaces-app-and-cli). It adds no
entity, identity, desktop-only capability, or remote-serving boundary.
Remaining acceptance for the Format-6 desktop is tracked in
[status.md](../architecture/status.md#format-6-cutover); the pre-cutover
iOS/LAN phone face remains deferred ([lan-face.md](lan-face.md)).

## Desktop behavior

The desktop is one work window with a three-layer **Progressive Side Peek**
drill-down over **Project (Tasks | Chat) → Task → Terminal (Bot or Worker)**:

- **Layer 0 (Project canvas):** the Project header carries a segmented **Tasks |
  Chat** switcher. Projects with Tasks open on the card-grouped **Tasks**
  overview (`All` / `Active` / `Needs you` / `Delivered` filters, search,
  collapsible status cards for `Needs you`, `In progress`, `Waiting`, `To do`,
  `Delivered` with `Show N more`, `Canceled`, relative timestamps, and **New
  task**); zero-task Projects open directly into **Chat** (chronological owner ↔
  Bot conversation where every Record carries its author's avatar and name,
  structured asks, `## Plan` records, Wake cards, slim inline `#number` Task
  chips, and a flush bottom composer).
- **Layer 1 (Task Side Peek card):** selecting a Task slides out a
  **Task Side Peek** from the right (`⤢` promotes to full screen; `Esc`/`×`
  dismisses, restoring focus to the Task row, chat chip, or triage trigger). It
  is organized into three calm zones: (1) a single utility bar (`#number`, `1 of
  N` prev/next stepping, `⤢`, `⋯` menu with **Edit details**, **Open Task
  files**, **Copy CLI link**, and **Delete Task**, `×`) plus title/description
  hero; (2) a live `Needs you` strip (`ask`, `blocked` with **Open terminal**,
  `attention`), a 2-row **Status** + **Chat** source back-link card (jumping
  back to the originating Thread message), and a focused **Outcome** section
  (`status_note`, latest Worker report, deliverable previews); and (3) bottom
  **Workers** (Agent name, duration, spawn, stop, `>_` attach, diagnostic tail)
  and **Activity** tabs with a docked bottom note composer.
- **Layer 2 (Terminal Side Peek):** selecting a Bot avatar in the Project
  header, a Worker's `>_`, or a running Wake opens its live `hc` terminal
  (`tearoom::hc::attach`) at desktop widths in flex split view beside the main
  canvas (overlay on narrow windows, with macOS titlebar clearance in
  fullscreen and narrow overlay) with **Full screen** / **Split view**, **Fresh
  restart** (Bots) or **Stop** (Workers), and `Esc`/`×` detach without stopping
  running processes.
- **Seamless macOS window chrome:** Tauri overlay titlebar
  (`titleBarStyle: "Overlay"`, `hiddenTitle: true`).

### Navigation & views

- **First-run setup:** when no Bots exist, one screen prefilled from locally
  detected Agent CLIs (`agy`, `claude`, `codex`, `pi`) keeps name, launch
  command, and `SOUL.md` under **Advanced** (auto-opened when no installed CLI
  is found); a single explicit **Create Bot and start chatting** confirmation
  saves the Bot and its first Project, lands in **Chat**, and focuses the
  composer. Nothing is saved before that confirmation. Creation modals for
  Projects, Tasks, and additional Bots open in an overlay without replacing the
  active Thread or Board behind them.
- **Navigation rail:** global search (`Cmd/Ctrl+K` revealing matching Tasks
  under their Projects), a live **Needs you** triage section at the top when any
  Project or Task needs the owner, a flat **Projects** list with its add action
  beside the heading, and a quiet **Bots** group (name, live attention dot,
  configuration).
- **Project header:** inline-editable `#number`/title, the **Tasks | Chat**
  segmented switcher beside a quiet **Direct chat with @name** (or member count)
  label, named Bot pill/chips with observed status dots where selecting an
  avatar opens the terminal, and a `⋯` menu holding **New task**, per-Bot
  terminal entries, **Copy CLI link**, **Open Project files**, **Manage Bots**,
  and **Delete Project**. There is no separate primary New-task button in the
  header.
- **Chat (Thread):** chronological Markdown cards (headings, lists/checklists,
  bold, links, code) for owner and Bot messages with author avatars and names,
  styled `## Plan` records, structured `--to @owner` ask cards (equal-weight
  choices and a receipt once answered by reference), Wake cards (schedule,
  running command terminal trigger, explicit **Cancel**), and a Bot attention
  banner for exhausted knock retries (**Open terminal**, **Fresh restart**,
  **Retry knock**). The composer stays docked flush at the bottom; `Enter` sends
  and `Shift+Enter` inserts a newline, its recipient and **Send** share one
  row, it visibly resolves the recipient (defaulting to the sole Bot in a 1-Bot
  Project with `×` to send a quiet note), and it offers `@Bot` autocomplete in
  multi-Bot Projects. An empty Thread names the Bot the owner is talking to.
- **Tasks overview:** filter chips (`All`, `Active`, `Needs you`, `Delivered`),
  structured title/description/status-note/`#tag` search, collapsible rounded
  cards per status (`Needs you`, `In progress`, `Waiting`, `To do`, `Delivered`,
  `Canceled`) showing status glyphs, `status_note`, active Worker counts,
  relative timestamps, `Show N more`, and **+ New task**.
- **Bot page:** active attention summary linking to affected Projects and Tasks,
  editable `name`, verbatim `command` argv, read-only `id` and `bots/<id>/`
  path, Markdown editor for `SOUL.md`, `MEMORY.md`, and `memory/`, member
  Projects list, and **Delete Bot**. No duplicate standalone Chat view exists
  because a 1-Bot Project handles direct chat cleanly.
- **Needs you (live-derived):** amber indicator naming `ask`, `blocked`, and
  `attention` separately — an `unconfirmed`/`lost` Worker awaiting review is
  `attention`; settling one leaves any others flagged until resolved. The
  definitions live in [product.md](../product.md#desktop-workspace).

## Desktop IPC contract

Desktop reads (`Store::open` + `hc`) never start the collaboration service;
all invariant-bearing mutations invoke the `tearoom` CLI via
`app/src/cli_runner.rs` using idempotency keys on retries and surfacing CLI
refusals verbatim.

- **Reads:** `workspace_snapshot` (bots, projects, indexed tasks with live
  `needsYou` reasons and active Worker counts, workspace tags),
  `available_agents` (probed local CLI presets), `project_detail` /
  `project_records`, `task_detail` / `task_records`, `worker_list`,
  `panel_info`.
- **CLI-backed mutations:** `bot_create`, `bot_update`, `bot_delete`,
  `project_create`, `project_update`, `project_delete`, `project_restart`,
  `project_send`, `task_create`, `task_update`, `task_status`, `task_note`,
  `task_delete`, `worker_spawn`, `worker_stop`, `reset_knock`, `wake_cancel`.
- **Scoped files & terminal drawer:** `bot_files_list`, `bot_file_read`,
  `bot_file_write` (`bots/<id>/` containment; generated guides read-only),
  `project_files_open`, `task_files_open`, `task_file_preview`
  (`tasks/<id>/files/` containment), `attach_panel`, `terminal_write`,
  `terminal_resize`, `detach_panel`.
- **Responsiveness:** inode-cached persistent WAL `Store`, indexed SQL task
  queries, non-blocking background `hc` blocked-panel cache (`3s` TTL, `800ms`
  timeout), paused polling while `document.hidden`, and recursive `app/build.rs`
  UI asset watching.

## Build and verification

Needs Rust and Zig 0.16 ([building.md](../operations/building.md)):

```sh
cargo run --manifest-path app/Cargo.toml        # desktop dev window
cargo build --locked --manifest-path app/Cargo.toml
```

Automated checks are in [focused checks](../operations/building.md#focused-checks).
