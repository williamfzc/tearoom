---
type: reference
title: App contract
description: Authoritative contract for the optional Tauri desktop window (Task + Comments rooms and Bot Status pages) and iOS LAN phone face.
tags: [reference, app, desktop, ios, contract]
timestamp: 2026-11-30
---

# App contract

The app (`app/`, one Tauri crate, two faces) is the optional windowed view over
Tearoom's single user workspace (`~/.tearoom` / `TEAROOM_HOME`). It adds no
entity, identity, or remote-serving boundary. Both faces share the UI behind
one transport seam (`app/ui/transport.js`): desktop talks to the local Store
and CLI via Tauri commands; phone talks to the paired Mac's
[LAN face](lan-face.md). Implementation gaps against the currently shipped
pre-cutover app are tracked in
[status.md](../architecture/status.md#bot-model-cutover).

## Desktop behavior

- **First-run Bot onboarding:** on first launch with no Bots, the desktop opens
  Bot creation prefilled from locally detected Agent CLIs (`agy`, `claude`,
  `codex`, `pi`), saving nothing until confirmed (no silent auto-bootstrap);
  saving the first Bot ensures the default `General` top-level Room exists with
  that Bot on its roster.
- **Navigation rail:** holds **Bots** (each Bot with its name and optional
  cross-Room active/needs-you summary — never a single misleading global status
  dot) and **Projects** (top-level management Rooms, including `General`), with
  each project's child tasks grouped beneath into **Active** (`Needs you`,
  `In progress`, `Waiting`, `To do`, newest activity first) and **History**
  (`Delivered`, newest delivery first). There is no **Open project…** folder
  picker, no **Bind directory**, and no worktree chooser.
- **Bot Status page (per-Bot home):** selecting a Bot opens its dedicated
  workspace view with avatar, editable `name`, `SOUL.md` purpose, live active
  task count (`N active`), and two tabs:
  - **Home (Status):** all task Rooms this Bot belongs to across every project,
    grouped by status (`Needs you`, `In progress`, `Waiting`, `To do`,
    `Delivered`). Clicking any row jumps directly into that task Room.
  - **Files & Config:** view and edit `bot.json` (editable `name`, `agent`,
    full editable `command` argv prefilled with unattended/yolo presets,
    optional `model`, read-only `device: local`, immutable `id`, home path
    `bots/<id>/`), `SOUL.md`, `MEMORY.md`, and `memory/`.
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
  overview (showing active / needs-you / delivered counts at a glance) with its
  coordination comment stream where direction is discussed, child tasks are
  broken out, and one-hop `Delivered`/`Reopened` events land.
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
  live context lines (`Directory`, Git `Branch` when resolved, `Model` when
  set) reflecting where the process actually is.
- Interactive like a Herdr pane (typing reaches the Agent PTY so trust/sign-in
  prompts can be cleared in place). Closing detaches without stopping Agents;
  switching tabs and resizing preserve drafts and scroll positions.
- Status pills display only observed states: `Working` (with elapsed timer and
  optional observed activity text; pulses unless Reduced Motion is enabled),
  `Finished` (turn ended — not task delivery), `Ready` (`idle`), `Starting…`,
  `Waiting for ready`, `Needs you` (`blocked`/`error`/`unknown` — amber,
  still), `Not running`, `Status unknown`, `Status unavailable`.

## Phone face (iOS)

The same crate builds for iOS (`cargo tauri ios …`) with desktop Rust commands
compiled out. First run shows the six-digit pairing gate (`tearoom collab
pair`) against the paired Mac's [LAN face](lan-face.md):

- Read-and-comment view over the paired workspace: no Bot setup, Room creation,
  deletion, or terminal drawer.
- Polls with explicit `after` boundaries (only the newest poll applies);
  persists per-payload idempotency keys until confirmed (`200`) or definitely
  refused (`4xx`), keeping keys across network failures/`5xx`.
- Offers **Pair again** if the token is revoked. Distribution is personal
  sideloading; signed packaging is tracked in
  [status.md](../architecture/status.md).

## Build and verification

Needs Rust and Zig 0.16 ([building.md](../operations/building.md)):

```sh
cargo run --manifest-path app/Cargo.toml        # desktop dev window
cargo build --locked --manifest-path app/Cargo.toml
cargo tauri ios build --target aarch64-sim      # iOS simulator
```

After a fresh `cargo tauri ios init`, reapply `NSAllowsLocalNetworking` and
`NSLocalNetworkUsageDescription` to `app/gen/apple/tearoom-app_iOS/Info.plist`.
Automated checks are in [focused checks](../operations/building.md#focused-checks).
