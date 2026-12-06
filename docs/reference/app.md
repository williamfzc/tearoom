---
type: reference
title: App contract
description: Authoritative contract for the optional Tauri desktop window under the Format-6 Bot, Project, Task, and Worker model.
tags: [reference, app, desktop, contract]
timestamp: 2026-12-05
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

The desktop follows a three-layer **Progressive Side Peek** drill-down mapping
directly onto **Project → Task → Terminal (Bot or Worker)**:

- **Layer 0 (Project view):** calm primary canvas for the active Project with
  two tabs — **`Thread`** (owner ↔ Bot conversation) and **`Tasks`**
  (status-grouped tactile cards: `Needs you`, `In progress`, `Waiting`,
  `To do`, collapsible `Delivered`/`Canceled` with `Show N more`). No permanent
  sidebars, no pill-soup clutter, no folder/worktree pickers.
- **Layer 1 (Task Side Peek sheet):** clicking any Task row slides out a
  floating rounded **Task Side Peek** card from the right without losing scroll
  position (`⤢` promotes to full screen; `Esc`/`×` dismisses). Shows Task
  header, description, explicit **Status** dropdown, tags, collapsed
  deliverable previews (`tasks/<id>/files/`), the **Workers** panel, and the
  Task audit stream.
- **Layer 2 (Terminal Side Peek):** clicking `>_` on a Project Bot, Task
  Worker, or running Wake opens its live `hc` terminal (`tearoom::hc::attach`) at
  desktop widths in split view (overlay on narrow windows) with **Full screen** / **Split
  view** toggle, **Fresh restart** (for Bots) or **Stop** (for Workers), and
  `Esc`/`×` detach without stopping running processes.
- **Seamless macOS window chrome:** Tauri overlay titlebar
  (`titleBarStyle: "Overlay"`, `hiddenTitle: true`).

### Navigation & views

- **First-run Bot onboarding:** when no Bots exist, opens Bot creation
  prefilled from locally detected Agent CLIs (`agy`, `claude`, `codex`, `pi`),
  saving nothing until confirmed.
- **Navigation rail:** global search (`Cmd/Ctrl+K` across Projects, Tasks,
  tags, and Bots), **Projects** list (both 1-Bot direct Projects and multi-Bot
  Projects with live `Needs you` counts), and **Bots** list (name, active
  count, config access).
- **Project view (`Thread` | `Tasks`):**
  - **Header:** `#number`, inline-editable title, member Bots with observed
    session pills (`Working`, `Ready`, `Needs you`, `Not running`) + `>_`
    terminal triggers, **Copy CLI link**, and Project menu (`Manage Bots`,
    `Open Project files`, `Delete`).
  - **`Thread` tab:** chronological Markdown cards for owner and Bot messages,
    `## Plan` records, structured `--to @owner` ask cards (numbered choices +
    receipt once answered by reference), Wake cards (schedule, running command
    terminal trigger, explicit **Cancel**), and a Bot attention banner when a
    Bot session exhausted knock retries with unacknowledged inbox items
    (**Open terminal**, **Fresh restart**, or **Retry knock**). Composer
    visibly displays the resolved recipient (defaulting to the sole Bot in a
    1-Bot Project with `×` to send a quiet note) and offers `@Bot` autocomplete
    in multi-Bot Projects so explicit `mentions` are written deterministically.
  - **`Tasks` tab:** status filter tabs (`Active`, `Needs you`, `Delivered`,
    `All`), tag/keyword search, status-grouped dense Task cards naming each
    live `Needs you` reason, and **New task** (`Cmd/Ctrl+N`) composer.
- **Task view (Layer 1 Side Peek or full screen):**
  - **Header:** `#number`, inline-editable title and description, parent
    Project link, unified **Status** dropdown (`To do`, `In progress`,
    `Waiting`, `Delivered`, `Canceled`, `Reopen` backed by `task status`),
    inline tag editor, `Needs you` reasons chip, **Copy CLI link**, and **Open
    Task files**.
  - **Workers section:** lists all one-shot Workers bound to the Task — active
    (`pending`/`launching`/`running`) and settled
    (`done`/`empty`/`failed`/`canceled`/`lost`/`unconfirmed`). Includes **Spawn
    worker** (preset Agent CLI selector or custom argv + prompt + optional
    cwd), **Stop**, `>_` terminal attach, and an expandable raw diagnostic tail
    viewer when a Worker settled without a `worker report`. A live
    `blocked`/`error` Worker displays an amber banner with direct terminal
    attach.
  - **Audit stream & deliverables:** chronological `task_records` (status
    transitions, Worker spawns, reports, settled summaries, owner notes) with
    collapsed-by-default deliverable cards under `tasks/<id>/files/` expanding
    inline for images, videos, and local `.html` walkthroughs.
- **Bot page:** editable `name`, verbatim `command` argv, read-only `id` and
  `bots/<id>/` path, Markdown editor for `SOUL.md`, `MEMORY.md`, and `memory/`,
  member Projects list, and **Delete Bot**. No duplicate standalone Chat view
  exists because a 1-Bot Project handles direct chat cleanly.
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
