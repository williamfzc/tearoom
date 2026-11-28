---
type: reference
title: App contract
description: The optional Tauri faces — the desktop window over local workspaces and the phone window over the LAN face.
tags: [reference, app, desktop, ios, contract]
timestamp: 2026-11-28
---

# App contract

The app (`app/`, one Tauri crate, two faces) is the optional windowed view of
Tearoom's Rooms and conversation. It is a view over
the same Store and message rules as the CLI; it adds no entity, identity, or
remote-serving boundary. The product statement is in
[product.md](../product.md#command-surface); the browser face it replaced is
recorded in [../log.md](../log.md).

The desktop opens the [task list](../product.md#desktop-task-workspace).
It reads the same local task Store as [CLI task intake](cli.md#task-list).
Previously opened project Rooms are available under **Projects**.

The two faces share the UI (renderers, composer, conversation) and differ
only in the transport behind one seam (`app/ui/transport.js`): the desktop
face talks to the local Store and CLI through Tauri commands; the phone face
talks to the paired Mac's [LAN face](lan-face.md) over fetch.

## Behavior

- **Agents & prompts / auto-bootstrap** (desktop) — on desktop startup,
  `bootstrap_agents` probes installed CLIs (`claude`, `codex`, `pi`) and reads
  their non-secret local configuration and configured default models
  (`~/.claude/settings.json` / `ANTHROPIC_MODEL`, `~/.codex/config.toml` +
  `auth.json`, `~/.pi/agent/settings.json` + `models.json`). Ready tools are
  bootstrapped once into the task list Store through `role init` without
  overwriting edits or resurrecting deleted roles (`bootstrapped_agents` in
  `workspace.json`). The **Agents & prompts** dialog (opened from the rail
  footer or **Customize** in the composer) lists each Role's tool, readiness
  (`Ready` / `Not configured`), detected default model, and model override;
  clicking **Edit** updates a Role's instructions and optional model override
  through `role update` (clearing `--model` when left blank), and **New Bot**
  creates custom Roles through `role init`. The CLI remains the single owner
  for agent-type flag mapping ([cli.md](cli.md#room-lifecycle)). On
  macOS setup prefers Codex bundled with ChatGPT when present, picks the
  highest versioned `claude` executable when multiple builds exist across
  `PATH` and nvm Node installations, and otherwise falls back to the first
  matching standalone CLI.
- **New task** (desktop) — in the task workspace, opening with no Room
  selected (or clicking `+ New task` / pressing `Cmd/Ctrl+N`) displays the
  centered instant-dispatch composer instead of a modal dialog: choose an
  optional directory (`Task directory (auto)` by default, or pick a folder /
  checkout / new worktree branch without creating the Room yet), type the task
  prompt (whose first line names the Room), toggle one or more ready Agent
  chips (remembered across runs via `tearoom.homeRoles`, defaulting on first run
  to one configured Role; unselect all to create an unstaffed shared note), and
  press `Enter` to create the task Room, bind the chosen directory, add the
  selected Roles, and send the initial assignment in one step (`Shift+Enter`
  inserts a newline). Legacy project-only workspaces keep the `#room-create`
  modal, and `Cmd/Ctrl+Enter` submits dialog forms (`Mark delivered` / `Reopen`
  and project modal creation).
- **Participants** (desktop) edits the open Room's roster (`room roles --add/--remove`)
  and optional coordinator (`--mediator`) in place, so a direct chat can grow
  into a group in the same Room, and returns focus to the composer after
  saving. Adding a role preserves history and starts no
  work until addressed. A To do may have no participants. The roster minimum
  is the CLI's rule, not the app's: the app surfaces the CLI's refusal
  verbatim ([cli.md](cli.md#room-lifecycle)).
- **Bind directory** — the header chip reads `Bind directory` while unbound,
  then names the binding: the folder's name, `Task directory` (managed by
  Tearoom), `Worktree · <branch>`, or `Repo · <branch>` (a repository's
  primary checkout); its tooltip is the full path with the branch. A
  binding that is gone shows an amber `Directory missing · Locate…`, and
  one whose binding cannot be read shows `Directory unavailable · Locate…` —
  the tooltip carries the error text. Opening the chip offers `Open
  directory`, `Choose directory…`, `Use task directory` (`Managed by
  Tearoom`), recent repositories by name, and, after a folder is picked,
  `Use selected directory`; a repository opens the `Choose a checkout`
  picker distinguishing its primary checkout, existing worktrees, and
  creating a new worktree. A missing directory states "The task directory
  is missing; choose a directory or use the task directory to repair it."
  and hides `Open directory`. Select the current binding to change it.
- **Reads** go through the Tearoom Store directly (`Store::open`,
  `resolve_room`, `read`). Reads never start the collaboration service and
  persist no cursor; the read boundary lives in the window only.
- **Sends** run the CLI `send` command as a subprocess of the selected
  workspace. Message composition, roster validation, mentions, and service
  activation therefore have one owner (the CLI path). If the record was
  saved but the service did not start, the app shows the CLI's
  "record saved" warning instead of a failure. Retrying the same payload
  after a failed response in the same window reuses its idempotency key.
- **Composer** — the Mac uses `TEAROOM_ACTOR` when set, then the macOS
  account name, with `me` as a fallback. The phone keeps a previously saved
  sender name or uses `me`. An unstaffed task accepts shared notes (its
  placeholder reads `Add a shared note · add participants to assign work`,
  and clearing recipients in a staffed Room reads `Add a shared note · @ to
  address a Bot`). Type `@`
  to find a role in the current Room and
  select it to address that Bot. On desktop, a fresh message goes to the first
  Bot in the roster by default. Choosing a mention replaces that default
  and further mentions add recipients. Clear the recipients to leave a
  shared note. These choices become explicit delivery targets.
  When an addressed role's live panel reports Working,
  the placeholder announces queueing, because the runtime queues addressed
  delivery to a busy instance. The app remembers draft text and recipients
  together per workspace and Room while the window is open. Text left in the
  message body follows the [ordinary addressing rule](cli.md#append-and-read).
  If a participant is removed, the app drops that recipient from the draft
  and asks the person to check the remaining recipients.
- **Room deletion** — the header's `More Room actions` menu holds Delete
  for the selected Room. The first click runs the CLI's guards unarmed and reads its
  confirmation sentence (the record count); the second click deletes. The
  webview confirm replaces the CLI's `--confirm` repeat, never its guards:
  leaf checks, unresolved deliveries, and confirmation all run on both
  clicks, and the CLI stays the single owner of the refusal wording. A
  delete closes the Room and clears the remembered selection. The phone
  face has no deletion; the LAN face carries no destructive endpoint.
- **Open project** — select an existing Tearoom project from the file picker.
  The app remembers explicitly opened projects and folders initialized
  during project Bot setup. The picker offers past paths under **Recent
  projects** and checks a recent path only after selection. Selecting a
  project Room uses its existing Store for reads, sends, and panel attach.
- **Room list** — the desktop rail is titled `Tasks` and holds a `⋯` menu
  named `More rail actions` (`Open project…`), `+ New task` (with `⌘N`), a
  search field, and a rail-footer **Agents & prompts** button (`#rail-bots`).
  The search placeholder is
  `Search tasks` in the task workspace and `Search rooms` when only project
  workspaces are listed; on a first run with no tasks the field is hidden.
  Collapse a workspace or a Room's child branch to focus the
  list. Rows show a coarse age label (`now`, `5m`, `3h`, `2d`, then the date)
  instead of a clock time. Search filters the list immediately and shows
  matches inside collapsed branches. Clearing the search restores the prior
  collapse state. On narrow
  screens, Back leaves the Room list open through subsequent refreshes. On
  reopening, the app restores the last selected workspace and Room if it finds
  them and reads their saved history from the beginning.
- **Tasks** (desktop) groups Rooms by [derived progress](cli.md#task-progress-records)
  under `To do`, `In progress`, and `Delivered`, ordering newer tasks (by last
  record or creation time) first within each group. The Room header carries the
  `Participants` chip (`Add participants` while a task Room has no Bots),
  the directory chip, and a `⋯` menu named `More Room actions` holding
  `Mark delivered` / `Reopen` and `Delete`; there is no message count.
  Use **Mark delivered** to record evidence or **Reopen** to record a reason.
  The action writes a shared note through the CLI. A task that needs the
  person shows an amber `Needs you` marker at the row's end on desktop
  widths (a dot on narrow screens) for a live `blocked`/`error` panel, an
  unresolved `unknown` delivery, or a missing task directory; activating it
  selects the task and
  opens the Bot's terminal, or focuses the directory control when the task
  directory is the reason.
- **CLI discovery** — sends need the `tearoom` binary: `TEAROOM_CLI` if set,
  otherwise a sibling `tearoom` binary next to `tearoom-app`, then `tearoom`
  on `PATH`, `~/.cargo/bin`, `~/.local/bin`, `/opt/homebrew/bin`,
  `/usr/local/bin`, or existing `~/.nvm/versions/node/*/bin` directories
  (newest Node version first). The child gets an extended `PATH` so the
  service and Agent terminals it starts later resolve tools the way a
  person's shell would.
- **Conversation view** — records render as group-chat clusters grouped by
  author, each run opening with a round avatar; a Bot's avatar opens its
  terminal, people keep a neutral one, and the person's own messages
  (matching the current sender) align right. Hovering or keyboard-focusing
  a message reveals a copy action for its text.
  Inline code and fenced code blocks render as formatted code inside messages;
  mentions are highlighted, addressed messages show a
  `→ @role` route line, a `Delivered` or `Reopened` progress record displays
  its status tag above the bubble, and a `reply_to` reference reads
  `↩ <author of the referenced record>` once that record is loaded in the
  Room, otherwise `↩ room#seq` (clicking jumps to and highlights the
  referenced record when loaded). Empty unstaffed tasks explain how to add
  participants above or leave a shared note below.
  Content that is neither plain text nor a message object renders verbatim.
  New records arrive by polling with an explicit `after` boundary.

## Role panel drawer

Clicking a sender that is a configured role of the Room — its name above a
bubble, the `▸` expand button under one of its messages, or its avatar in the
status strip — opens an inline terminal attached to that role's
panel. The stream is herdr-core's framed `terminal.attach` over the hc
socket (the same bytes Herdr's panes show), wrapped by `tearoom::hc::attach`;
the webview renders it with the vendored xterm.js.
The drawer's header reads `Terminal`, with the Bot's tinted lifecycle
status at the right and one tab per Bot. Under the tabs it shows the panel's
context as label/value
lines: `Directory` (the full path with the home prefix shortened to `~`),
`Branch` when Git resolves one for that checkout, and `Model` when the Bot
has one. A command that changes directory
inside the terminal can be inspected in the terminal output.

- **Interactive, like a Herdr pane**: typing goes to the agent's PTY, so
  first-use prompts can be resolved without leaving the app. herdr-core
  allows several viewers per panel; the most recently active one owns the
  size. Closing the drawer detaches the viewer; the panel keeps running.
- Switching tabs attaches that Bot's terminal and leaves the other Bots
  running.
- **The drawer docks when there is room for both the terminal and chat**.
  At narrower widths it covers the conversation until closed. In the docked
  view, drag the drawer's left edge to resize it. The app remembers the width
  and fits it to the available space. The divider snaps when the conversation
  and terminal approach equal widths, and its indicator yields slightly at
  the width limits. Reduced Motion removes the indicator movement. The
  terminal relayouts live and both scroll positions are preserved.
- The Bot status strip under the Room's title shows one pill per Bot: its
  avatar, then — on desktop widths — its role name, then the status.
  Clicking a pill opens that Bot's terminal. A specific activity is shown
  only when the Agent reported one (for example `Running browser checks`);
  a reported reason shows as `Needs your reply`, `Needs approval`, or
  `Needs sign-in`. The lifecycle labels are `Working` (with an elapsed
  timer once the app observed the transition to working), `Finished` (the
  Agent's turn ended — not task delivery), `Ready` (a live panel that is
  idle), `Starting…` (a non-live panel with a `pending` or `submitting`
  delivery), `Waiting for ready` (a live panel that has reported nothing while
  a delivery is queued), `Needs you` (any other blocked or error report, an
  `unknown` delivery, or a launch error such as a missing task directory),
  `Not running` (no live panel and no unresolved delivery), `Status unknown`
  (a live panel that has reported nothing with no queued delivery), and
  `Status unavailable` (the lookup failed). Each result
  updates independently. Working avatars pulse unless Reduced Motion is
  enabled, and attention states are amber. Judge the work from its
  evidence. The drawer uses the same labels and connects if a panel
  appears.
- The drawer explains when it is waiting for output, when no panel is live,
  and when a connection fails. It stays reachable at narrow desktop widths.
  A previously used missing panel can require reconciliation. See the
  [delivery contract](../architecture/collaboration.md#conversation-continuity-and-replacement).
- This is a view over an existing Role's runtime state — no new entity, no
  admission change; whoever can reach the hc socket can already attach.

## What it refuses

- No editing of records, moving of Rooms, or deleting existing reusable role
  definitions. Creating a child Room and deleting reusable role definitions
  stay with the CLI (the desktop can update a Role's instructions and optional
  model override through `role update`).
- No network serving from the desktop window: it is a client of the local
  Store and CLI, never a server. The phone face is likewise a client only —
  its serving counterpart is the paired Mac's LAN face (see
  [lan-face.md](lan-face.md)).
- No signature verification: the author remains an unverified label.

## The phone face (iOS)

The same crate builds for iOS (`cargo tauri ios …`), where the Rust command
surface is compiled out entirely: the face is a bare webview whose UI runs
the remote transport against the paired Mac's LAN face. First run shows the
connect gate — the address and six-digit code from `tearoom collab pair` —
and a successful pairing stores the endpoint and token locally. After that
it behaves like the desktop conversation with these differences:

- One workspace (the paired one); discovery, the folder picker, and the
  workspace picker gate do not exist on the phone.
- New task, Bot setup, and participant editing are desktop-only; the
  LAN face carries no Room or Role mutation endpoints.
- The role-panel drawer does not exist: the LAN face carries no terminal
  stream, so Bot names render as static text without the attach affordance.
  The phone webview boots without the Tauri global; terminal commands resolve
  only when the desktop drawer is used.
- Reads poll `records` with the same explicit `after` boundary at the same
  cadence as the desktop. Sends go through `/v1/send` with a phone-generated
  idempotency key scoped to the exact Room, text, author, and recipient set
  (recipient order is canonical); the key is kept locally until the send is
  confirmed or refused, and unconfirmed keys are not silently evicted.
  Retrying an unchanged payload after a lost response therefore replays the
  saved record, while changing any of those fields gets a fresh key and
  cannot turn an edit into an idempotency conflict. A confirmed send forgets
  its key, so sending the same message again appends a new record. A network
  failure and a 5xx response are uncertain; a 4xx refusal is definite. A
  saved record whose wake failed returns as a 200 warning carrying the
  record, and the face shows the same saved-with-warning message as the
  desktop; a genuinely refused send shows the face's error.
- A failed poll shows a reconnect hint without discarding the selected Room;
  a later successful poll restores the conversation and reads from its
  in-memory boundary. A poll that fails immediately after pairing keeps its
  network error instead of being replaced by the empty-workspace hint. Only
  the newest poll applies: a slow older response cannot hide a newer success
  or clear a newer failure gate.
- A revoked token (or a Mac you no longer trust) offers Pair again on the
  gate; it forgets the stored endpoint and token and returns to the connect
  screen. The selected Room and history are left for the next pairing.
- The threat model is the LAN face's ([lan-face.md](lan-face.md)); the
  token stays on the device.

Distribution is personal sideloading; packaging and store distribution are
pending and tracked in [../architecture/status.md](../architecture/status.md).

## Build and run

The app needs the same toolchain as the CLI (Rust and Zig 0.16, see
[building](../operations/building.md)); the Tauri dependencies come from
Cargo. From the repository root:

```sh
cargo run --manifest-path app/Cargo.toml        # development window
cargo build --locked --manifest-path app/Cargo.toml
cargo tauri ios build --target aarch64-sim      # phone face, simulator
```

The first iOS scaffold is `cargo tauri ios init` inside `app/`. Its
generated project lives under `app/gen/apple/` — deliberately untracked
like the rest of `gen/`, since `tauri ios init` reproduces it. One manual
step does not survive regeneration and must be reapplied after a fresh
`init`: `gen/apple/tearoom-app_iOS/Info.plist` carries the LAN-face keys —
`NSAppTransportSecurity` → `NSAllowsLocalNetworking` (the face speaks plain
HTTP to the paired Mac) and `NSLocalNetworkUsageDescription` (iOS asks
before touching the local network). The webview's CSP for iOS comes from
the checked-in `app/tauri.ios.conf.json`.

The icon source is `app/icons/icon.svg`, drawn on the macOS icon grid
(1024 canvas, 824 rounded-square body, r=185). Render it with `resvg` —
`qlmanage` thumbnails flatten the transparent background onto white — then
build the `icon.icns` set with `iconutil`, and force a rebuild so the binary
re-embeds the icon.

Signed and notarized bundles are not yet shipped; packaging is pending and
tracked in [../architecture/status.md](../architecture/status.md).

## Verification

See [focused checks](../operations/building.md#focused-checks) for the desktop
command tests and the browser checks for both faces. The real-Agent desktop
journey is tracked in the [evaluation set](../evaluations.md#evaluations).
