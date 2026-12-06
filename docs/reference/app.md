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
drill-down over **Project → Task → Terminal (Bot or Worker)**:

- **Layer 0 (Project canvas):** the active Project's **Thread** owns the
  center: chronological owner ↔ Bot conversation in which every Record carries
  its author's avatar and name, structured asks, `## Plan` records, Wake cards,
  and a docked composer whose recipient and **Send** share one row. A message
  that names a Task by `#number` renders a **Task card** with that Task's state
  or attention reason; selecting it opens the Task peek. A Project with one Bot
  says **Direct chat with @name** in its header and shows the Bot's identity
  when the Thread is empty. The left rail lists Projects and expands each into
  its active Tasks plus **All tasks**; the Task board is a view reached there,
  with `Active` / `Needs you` / `Delivered` / `All` filters, tag/keyword search,
  status-grouped rows, and **New task**.
- **Layer 1 (Task Side Peek card):** selecting a Task slides out a
  **Task Side Peek** from the right without moving the Thread (`⤢` promotes to
  full screen; `Esc`/`×` dismisses, restoring focus to the Task card or rail row
  that opened it). It orders what the owner needs next: live `Needs you`
  reasons, the description and **Edit details**, deliverable previews
  (`tasks/<id>/files/`), collapsed **Workers** (spawn, stop, `>_` attach,
  diagnostic tail; open when a Worker exists), and a collapsed **Activity**
  fold. The header carries `#number`, the title, an explicit **Status** dropdown,
  and a menu with **Open Task files** and **Copy CLI link**.
- **Layer 2 (Terminal Side Peek):** selecting a Bot avatar in the Project
  header, a Worker's `>_`, or a running Wake opens its live `hc` terminal
  (`tearoom::hc::attach`) at desktop widths in split view (overlay on narrow
  windows) with **Full screen** / **Split view**, **Fresh restart** (Bots) or
  **Stop** (Workers), and `Esc`/`×` detach without stopping running processes.
- **Seamless macOS window chrome:** Tauri overlay titlebar
  (`titleBarStyle: "Overlay"`, `hiddenTitle: true`).

### Navigation & views

- **First-run setup:** when no Bots exist, one screen prefilled from locally
  detected Agent CLIs (`agy`, `claude`, `codex`, `pi`) keeps name, launch
  command, and `SOUL.md` under **Advanced**; a single explicit **Create Bot and
  start chatting** confirmation saves the Bot and its first Project, lands in
  the Thread, and focuses the composer. Nothing is saved before that
  confirmation.
- **Navigation rail:** global search (`Cmd/Ctrl+K` across Projects, Tasks,
  tags, and Bots), a **Projects** list with its add action beside the heading
  whose rows expand into Tasks and **All tasks**, and a **Bots** group (name,
  active count, configuration).
- **Project header:** inline-editable `#number`/title, a **Direct chat with
  @name** line (or the member count) under the title, and one named Bot pill per
  member with an observed status dot (state in the label and accessible name;
  selecting the avatar opens the terminal). The Project menu holds **New task**,
  **Open Bot terminal**, **Copy CLI link**, **Open Project files**, **Manage
  Bots**, and **Delete Project**. There is no separate primary New-task button in
  the header.
- **Thread:** chronological Markdown cards for owner and Bot messages with
  author avatars and names, `## Plan` records, structured `--to @owner` ask
  cards (equal-weight choices and a receipt once answered by reference), Wake
  cards (schedule, running command terminal trigger, explicit **Cancel**), and a
  Bot attention banner for exhausted knock retries (**Open terminal**,
  **Fresh restart**, **Retry knock**). The composer stays docked at the bottom;
  its recipient and **Send** share one row, it visibly resolves the recipient
  (defaulting to the sole Bot in a 1-Bot Project with `×` to send a quiet note),
  and it offers `@Bot` autocomplete in multi-Bot Projects. An empty Thread names
  the Bot the owner is talking to.
- **Task board (reached from the rail's `All tasks`):** status filter chips
  (`Active`, `Needs you`, `Delivered`, `All`), tag/keyword search,
  status-grouped Task rows naming each live `Needs you` reason, **New task**,
  and separate collapsed `Delivered`/`Canceled` disclosures with `Show N more`.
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
