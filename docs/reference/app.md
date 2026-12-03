---
type: reference
title: App contract
description: Authoritative contract for the optional Tauri desktop window (Task + Comments rooms and Bot Status pages).
tags: [reference, app, desktop, contract]
timestamp: 2026-12-03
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

The target desktop interaction follows a three-layer **Progressive Side Peek**
(slide-over sheet) pattern (implementation gap tracked in
[status.md](../architecture/status.md#bot-model-cutover)):

- **Layer 0 (Quiet card canvas):** Project task lists and Bot Status pages show
  one calm list of grouped tactile cards (`Needs you` with warm amber accent,
  `Working`, `Waiting`, `Delivered` with `Show N more` overflow). No permanent
  side panels, no pill-soup border clutter, no raw CLI argv on primary headers,
  and no tutorial prose in chrome.
- **Layer 1 (Floating Side Peek sheet):** Clicking any task row in a Project or
  Bot list slides out an inset rounded **Task Side Peek** card on the right
  without losing list scroll position (with a unified **Status** dropdown
  `● In progress ▾`, `>_` terminal trigger, `⤢` expand to full-screen focus,
  and `×` / `Esc` dismiss). Bot **Memory & Config** opens via the same on-demand
  Side Peek pattern rather than sharing permanent screen width. Deliverable
  attachments (`walkthrough.html`, screenshots, videos) stay collapsed as a
  one-line card inside the posting comment (`▸ filename`) and expand on click.
- **Layer 2 (Terminal Side Peek overlay):** Clicking `>_` slides out the live
  `hc` terminal as a floating dark-ink sheet over the right edge (dimming the
  underlying thread softly; `Esc` / `×` detaches without stopping the Bot).
- **Seamless macOS window chrome:** uses Tauri overlay titlebar
  (`titleBarStyle: "Overlay"`, `hiddenTitle: true`) so traffic lights blend into
  the navigation rail with zero redundant OS titlebar seam.

- **First-run Bot onboarding:** on first launch with no Bots, the desktop opens
  Bot creation prefilled from locally detected Agent CLIs (`agy`, `claude`,
  `codex`, `pi`), saving nothing until confirmed (no silent auto-bootstrap and
  no hidden auto-created Rooms).
- **Navigation rail:** holds a global quick-search input (`Cmd/Ctrl+K`,
  filtering Bots, Projects, active tasks, and History across `#number`, title,
  tags, and Bot names), **Bots** (each Bot with its name, plain active/needs-you
  count, and an inline expand toggle to jump straight into that Bot's active
  tasks — never a single misleading global status dot), and **Projects**
  (top-level management Rooms), with each project's child tasks grouped beneath
  into **Active** (`Needs you` first, then `In progress`, `Waiting`, `To do`)
  and collapsible **History** (`Delivered`, `Canceled`). There is no **Open
  project…** folder picker, no **Bind directory**, and no worktree chooser.
- **Bot Status page (per-Bot home):** selecting a Bot opens its quiet single-column
  workspace view with `name`, `SOUL.md` one-line purpose, live `needs you` /
  `working` summary counts, status/keyword filters (`Active`, `Needs you`,
  `Delivered`, `All`), grouped cross-project task cards, and a direct bottom
  chat bar (`Message @bot…`):
  - Typing a message and pressing `Enter` directly starts a task Room (or
    `General` management Room if none exist yet), wakes `@bot`, and slides open
    its **Task Side Peek** with zero manual task forms.
  - Clicking any task row opens its **Task Side Peek** card in place (or full
    focus via `⤢`).
  - **Memory & Config** (header action → on-demand Side Peek sheet): view and
    edit the Bot's `name` and full `command` argv (creation UI may help prefill
    preset yolo and model flags directly into `command`; immutable `id` and home
    path `bots/<id>/` shown read-only), plus its Markdown home files (`SOUL.md`,
    `MEMORY.md`, and `memory/`).
- **Task Room view (Task + Comments, no chat bubbles):** renders in the
  **Task Side Peek** card or full-screen focused view (`⤢`) as an Issue/Item
  layout:
  - **Task header & brief:** short Room number (`#108`), inline-editable title
    (click title to edit, `Enter` saves via `room_update`, `Esc` cancels),
    parent project link, one unified **Status** dropdown (`To do`, `In progress`,
    `Waiting`, `Delivered`, `Canceled`, plus `✓ Mark delivered` / `◷ Mark
    waiting…` / `⊘ Cancel task…` / `↺ Reopen task`), inline tag editor (`L`
    focuses tag input, autocompletes existing project/workspace tags,
    deterministic muted hues), roster Bots with observed activity freshness,
    **Participants** editor (roster + optional **Coordinator**), quiet `>_`
    terminal trigger, `⋯` menu (`Latest handoff`, `Duplicate as sibling task`,
    `Copy room link`, `Open Room files`, `Delete`), and the initial task brief.
    **Duplicate as sibling task** opens the New Task composer prefilled with the
    current title, brief, and tags under the same parent Project so the owner
    can dispatch a parallel comparison/racing run to another Bot in one step.
  - **Comment stream:** Records render as full-width chronological tactile
    Markdown cards (author, timestamp, inline/fenced code, explicit
    `→ @bot` wake indicator or warm-amber `@you` highlight with inline **Reply**
    on unresolved `--to @owner` asks,
    `Waiting`/`Delivered`/`Canceled`/`Reopened` / `PASS` verdict accent,
    collapsed-by-default attachment cards under `rooms/<id>/files/` expanding on
    click for native inline image/video previews and local `.html` walkthrough
    previews, propagated child-task events, and clickable `↩` reply jumps).
    Single-Bot and multi-Bot Rooms share this same layout without left/right
    chat-bubble splits.
- **Project management Room view:** pairs an inline-editable project title
  (`Tasks` / `Thread` tabs), filterable grouped task cards with click-to-peek
  task inspection, and an always-ready bottom management chat bar (`Message
  @coordinator…`) so the owner can converse directly with the management group
  without filling out task forms (sending switches smoothly to `Thread`, where
  direction is discussed, child tasks are broken out, and one-hop
  `Delivered`/`Canceled`/`Reopened` events land):
  - **VS Code-style preview tabs:** single-click navigation reuses one italic
    preview tab (staying hidden when only one tab is open); double-clicking a
    tab or rail entry, expanding a task (`⤢`), or sending a message pins the
    tab cleanly.
  - **Status & secondary filters (`F` / `/` to focus, `Esc` to clear):**
    clean status tabs (`Active`, `Needs you`, `Delivered`, `All`) paired with an
    expandable search/tag/Bot filter control (`#number`, title, tags, and
    `waiting_on`).
  - **Grouped task cards:** both Project overview and Bot Status Home group
    tasks cleanly (`Needs you`, `Working`/`In progress`, `Waiting`, `To do`,
    `Delivered`, `Canceled` with `Show N more` overflow past 5 history items)
    using dense single-line rows showing `#number`, title, concise context, and
    relative freshness.
- **New task composer:** **New task** (`Cmd/Ctrl+N`) creates a child task Room
  under the selected project. Bots are chosen via `@` (required `>= 1` Bot;
  chips show removable `@bot` selections and compact Agent CLI badges). Title
  is optional when a brief is provided (deriving a starter title from the
  brief's first line, editable later in place or by Bots), and optional `tags`
  can be attached with autocomplete. Offers **Save as To do** (wakes nobody)
  and **Assign** (sends first addressed assignment and starts work). `Enter`
  submits; `Shift+Enter` inserts a newline.
- **Comment composer & data paths:** reads go directly to the Store
  (`Store::open`, never starting the service or saving cursors) and poll with
  an explicit `after` boundary. All invariant-bearing mutations (Bot edits,
  Room creation, roster changes, comments/sends, deletion) invoke the `tearoom`
  CLI via `app/src/cli_runner.rs`, reusing one idempotency key per failed
  payload retry and surfacing CLI refusals verbatim. For owner messages, the
  composer automatically selects a transparent default recipient (`→ @bot ×`)
  without requiring manual `@` typing — picking the sole Bot in a 1-Bot Room,
  the Bot with an unresolved `@you` ask, else the `coordinator`, else the most
  recent speaking Bot or first roster Bot; clicking `×` switches to a quiet
  note (`to: []`), and typing `@` offers Room Bots and other saved Bots
  (`Joins on send`). Bot-to-Bot CLI sends remain explicitly addressed.
- **Copy room link (S7):** copies one self-contained CLI join recipe targeting
  that exact Room in the single workspace (including `TEAROOM_HOME` when a
  non-default root is active).
- **Needs you:** amber indicator on project task rows and Bot Status pages for
  an unresolved explicit `--to @owner` ask (cleared when `owner` replies in
  that Room or a task closes), a live `blocked`/`error` panel, or an unresolved
  `unknown` delivery. Routes directly to the owner and opens the asking Record
  or affected Bot's terminal drawer / resolution commands
  (`service deliveries` / `service resolve`).

## Live Bot terminal drawer

Clicking `>_` (or a Bot's status entry) slides out an on-demand dark-ink
**Terminal Side Peek** sheet attached to that Room-Bot's `hc` panel via framed
`terminal.attach` (`tearoom::hc::attach`).

- Header shows the Bot name, runtime/Room context, tinted lifecycle status, one
  tab per Room Bot when multiple Bots share a Room, an explicit **Fresh
  restart** button backed by `tearoom room restart` (surfacing CLI
  working/confirm refusals verbatim so long-running management or task panels
  can reset context cleanly without losing Room history), live context lines
  (`Directory`, Git `Branch` when resolved), and `Esc` / `⤢` / `×` controls.
- Interactive PTY input so trust/sign-in prompts can be cleared in place
  (including a Claude Code first-time folder-trust hint `↓` then `Enter`).
  Closing detaches without stopping Agents; switching tabs and resizing
  preserve drafts and scroll positions, and navigating away to another Room or
  composer automatically closes a drawer bound to a previous Room. A slim live
  activity strip under the Room roster surfaces observed `Working`/`Blocked`
  activity text without opening the drawer.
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
  management `projects[]`, child task Rooms with `tags` and latest activity
  timestamps, and workspace tag autocomplete list), `available_agents`
  (probes `agy`, `codex`, `claude`, `pi` and returns editable full-argv presets),
  `room_detail`, `room_records`, `panel_info`.
- **CLI-backed mutations:** `bot_create`, `bot_update`, `bot_delete`,
  `room_create` (optional `title` when brief present, `tags`), `room_update`
  (`title`, roster/coordinator, `add_tags`/`remove_tags`), `room_delete`,
  `room_restart`, `send_message`.
- **Scoped files & terminal drawer:** `bot_files_list`, `bot_file_read`,
  `bot_file_write` (canonical containment strictly inside `bots/<id>/`;
  generated `AGENTS.md`/`CLAUDE.md` read-only), `room_files_open`,
  `room_file_preview` (canonical containment strictly inside `rooms/<id>/files/`
  for inline image/video rendering and local `.html` walkthrough preview),
  `attach_panel`, `terminal_write`, `terminal_resize`, `detach_panel`.

- **Local responsiveness contract:** desktop read handlers reuse a cached
  persistent WAL `Store` keyed by `(root, inode)` (avoiding per-call SQLite
  WAL close `F_FULLFSYNC` stalls) and bulk record/relation queries
  ([persistence.md](../architecture/persistence.md#append-and-read-contract)).
  `workspace_snapshot` reads live `hc` blocked panels from a non-blocking
  background cache (`3s` TTL, `800ms` timeout) so an absent or slow `hc` daemon
  never stalls initial window paint; `panel_info` uses the same `800ms` probe
  timeout. The renderer coalesces in-flight polls, pauses polling while
  `document.hidden`, diffs chrome state to skip idle DOM rebuilds, avoids
  CSP-blocked inline scripts, and relies on `app/build.rs` watching `app/ui/`
  recursively so asset edits re-embed reliably.

## Build and verification

Needs Rust and Zig 0.16 ([building.md](../operations/building.md)):

```sh
cargo run --manifest-path app/Cargo.toml        # desktop dev window
cargo build --locked --manifest-path app/Cargo.toml
```

Automated checks are in [focused checks](../operations/building.md#focused-checks).
