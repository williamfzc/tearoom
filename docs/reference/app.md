---
type: reference
title: App contract
description: Authoritative contract for the optional Tauri desktop window under the Format-6 Bot, Project, Task, and Worker model.
tags: [reference, app, desktop, contract]
timestamp: 2026-12-13
---

# App contract

The desktop app (`app/`) is the optional visual interface over Tearoom's single
user workspace (`~/.tearoom` / `TEAROOM_HOME`), paired with the CLI under the
[intent-parity principle](../product.md#interfaces-app-and-cli). Its optional
phone view shares those workspace operations through a separate access boundary.
Remaining acceptance for the Format-6 desktop is tracked in
[status.md](../architecture/status.md#format-6-cutover).

## Browser remote access

The desktop can share its current workspace with several paired browsers on a
trusted local network. Put the phone and desktop on the same Wi-Fi network.
Open **Settings → Remote access → Connect phone**, then scan the QR code or
open the link on the phone. The link goes directly to the desktop over HTTP on
its local IPv4 address. It expires after two minutes and can be used once.

Leaving Settings cancels a pending invitation. A paired browser can reload
without scanning again for up to 30 days. Add device creates a new single-use
invitation on the current listener, including a custom HTTPS origin. The paired
device list shows each device's pairing date and expiry and lets you disconnect
one device. Disconnecting the last device also closes remote access unless an
invitation is still valid. **Disconnect all**
revokes all paired devices and disables remote access. Quitting the app closes
the listener, then restores it on the next launch while valid paired devices
remain. A browser can also log out its own session.

The desktop-hosted browser can read conversations, reply to Decisions,
update Tasks, upload attachments and preview Project or Task files. Its
[allowed operations](../../src/gateway/mod.rs) also include stopping
Workers and cleaning up orphaned or finished sessions. It cannot attach a
terminal, launch a Worker directly, change Bot commands or set a local Task
workspace path.

A phone or computer browser can also connect directly to a
[headless server](../architecture/remote-servers.md). That endpoint has
separate device pairing and supports live terminals. It does not require
the desktop app. Pair each headless server separately. See the
[session cookie rules](../architecture/remote-servers.md#pairing-authentication-and-security-boundary)
for same-host ports and upgrades.

The desktop listener stays off until pairing starts. **Use a custom HTTPS address**
accepts an owner-managed HTTPS origin with a certificate trusted by the phone.
Its proxy forwards to `http://127.0.0.1:7761` and preserves the public `Host`.
For same-computer testing, the custom address also accepts
`http://localhost:7761` and `http://127.0.0.1:7761`. Keep the desktop awake
while using the phone view.

## Desktop behavior

On macOS, closing the window hides it. **Open Tearoom** in the menu bar or
reopening the app restores it. Desktop-hosted phone access remains available
while the app and machine are running. **Quit Tearoom** or `⌘Q` ends that
access and requests local service shutdown. The normal macOS app prompts
when it detects active Workers. See the
[quit lifecycle](../architecture/desktop-frontend.md#state-machine-and-invariants).

The desktop is one minimalist work window that decouples **Projects** (pure
Task workspaces) from **Bots** (direct conversational command centers):

- **Direct empty entry:** launching with zero Bots or zero Projects enters
  the workspace immediately (no forced setup screen). The empty workspace, **New
  Project**, and **New Bot** modals create Projects and Bots independently in
  any order.
- **Layer 0 (Project Task Board or Bot Direct Chat):**
  - Selecting a **Project** renders a pure single-row header (inline-editable
    title with optional description tooltip, `<done>/<total> done` progress
    counter when Tasks exist, an on-demand `Filter` toggle once 5+ Tasks exist
    or a filter is active, `+ New task`, `⋯` menu with `Add description` /
    `Edit description`, `Open folder` for the local
    [Project folder](storage-layout.md#file-contracts), and `Delete Project` — zero
    `Chat` tabs and zero Bot badges; description stays hidden at rest and edits
    inline on demand),
    an expandable Task filter bar (search, single-chevron status select, tag
    select only when tags exist, and `Needs your attention` only when open
    needs exist, collapsed by default until `Filter` or a `#tag` pill is clicked)
    and hairline-grouped Tasks (`Needs you`, `In progress`,
    `Waiting`, `To do`, `Done` collapsed by default when active tasks exist
    with `Show N more`, `Canceled` collapsed) with bare 18px status glyphs and
    no redundant `Task / Status` header bar or repeated group status labels
    outside `Needs you`. Active rows show a single live dot on the left and
    clean text timing on the right; idle `In progress` tasks fall back to their
    assignee and timestamp without a separate `Idle` pill. Any unlinked
    Project-level Wakes appear below the groups (with `Pause`/`Resume`, `Run
    now`, `Cancel`, and `>_` when running); Task-bound Waits live inside their
    Task Side Peek instead. Each row's timestamp follows its latest Task
    activity and advances its relative time without a full board refresh.
  - Selecting a **Bot** renders that Bot's **Direct Chat** backed by its
    implicit direct Project (`direct_bot_id`) plus optional isolated **Side
    session** tabs (`side_bot_id`): a clean single-row header (Bot name, live
    status pill only while active or needing attention, a quiet inline
    `.bot-model-badge` Agent/model summary when configured, `Schedules N` when
    standing wakes exist, an **Open terminal** header button (⌘J), and a
    `⋯` **Bot menu** with **Schedules** when empty and **Settings**),
    a compact inline **Session tab bar** in the header when Side sessions
    exist. It includes **Main**, closable **Side** tabs with double-click
    inline rename, live dots and unread/ask badges. The `+` menu offers
    **New side session** and **New main session** / **Reset this session**. A
    left-aligned Markdown stream
    with inline cross-project `#number` Task links, up to nine minimal right-edge
    navigation ticks on scrollable 6+ turn threads (opening their turn preview leftward for clicking or
    dragging through turns), an inline `is working…` status (filtering internal
    hook/notification plumbing), and a docked
    `Enter`-to-send composer that is silent at rest and shows the send
    expectation while the Bot works (`Enter to queue · ⌘↵ follow-up`), and
    leading `/` autocomplete for deterministic Bot session controls (`/model`,
    `/compact`, `/new`, while interactive TUI menus remain in the Terminal Drawer). The
    working status card adds `Queued · delivered when @bot finishes` once a
    message is sent but not yet delivered. The status surfaces **Open terminal**
    when the session needs attention or input.
    Open structured asks dock in **ThreadAskDock** above the composer (with
    pagination across multiple open asks, collapse/expand toggle, jump-to-source
    message link, single- or multi-question choice controls, and a quiet
    **Skip** action writing `ask_action: "skip"`). Reply to a message to see its
    context while writing, and
    use **View original** to jump back from a reply. Older messages headed
    `## Plan` render as ordinary chat history with their attachments and Task
    links.
    **New session** appends a subtle **New session** divider (collapsing
    leading or consecutive reset dividers into the latest boundary), preserves older
    Records, acknowledges the old inbox backlog, resets delivery retries, and
    replaces the PTY. When the session needs recovery, the
    attention banner offers **Fresh restart** (with confirmation) and **Retry delivery**.
    **Schedules** opens the Bot's standing automation modal (backed by Wakes on
    its `direct_project`) to list, inspect prompts/commands/last output tails,
    open live wake terminals (`>_`), pause/resume, run now, cancel, or create
    cron/interval/one-shot schedules targeting an isolated Worker or the Bot.
- **Layer 1 (High-Signal Task Side Peek):** selecting a Task from a Project
  board, a `#number` link in Bot Direct Chat, or a link in another Task comment
  opens the focused **Task Side Peek** (`Esc`/`×` or clicking outside the peek
  on the main canvas dismisses and restores focus).
  Opening a Task closes the current file preview. The peek holds `#number` + `⋯`
  (**Edit title & criteria**, **Set workspace…** / **Edit workspace**, **Delete Task**) + `×`, the owning Project and
  title, a compact **Status + Assignees** strip (inline `Status` select, clickable
  `@assignee` pills + `+ Assign` toggle, and **Workspace** shown only when bound
  to a custom directory or while editing), a conditional **Task Bot sessions**
  strip (surfacing only live, unread, or attention-needing Bot sessions
  with `>_` terminal trigger or amber **Open terminal** when blocked/needing
  attention, and a restrained `Queued` chip
  while a sent comment still waits for the Bot, leaving cold Tasks uncluttered),
  an active **Wait** strip (when `waiting_wake_seq` is bound, showing the wait
  note, countdown or command, live `>_` terminal trigger when running, `Run
  now`, and `Cancel wait`; Task-bound waits are created from the CLI with
  `tearoom wake create --project <p> --task <t>`), and an aligned **Goal** row
  when completion criteria are present. Normal running Workers live in the **Workers** tab
  (marked with a live green dot while active); above the tabs, only a `blocked`
  / `error` active terminal raises an amber **Needs you** strip with **Open
  terminal**. Lost or unconfirmed runs remain inspectable in **Workers**
  without raising `Needs you`. **Hand off** on an open Task queues it for the chosen Bot
  and shows the handoff in **Activity**. **Assigned** lists the responsible
  Bots; Workers are temporary execution records and do not change that list.
  The scrollable **Activity** tab shows human and Bot comments, status
  transitions, handoffs, `session_reset` **New task session** dividers, and
  policy denials with `e<seq> · HH:MM` stamps, `author → @targets` routing,
  renderer-local **New** unread dividers on revisit, and 3-line faded excerpts
  for expandable long updates (with routine `task_created` / non-handoff
  `task_updated` events grouped and collapsed by default).
  The **Workers** tab lists active Workers at the top with two-line rows
  (static prompt goal plus live `panelActivity`, `model`, and `e<seq>`
  anchor; clicking a row or `>_` opens its live terminal, plus **Stop**) and
  settled runs below as expandable items with prompt, report, duration,
  `model · e<seq>` anchor, and collapsed **Diagnostics** (exit code, signal,
  and raw tail).
  Open **Decision**
  cards sit above the Task's progress and tabs and accept a choice or a written
  reply. Replies to Task comments carry the original note into the composer
  and include its Bot author in the wake recipients. The **Files** tab lists regular files in `TEAROOM_TASK_FILES`
  opening images, video, sandboxed HTML, and bounded text/Markdown in the shared
  right-hand third pane (or `Open folder`). A docked
  **Comment** composer with `@Bot` autocomplete and a live recipient summary
  that states what sending will do (`Wakes @a, @b` while the recipients are
  idle, `Queues for @a · ⌘↵ follow-up` while they work). A
  comment wakes the assignees plus Bots mentioned in the submitted comment; a
  working Bot receives it after its current turn.
  Status transitions that require a reason prompt for one in the pane.
  Delivering or canceling explains the effect on active Workers and any linked
  waiting Wake before applying the change.
- **Message attachments:** Both Direct Chat and Task comments accept file
  selection, file drops, and clipboard-pasted images or files (including Finder
  copies and unnamed screenshots, while keeping rich-text pastes as text).
  Draft images render inline thumbnails with click-to-zoom lightbox previews;
  all draft attachments show upload progress and can be removed or retried,
  deduplicating identical files before send. Messages can contain attachments
  without text. A sent image opens in the same lightbox as Task previews, and
  other attachments download with their original names. Files are stored
  with the conversation or Task that owns the message.
- **Shared composer behavior:** Direct Chat and Task comments use the same
  TipTap editor with atomic `@Bot` tokens and an accessible mention list.
  `Enter` sends when the mention list is closed and no IME composition is
  active; `Shift+Enter` adds a line break, and the usual undo/redo shortcuts
  use ProseMirror history. While the addressed Bot is working, `Enter` queues
  the message for its next turn and `⌘↵` sends a follow-up instead. The editor
  grows to its bounded height and then
  scrolls. Text and mention nodes serialize to the plain-text newline form
  stored in Records; both selected tokens and literally typed `@Bot` names
  contribute recipients. Per-conversation drafts retain the document, reply
  target, attachments, and idempotency key across polls and closing or
  reopening the Task while the app remains loaded.
- **Layer 2 (Terminal & File Preview Overlay):** the right-hand overlay
  drawer is shared between live `hc` terminals (`tearoom::hc::attach`) and file
  previews. Choosing **Open terminal** from a Bot's `⋯` menu, `>_` on a Task
  Bot session, `>_` on a running Wake, clicking **Open
  terminal** on a blocked session, or selecting
  an active Worker in the **Workers** tab attaches its live terminal
  (`Esc`/`×` detaches without stopping running processes); clicking a
  previewable Task file or attachment opens it at full pane height with
  expand/fullscreen and `Esc`/`×` dismissal.
- **Seamless macOS window chrome:** Tauri overlay titlebar
  (`titleBarStyle: "Overlay"`, `hiddenTitle: true`).
- **Unified menus and selects:** right-clicking suppresses the WebView/browser
  default menu across the workspace and opens Tearoom's floating context menu
  for Bots, Bot session tabs, messages, terminals, text selections, and
  editable inputs. Project and Task rail rows use navigation without a context
  menu, while Task board cards retain their menu. `Esc` or an outside click
  dismisses the menu without closing the active sheet. All select dropdowns share the same floating menu
  surface, checkmark indicator, and keyboard navigation as `⋯` and context
  menus rather than falling back to OS-native popups.

### Pane layout and scrolling

Only the left navigation rail is a split column beside the main workspace
canvas; Task Side Peek, Terminal, and File Preview always open as right-hand
overlay sheets so opening or resizing them never squeezes or reflows the active
Project or Direct Chat canvas. Above `760px`, the topmost open overlay
sheet exposes a left-edge pointer and keyboard resize handle
(`ArrowLeft`/`ArrowRight`/`Home`/`End`) with locally remembered widths clamped
to the stage. At `760px` and below, open sheets fill the workspace/window; at
`640px` and below, the left rail collapses into an overlay drawer opened from
the top-left menu button.

Each region has one vertical scroll owner: the workspace view for the Project
Task Board, the transcript records for Bot messages and open questions, the
dot navigator beside long conversations (click or drag to jump), the Task Peek body outside its fixed
comment dock, the shared rail scroll area for
Projects and Bots, and the xterm viewport inside Terminal. Auto-growing
composers have no native resize corner.

### Navigation & views

- **Navigation rail:** stacked cleanly below macOS overlay traffic lights
  (`40px` top clearance on macOS desktop) with a hover-revealed collapse button
  (`⌘\`) inside one shared scroll area — a compact single-line **Needs you**
  triage list at the top whenever attention is needed (silent when empty),
  **Bots** above (`+`, calm single-line Bot monogram + name + trailing live/needs
  indicator), and **Projects** below a subtle hairline divider (display filter
  + `+`, folder icon, title + counts, defaulting non-current Projects collapsed
  with a simplified Time/Label Task tree hiding completed Tasks by default),
  keeping only **Settings** pinned in the rail footer. Implicit direct-chat and
  side-session Projects never appear under **Projects**.
- **Workspace Settings:** the rail footer opens **Settings** (also `⌘,` on
  macOS), structured into aligned two-column `.settings-row` entries with
  left-hand labels/descriptions and a unified `320px` right control column
  (`--settings-control-w`). **Appearance** (`system`, `light`, `dark`) applies to the workspace
  and terminal and persists in `$TEAROOM_HOME/theme.toml` (which also accepts
  optional `[dark]` and `[light]` token overrides). **Workers / Agents** shows
  the Agents currently allowed for Task and Wake execution. Under **Advanced → Runtime & recovery**, expand **Inspect runtime
  status** to load service and `hc` status. **Restart hc core** requires
  a second confirmation. [Clear finished](cli.md#service-agent-hc-and-skill)
  reports how many records it cleared in this workspace. The **Runtime &
  recovery** shortcut on a service error expands the status panel directly.
  Opening Settings scans local CLIs; **+ Add Agent** opens
  a single-select dropdown menu of detected Agents (selecting an Agent adds it
  immediately),
  and added rows can carry a forced model or be removed. These permissions do
  not change interactive Bot runtimes. The page also shows the active
  workspace path and lets the owner copy it.
- **Bot Settings & Creation modal:** **+ New Bot** or **Settings** on a Bot's
  Direct Chat opens a modal with an **Agent** picker aligned with `herdr-core`
  — grouped into **Installed**, **herdr-core Templates**
  (`~/.config/herdr-core/templates/*.md`), **Not installed** (full coding-CLI
  roster including `agy`, `claude`, `codex`, `pi`, `opencode`, `gemini`,
  `cursor`, `trae`, `omp`, `amp`, `goose`, `copilot`, `kimi`, `kiro`, `crush`,
  `grok`, `qoder`, `aider`), and **Custom command** — plus an editable `name`,
  directly editable launch `command` argv (so `--model`, `--effort`, or any CLI
  flags pass straight through without per-CLI pickers) with inline readiness
  tier hint and live **Test readiness** (`agent_probe`), one-click `hc` quiet
  template creation (`hc_template_save`) for non-OSC CLIs, Role & instructions
  (`SOUL.md`), **Save** / **Create Bot**, and **Delete Bot** — with zero
  Project membership UI.
- **Wakes view (projection):** a collapsible view over Project Wake Records
  ([wakes.md](../architecture/wakes.md)) shown when a Project has open Wakes,
  displaying schedule, `@bot` recipients, next run time, last outcome/tail,
  **Pause / Resume**, **Run now**, and **Cancel** — without adding a fifth
  entity.
- **Task Side Peek timeline & board live signal:** the **Activity** tab renders
  the atomic Task event log
  ([collaboration.md](../architecture/collaboration.md#durable-task-event-log-and-causal-audit))
  grouped by day with exact local `HH:MM` timestamps, showing creation, edits,
  `from → to` transitions, handoffs, comments, and policy denials with who was
  woken (`woke`). Comments that wake no Bots appear as ordinary comments. The
  **Workers** tab is the dedicated home for active and settled Worker runs
  (prompts, reports, duration, and collapsed process diagnostics), while only a
  `blocked`/`error` terminal raises an amber strip above the tabs.
  Project Task rows surface the latest live Worker activity or most recent
  timeline update directly on the board.
- **Needs you (live-derived):** amber indicator naming `ask` (Project or Task
  decision asks), `blocked`, and `attention` separately. The definitions live in
  [product.md](../product.md#desktop-workspace).

## Desktop IPC contract

Desktop reads (`Store::open` + `hc`) never start the collaboration service;
all invariant-bearing mutations invoke the `tearoom` CLI via
`src/workspace/cli_runner.rs` (proxied through `app/src/`) using
idempotency keys on retries and surfacing CLI refusals verbatim.

- **Reads:** `workspace_snapshot` (bots with `directProjectId`, user Projects,
  indexed tasks with `assignees`, `openAsks`, live `needsYou` reasons and
  active Worker counts, workspace tags), `available_agents` (probed local CLI
  catalog, `herdr-core` templates, readiness tiers, `baseCommand`, and default
  `command`), `agent_probe`, `hc_template_save`, `project_detail` /
  `project_records`, `task_detail` (including `botSessions` and `waitingWake`)
  / `task_records`, `worker_list`, `wake_show`, `panel_info` (supporting
  Project Bot, Task Bot `{ task, bot }`, Worker, and Wake targets).
- **CLI-backed mutations:** `bot_create`, `bot_update`, `bot_delete`,
  `project_create` (optional `bots`), `project_update`, `project_delete`,
  `project_restart` (optional `new_session`), `project_new_session`,
  `project_send`, `task_create` (optional `assign_bots`),
  `task_update` (`assign_bots` / `unassign_bots`), `task_status`, `task_note`
  (`to` / `reply_to` / `quiet`), `task_delete`, `task_bot_restart` (optional
  `new_session`), `task_bot_new_session`, `worker_spawn`, `worker_stop`,
  `reset_knock`, `runtime_status`, `service_restart`, `hc_restart`
  (requires `confirm: true`), `wake_create`, `wake_pause`, `wake_resume`,
  `wake_trigger`, `wake_cancel`.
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

See [building.md](../operations/building.md#desktop-development) for live
desktop development and [focused checks](../operations/building.md#focused-checks)
for verification.

```sh
make app-dev
make app-build
```
