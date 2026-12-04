---
type: reference
title: App contract
description: Authoritative contract for the optional Tauri desktop window (Bot pages, Project and Task + Comments rooms, and the terminal drawer).
tags: [reference, app, desktop, contract]
timestamp: 2026-12-04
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

- **Layer 0 (Quiet card canvas):** Project task lists and Bot page task lists show
  one calm list of grouped tactile cards (`Needs you` with warm amber accent,
  `Working`, `Waiting`, `Delivered` with `Show N more` overflow). No permanent
  side panels, no pill-soup border clutter, no raw CLI argv on primary headers,
  and no tutorial prose in chrome.
- **Layer 1 (Floating Side Peek sheet):** Clicking any task row in a Project or
  Bot list slides out an inset rounded **Task Side Peek** card on the right
  without losing list scroll position (with a unified **Status** dropdown
  `● In progress ▾`, `>_` terminal trigger, `⤢` expand to full-screen focus,
  and `×` / `Esc` dismiss). Deliverable
  attachments (`walkthrough.html`, screenshots, videos) stay collapsed as a
  one-line card inside the posting comment (`▸ filename`) and expand on click.
- **Layer 2 (Terminal Side Peek):** Clicking `>_` opens the live `hc`
  terminal beside the task at desktop widths, or over it on narrower windows.
  `Esc` / `×` detaches without stopping the Bot.
  **Full screen** expands the same attached session to the whole window and
  **Split view** returns it; nothing re-attaches.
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
- **Bot page (per-Bot home):** selecting a Bot opens its workspace view with
  `name`, `SOUL.md` one-line purpose, live `needs you` / `working` summary
  counts, and three tabs it keeps between visits:
  - **Chat** (default): the direct conversation with that Bot in its **direct
    Room** (`kind: direct`, one per Bot). Tearoom opens the Room with the first
    message (`room create --direct --bot`, which returns the existing one) and
    every message wakes `@bot`; the Room is staffed by that Bot alone, never a
    project or task, and is never offered as a parent. A **Needs you** strip on
    top lists, as summaries only, each of the Bot's tasks that wait for the
    owner and opens the task when clicked — answering happens in the task.
  - **Tasks:** status/keyword filters (`Active`, `Needs you`, `Delivered`,
    `All`) and grouped cross-project task cards; clicking any row opens its
    **Task Side Peek** card in place (or full focus via `⤢`).
  - **Config:** view and edit the Bot's `name` and full `command` argv (creation
    UI may help prefill preset yolo and model flags directly into `command`;
    immutable `id` and home path `bots/<id>/` shown read-only), its Markdown
    home files (`SOUL.md`, `MEMORY.md`, and `memory/`), and **Delete Bot**.
    Deleting a Bot that has a direct Room takes that conversation with it, so
    the second confirming click passes `--confirm`.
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
    a **Needs you** chip naming every reason the task waits for the owner, one
    line of current state (stage, `waiting_on`, the latest handoff as a link to
    its Record, and each Bot's panel state except a Bot whose blocked banner
    already carries it), **Participants** editor (roster +
    optional **Coordinator**), quiet `>_` terminal trigger, `⋯` menu (`Latest
    handoff`, `Duplicate as sibling task`, `Copy room link`, `Open Room files`,
    `Delete`), and the initial task brief.
    **Duplicate as sibling task** opens the New Task composer prefilled with the
    current title, brief, and tags under the same parent Project so the owner
    can dispatch a parallel comparison/racing run to another Bot in one step.
  - **Comment stream:** Records render as full-width chronological tactile
    Markdown cards (author, timestamp, inline/fenced code, explicit
    `→ @bot` wake indicator or warm-amber `@you` highlight, stage tags,
    collapsed-by-default attachment cards under `rooms/<id>/files/` expanding on
    click for native inline image/video previews and local `.html` walkthrough
    previews, propagated child-task events, and clickable `↩` reply jumps).
    Single-Bot and multi-Bot Rooms share this same layout without left/right
    chat-bubble splits. Only a recorded `delivered` carries the delivery
    accent; words in the text never do.
  - **Structured asks:** an open `--to @owner` ask shows its numbered choices
    (`ask.options`) and a free-text field. Answering sends one owner Record
    with `--reply-to <room>#<ask seq>` and `--to @<asking Bot>`, so only that
    ask clears and the Bot is woken; an answered card stays as a receipt
    marking the chosen option and linking the answering Record.
  - **Needs-you surfaces above the stream:** a banner for a live
    `blocked`/`error` panel quoting only what the terminal reported (no reason
    is inferred from the `blocked` state); one **adjudication card** per
    `unknown` delivery, scoped to that delivery and Bot — **Mark delivered**
    (`delivered`), **Skip** (`skip`), or **Retry** (`retry`, armed by a second
    click that reads `Confirm retry to @bot`) beside **Open terminal** — and a
    pinned **Delivered** summary with **Reopen** and **Reply @bot**. Adjudication
    never changes the task's progress; replacing the panel stays **Fresh
    restart** in the terminal drawer.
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
  - **Grouped task cards:** both Project overview and the Bot page **Tasks**
    tab group tasks cleanly (`Needs you`, `Working`/`In progress`, `Waiting`,
    `To do`, `Delivered`, `Canceled` with `Show N more` overflow past 5 history
    items) using dense single-line rows showing `#number`, title, concise
    context, and relative freshness. A row that needs the owner adds one reason
    line (`Needs your answer: <question>`, `Blocked terminal`, `Uncertain
    delivery`).
  - **Thread events:** adjacent one-hop events from the same task fold into one
    line (`canceled → reopened`) whose every stage opens that task on the
    Record behind it. A written event carries no wake claim: whether a
    coordinator was actually reached is delivery state, not something the event
    says.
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
  the Bot behind the latest open ask, else the `coordinator`, else the most
  recent speaking Bot or first roster Bot; clicking `×` switches to a quiet
  note (`to: []`), and typing `@` offers Room Bots and other saved Bots
  (`Joins on send`). Bot-to-Bot CLI sends remain explicitly addressed.
- **Copy room link (S7):** copies one self-contained CLI join recipe targeting
  that exact Room in the single workspace (including `TEAROOM_HOME` when a
  non-default root is active).
- **Needs you:** an amber indicator with three separately named sources —
  `ask` (an unresolved explicit `--to @owner` ask, cleared by the owner reply
  that references it or by closing the task), `blocked` (a live
  `blocked`/`error` panel, cleared only in the terminal), and `unknown` (an
  unresolved `unknown` delivery, cleared only by adjudication). One task can
  carry several; settling one leaves the others flagged. It routes directly to
  the owner and opens the asking Record or the affected Bot's terminal; the
  lists only summarise. Task views pick up new Records and state changes on
  polls, deferring a rebuild while an input or delivery action is focused.

## Live Bot terminal drawer

Clicking `>_` (or a Bot's status entry) slides out an on-demand dark-ink
**Terminal Side Peek** sheet attached to that Room-Bot's `hc` panel via framed
`terminal.attach` (`tearoom::hc::attach`).

- Header shows the Bot name, runtime/Room context, tinted lifecycle status, one
  tab per Room Bot when multiple Bots share a Room, an explicit **Fresh
  restart** button backed by `tearoom room restart` (surfacing CLI
  working/confirm refusals verbatim so long-running management or task panels
  can reset context cleanly without losing Room history), live context lines
  (`Directory`, Git `Branch` when resolved), **Full screen** / **Split view**,
  and `Esc` / `⤢` / `×` controls. A panel that is not running reads **Not
  running (normal between tasks)** with the way to start it — send a message to
  `@bot` in the Room; nothing claims the session can be restored, and no
  release reason is shown unless one was recorded.
- Interactive PTY input so trust/sign-in prompts can be cleared in place
  (including a Claude Code first-time folder-trust hint `↓` then `Enter`).
  Closing detaches without stopping Agents; switching tabs and resizing
  preserve drafts and scroll positions, and navigating away to another Room or
  composer automatically closes a drawer bound to a previous Room. A slim live
  activity strip under the Room roster surfaces observed `Working` activity
  text without opening the drawer; a `Blocked` Bot appears as a banner
  instead, so its state is never shown twice.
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

- **Reads:** `workspace_snapshot` (workspace status, `bots[]` each with
  `directRoom` (`{id, number}` or null) and `tasks[]`, top-level management
  `projects[]`, child task Rooms with `tags` and latest activity timestamps,
  and workspace tag autocomplete list; a task card carries `needsYou`, a list
  of reasons `ask` / `blocked` / `unknown`, and `askText`; a direct Room is
  never a project or a task), `available_agents` (probes `agy`, `codex`,
  `claude`, `pi` and returns editable full-argv presets), `room_detail`
  (`kind`, `openAsks[]`, `answeredAsks` mapping ask sequence to response
  sequence, `needsYou[]`, `unresolvedDeliveries[]`),
  `room_records`, `panel_info`.
- **CLI-backed mutations:** `bot_create`, `bot_update`, `bot_delete`
  (`confirm`), `bot_direct_room` (`room create --direct --bot`, lookup or
  create), `room_create` (optional `title` when brief present, `tags`),
  `room_update` (`title`, roster/coordinator, `add_tags`/`remove_tags`),
  `room_delete`, `room_restart`, `send_message`, `delivery_resolve`
  (`service resolve` for one delivery to one Bot; `confirm` applies to
  `retry` only, the CLI stays the authority).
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
