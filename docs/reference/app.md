---
type: reference
title: App contract
description: Authoritative contract for the optional Tauri desktop window (Task + Comments rooms and Bot Status pages).
tags: [reference, app, desktop, contract]
timestamp: 2026-12-01
---

# App contract

The desktop app (`app/`) is the optional visual interface over Tearoom's single
user workspace (`~/.tearoom` / `TEAROOM_HOME`), paired with the CLI under the
[intent-parity principle](../product.md#interfaces-app-and-cli). It adds no
entity, identity, desktop-only capability, or remote-serving boundary.
Implementation gaps against the currently shipped pre-cutover app are tracked
in [status.md](../architecture/status.md#bot-model-cutover); the pre-cutover
iOS/LAN phone face is deferred outside the core cutover
([lan-face.md](lan-face.md)).

## Desktop behavior

- **First-run Bot onboarding:** on first launch with no Bots, the desktop opens
  Bot creation prefilled from locally detected Agent CLIs (`agy`, `claude`,
  `codex`, `pi`), saving nothing until confirmed (no silent auto-bootstrap and
  no hidden auto-created Rooms).
- **Navigation rail:** holds **Bots** (each Bot with its name and optional
  cross-Room active/needs-you summary — never a single misleading global status
  dot) and **Projects** (top-level management Rooms), with each project's child
  tasks grouped beneath into **Active** (`Needs you`, `In progress`, `Waiting`,
  `To do`, newest activity first) and **History** (`Delivered`, newest delivery
  first). There is no **Open project…** folder picker, no **Bind directory**,
  and no worktree chooser.
- **Bot Status page (per-Bot home):** selecting a Bot opens its dedicated
  workspace view with avatar, editable `name`, `SOUL.md` purpose, live active
  task count (`N active`), and two tabs:
  - **Home (Status):** all task Rooms this Bot belongs to across every project,
    grouped by status (`Needs you`, `In progress`, `Waiting`, `To do`,
    `Delivered`). Clicking any row jumps directly into that task Room.
  - **Files & Config:** view and edit the Bot's `name` and full `command` argv
    (creation UI may help prefill preset yolo and model flags directly into
    `command`; immutable `id` and home path `bots/<id>/` shown read-only), plus
    its Markdown home files (`SOUL.md`, `MEMORY.md`, and `memory/`).
- **Task Room view (Task + Comments, no chat bubbles):** opening a child task
  Room renders an Issue/Item layout:
  - **Task header & brief:** title, parent project link, projected progress
    chip (`To do`, `In progress` → **Mark delivered**, `Waiting` showing
    `waiting_on`, `Delivered` → **Reopen**), roster Bots with observed status
    pills, **Participants** editor (roster + optional **Coordinator**), `⋯`
    menu (`Latest handoff`, `Copy room link`, `Open Room files`, `Mark
    delivered`/`Reopen`, `Delete`), and the initial task brief / assignment
    card (showing origin when created from a parent Room).
  - **Comment stream:** Records render as full-width chronological Markdown
    comment cards (author, timestamp, inline/fenced code, explicit `→ @bot`
    wake badge when addressed, `Waiting`/`Delivered`/`Reopened` status tags,
    links to files under `rooms/<id>/files/`, propagated child-task events, and
    clickable `↩` reply jumps). Single-Bot and multi-Bot Rooms share this same
    layout without left/right chat-bubble splits.
- **Project management Room view:** combines the project's status-grouped task
  overview (showing active / needs-you / waiting / delivered counts at a
  glance) with its coordination comment stream where direction is discussed,
  child tasks are broken out, and one-hop `Delivered`/`Reopened` events land.
- **New task composer:** **New task** (`Cmd/Ctrl+N`) creates a child task Room
  under the selected project. Bots are chosen via `@` (required `>= 1` Bot;
  chips show removable `@bot` selections). Offers **Save as To do** (wakes
  nobody) and **Assign** (sends first addressed assignment and starts work).
  `Enter` submits; `Shift+Enter` inserts a newline.
- **Comment composer & data paths:** reads go directly to the Store
  (`Store::open`, never starting the service or saving cursors) and poll with
  an explicit `after` boundary. All invariant-bearing mutations (Bot edits,
  Room creation, roster changes, comments/sends, deletion) invoke the `tearoom`
  CLI via `app/src/cli_runner.rs`, reusing one idempotency key per failed
  payload retry and surfacing CLI refusals verbatim. Typing `@` offers Room
  Bots and other saved Bots (`Joins on send`).
- **Copy room link (S7):** copies one self-contained CLI join recipe targeting
  that exact Room in the single workspace (including `TEAROOM_HOME` when a
  non-default root is active).
- **Needs you:** amber indicator on project task rows and Bot Status pages for
  a live `blocked`/`error` panel or an unresolved `unknown` delivery. Routes
  directly to the owner and opens that Bot's terminal drawer or resolution
  commands (`collab deliveries` / `collab resolve`).

## Live Bot terminal drawer

Clicking any Bot's avatar or status pill opens an inline xterm.js terminal
attached to that Room-Bot's `hc` panel via framed `terminal.attach`
(`tearoom::hc::attach`).

- Header shows `Terminal`, tinted lifecycle status, one tab per Room Bot, and
  live context lines (`Directory`, Git `Branch` when resolved) reflecting where
  the process actually is.
- Interactive PTY input so trust/sign-in prompts can be cleared in place.
  Closing detaches without stopping Agents; switching tabs and resizing
  preserve drafts and scroll positions.
- Status pills display only observed states: `Working` (with elapsed timer and
  optional observed activity text; pulses unless Reduced Motion is enabled),
  `Finished` (turn ended — not task delivery), `Ready` (`idle`), `Starting…`,
  `Waiting for ready`, `Needs you` (`blocked`/`error`/`unknown` — amber,
  still), `Not running`, `Status unknown`, `Status unavailable`.

## Desktop IPC contract

Desktop reads (`Store::open` + `hc`) never start the collaboration service;
all invariant-bearing mutations invoke the `tearoom` CLI via
`app/src/cli_runner.rs`. Pre-cutover multi-workspace (`workspaces`,
`workspace_pick`, `workspace_open`, `rfd`), `bootstrap_agents`,
task-directory/worktree IPC, and the deferred LAN/iOS face (`src/lan*`) are
removed cleanly in the format-5 cutover.

- **Reads:** `workspace_snapshot` (workspace status, `bots[]`, top-level
  management `projects[]`, grouped child task Rooms), `available_agents`
  (probes `agy`, `codex`, `claude`, `pi` and returns editable full-argv presets),
  `room_detail`, `room_records`, `panel_info`.
- **CLI-backed mutations:** `bot_create`, `bot_update`, `bot_delete`,
  `room_create`, `room_update`, `room_delete`, `room_bots_update`, `send_message`.
- **Scoped files & terminal drawer:** `bot_files_list`, `bot_file_read`,
  `bot_file_write` (canonical containment strictly inside `bots/<id>/`;
  generated `AGENTS.md`/`CLAUDE.md` read-only), `room_files_open`,
  `attach_panel`, `terminal_write`, `terminal_resize`, `detach_panel`.

## Build and verification

Needs Rust and Zig 0.16 ([building.md](../operations/building.md)):

```sh
cargo run --manifest-path app/Cargo.toml        # desktop dev window
cargo build --locked --manifest-path app/Cargo.toml
```

Automated checks are in [focused checks](../operations/building.md#focused-checks).
