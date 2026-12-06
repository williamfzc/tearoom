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

The desktop is one minimalist work window built around the batch-dispatch main
loop: **Project (Tasks | Chat) → Task Side Peek → Terminal (Bot or Worker)**,
with CLI/admin mechanics kept beneath the interface:

- **Direct empty entry:** launching with zero Bots or zero Projects enters
  the workspace immediately (no forced setup screen). The empty home canvas and
  the empty **Bots** view invite **New Bot** / **New Project** on demand via
  modal overlays, and attempting **New Project** with zero Bots cleanly prompts
  for **New Bot**.
- **Layer 0 (Project canvas):** a single-row Project header carries the
  inline-editable title, a **Tasks | Chat** switcher, quiet Bot terminal
  triggers (`dot + name`), and a `⋯` menu. Zero-task Projects open into
  **Chat** (clean chronological owner ↔ Bot stream with Markdown, structured
  asks, active Wake bar, slim inline `#number` Task links, and a docked
  `Enter`-to-send composer). Projects with Tasks open on the hairline-grouped
  **Tasks** overview (`Needs you`, `In progress`, `Waiting`, `To do`, `Done`
  collapsed by default when active tasks exist with `Show N more`, `Canceled`
  collapsed).
- **Layer 1 (Task Side Peek):** selecting a Task slides out a focused **Task
  Side Peek** from the right (`Esc`/`×` dismisses and restores focus). It
  shows `#number`, title/description (+ on-demand **Edit** / **Delete Task** in
  `⋯`), a live `Needs you` strip (`ask`, `blocked` with **Open terminal**,
  `attention`), a flat 2-row metadata list (**Status** + **Source** `Main chat`
  back-link), an **Outcome** section rendered only when `status_note`, a Worker
  report, or deliverable files exist, and the direct **Workers** list (elapsed
  duration, `>_` terminal attach, **Stop**, blocked banner, diagnostic tail).
- **Layer 2 (Terminal Split View):** selecting a Bot trigger in the Project
  header, a Worker's `>_`, or a running Wake opens its live `hc` terminal
  (`tearoom::hc::attach`) beside the main canvas at desktop widths (overlay on
  narrow windows, with macOS titlebar clearance) with **Full screen** / **Split
  view**, **Fresh restart** (Bots) or **Stop** (Workers), and `Esc`/`×` detach
  without stopping running processes.
- **Seamless macOS window chrome:** Tauri overlay titlebar
  (`titleBarStyle: "Overlay"`, `hiddenTitle: true`).

### Navigation & views

- **Navigation rail:** a flat **Projects** list (`No projects` when empty,
  amber count only when a Project has `Needs you` items, `+` beside the heading)
  and a single **Bots** footer entry (amber dot only when a Bot needs runtime
  attention). No search bar, nested Task tree, or duplicate Bot list appears in
  the rail.
- **Project header:** inline-editable title (no `#number` prefix), **Tasks |
  Chat** switcher, per-Bot terminal trigger buttons, and a `⋯` menu holding
  **New task**, Bot terminal entries, **Manage Bots** (when workspace has >1
  Bot), and **Delete Project**.
- **Chat (Thread):** chronological author-named Markdown cards (headings,
  lists/checklists, bold, links, code) without per-message avatars, sequence
  numbers, or Plan badges; live inline `@Bot is working…` / `Waking @Bot…`
  status row when a Bot session is active; structured `--to @owner` ask cards
  (equal-weight choices and receipt); minimal active Wake bars (**Cancel** +
  `>_` if running); Bot runtime attention banners (**Open terminal**, **Fresh
  restart**, **Retry knock**); and an auto-growing bottom composer (`Enter`
  sends, `Shift+Enter` newline; multi-Bot Projects default to the first Bot and
  expose 1-click `@Bot` target chips plus `@` autocomplete).
- **Tasks overview:** hairline-separated collapsible groups (`Needs you`,
  `In progress`, `Waiting`, `To do`, `Done`, `Canceled`) with no filter toolbar
  or `#tags`. Each row shows status dot/glyph, `#number` + title (+ optional
  `status_note`), and one right-aligned signal (amber `Needs you` label,
  `${n} running`, or relative time).
- **Bot page & creation modal:** reached from the rail footer or **New Bot**;
  exposes locally detected Agent presets (`Antigravity CLI`, `Codex`, `Claude
  Code`, `Pi`), a live **Model** picker populated from local Agent configs and
  model caches (plus `Agent default` and `Custom model…`), editable `name`,
  and Role & instructions (`SOUL.md`), keeping raw launch `command` argv under
  **▸ Advanced**. Edit mode includes a Bot switcher showing each Bot's active
  Agent/model summary, **Save**, **Delete Bot**, and member Projects list.
  Memory/advanced workspace files remain accessible via the CLI beneath the UI.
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
  `available_agents` (probed local CLI presets, `baseCommand`, and discovered
  `models`), `project_detail` / `project_records`, `task_detail` /
  `task_records`, `worker_list`, `panel_info`.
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
