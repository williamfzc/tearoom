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

- **Roles** (desktop) — the rail opens the Role library, titled
  `Roles for <project>`, listing each Role's name, purpose, and an
  **Edit** action. **New role** and **Edit** switch the same dialog to a
  full-height authoring view (`New role` / `Edit @name`) with
  **Cancel** and **Create role** / **Save changes**. A Role has a name, an
  optional purpose (validated to 120 characters in the form, stored as
  typed), and standing instructions; its purpose text is what assignment
  menus show. **Run with** selects the runtime when creating; editing
  shows a read-only `Runs with <runtime>` instead, and a runtime listed as
  installed without configuration reads `installed, setup may be
  required`. **Model override** stays blank to use the runtime default;
  a detected default is shown as `Detected default: …`, and the Role home
  appears in the editor details. Saving passes the purpose, instructions,
  and model through the [role CLI](cli.md#room-lifecycle) unchanged and
  reports the CLI's effectiveness notice (`Running sessions keep their
  current settings; new work uses this configuration.`) when launch
  settings changed. A freshly picked project folder becomes the save
  target even before it is an opened workspace. On startup,
  `bootstrap_agents` probes local Antigravity CLI, Claude Code, Codex, and Pi configuration
  and saves a starter Role once per configured tool (recorded in the task
  Store so fresh task Stores bootstrap once while deletions are respected)
  with a purpose like `General-purpose tasks with Claude Code`; it preserves
  edits. On macOS, runtime discovery prefers Codex bundled
  with ChatGPT and the highest versioned Claude Code executable across
  PATH and nvm.
- **New task** (desktop) — **New task** or `Cmd/Ctrl+N` opens the task
  composer. Roles are assigned by typing `@` in the prompt or using the
  **@ Assign** button: suggestions
  list each saved Role with its purpose, choosing one toggles it into the
  remembered selection (choose again to remove). A row under the prompt
  renders removable `@role` chips (`Assigning to @codex × @claude ×`) once
  Roles are chosen. No
  Role is preselected: the main action starts as **Save as To do** and
  becomes **Assign to <Role>** once Roles are chosen. With Roles selected,
  **Save as To do** is also available as a separate action and keeps the
  remembered selection for the next task.
  `Enter` submits and `Shift+Enter` inserts a newline. The desktop creates
  new tasks in the task list. Existing project Rooms open through
  **Open project…**. If creation succeeds but assignment fails, the app
  opens that Room and keeps the unsent assignment in its composer.
- **Participants** (desktop) edits the open Room's roster through
  `room roles`. **Automatic coordination** reveals the optional
  coordinator; saving updates the roster without sending a message. The
  composer's `@` suggestions separate Room members from saved Roles (the
  latter join on send), so choosing a recipient never reads like a roster
  edit.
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
  account name, with `me` as a fallback. The phone uses `me` on a fresh
  install and honors a sender already present in local storage.
  On the Mac the composer shows **Shared note**,
  selected recipients, or queueing when a selected Role is working.
  A Room with one Role selects it by default. An unstaffed or multi-role
  Room defaults to a shared note. Typing `@` in the draft (or clicking `@`)
  offers Room
  members and saved Roles — each with its purpose; a Role outside the Room
  notes `Joins on send`. Choosing one addresses the draft,
  and sending to a Role outside the Room adds it to the roster first;
  until then it remains a draft choice. Clearing recipients sends a shared
  note. Draft text and
  recipients are kept together per Room while the window is open. A
  removed participant is dropped from an existing draft. Text left in
  the message follows the [ordinary addressing rule](cli.md#append-and-read).
- **Room link** (desktop) — the header's `More Room actions` menu holds
  **Copy room link**, which copies a CLI recipe that addresses exactly this
  Room and holds a brief status notice in the header so polling does not
  clear it prematurely: task Rooms carry their Store location
  (`TEAROOM_TASK_HOME=<root> tearoom --task-list …`), project Rooms carry
  the workspace directory (`cd <root> && tearoom …`). The pasted recipe
  reads the history and lists available Roles, with commented examples
  for adding Roles to the roster and assigning work,
  which is how an assistant outside Tearoom
  [takes over a Room](../domain/user-stories.md#s13-an-external-assistant-takes-over-a-room-from-the-cli).
- **Room deletion** — the header's `More Room actions` menu holds Delete
  for the selected Room. The first click keeps the menu open, runs the CLI's
  guards unarmed, and reads its confirmation sentence (the record count);
  the second click deletes and closes the menu. The
  webview confirm replaces the CLI's `--confirm` repeat, never its guards:
  leaf checks, unresolved deliveries, and confirmation all run on both
  clicks, and the CLI stays the single owner of the refusal wording. A
  delete closes the Room and clears the remembered selection. The phone
  face has no deletion; the LAN face carries no destructive endpoint.
- **Open project** — select an existing Tearoom project from the file picker.
  The app remembers explicitly opened projects and folders initialized
  during project Role setup. The picker offers past paths under **Recent
  projects** and checks a recent path only after selection. Selecting a
  project Room uses its existing Store for reads, sends, and panel attach.
- **Room list** — the desktop rail holds **New task**, **Open project…**,
  **Roles**, and search, hidden until the first task exists. **Active** shows
  To do and In progress (showing relative activity time). **History** shows
  Delivered tasks with their recorded evidence, newest delivery first.
  Search covers the selected view, including delivery evidence in History.
  Select a history result to open its original Room at the delivery
  record. On narrow screens, Back returns to the list from an open Room or
  the new-task composer. On reopening, the
  app restores the last selected Room when available. **Latest handoff** in
  its actions jumps to the most recent addressed record from a person or
  Agent. Automatic runtime wakes and shared notes leave that link in place.
- **Tasks** use the [derived progress](cli.md#task-progress-records).
  The Room header carries the stage chip (`To do`, `In progress`, or
  `Delivered`; clicking `In progress` opens **Mark delivered** and clicking
  `Delivered` opens **Reopen**), the
  `Participants` chip (`Add participants` while a task Room has no Bots),
  the directory chip, and a `⋯` menu named `More Room actions` holding
  `Latest handoff` (when an addressed record is loaded), `Copy room link`,
  `Mark delivered` / `Reopen`, and `Delete`; there is no message count.
  Use **Mark delivered** to record evidence or **Reopen** to record a reason.
  The action writes a shared note through the CLI. A task that needs the
  person shows an amber `Needs you` marker at the row's end on desktop
  widths (a dot on narrow screens) for a live `blocked`/`error` panel, an
  unresolved `unknown` delivery, or a missing or unreadable task directory.
  Activating it selects the task and
  opens the Bot's terminal, or focuses the directory control when the task
  directory is the reason. The drawer keeps uncertain delivery visible even
  after the panel has reported a lifecycle state and offers **Copy resolve
  commands** with the workspace's `collab deliveries` and `collab resolve`
  commands with the uncertain record's sequence and explicit outcomes
  ([CLI reconciliation](cli.md#delivery-boundary)).
- **CLI discovery** — sends need the `tearoom` binary: `TEAROOM_CLI` if set,
  otherwise a sibling `tearoom` binary next to `tearoom-app`, then `tearoom`
  on `PATH`, `~/.cargo/bin`, `~/.local/bin`, `/opt/homebrew/bin`,
  `/usr/local/bin`, or existing `~/.nvm/versions/node/*/bin` directories
  (newest Node version first). The child gets an extended `PATH` so the
  service and Agent terminals it starts later resolve tools the way a
  person's shell would.
- **Conversation view** — records render as group-chat clusters grouped by
  author, each run opening with a round avatar; a Bot's avatar carries a
  two-letter monogram and opens its terminal, people keep a single-letter
  neutral one, and the person's own messages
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
  avatar, its role name, and the status (keeping the role name visible on
  narrow desktop widths too).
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
- New task, Role setup, and participant editing are desktop-only; the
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
  failure, response timeout, incomplete success response, and a 5xx
  response are uncertain. A 4xx refusal is definite. A saved record whose
  wake failed returns as a 200 warning carrying the record. The face shows
  the same saved-with-warning message as the
  desktop; a genuinely refused send shows the face's error.
- A failed workspace poll shows a reconnect hint without discarding the selected Room;
  a later successful poll restores the conversation and reads from its
  in-memory boundary. A poll that fails immediately after pairing keeps its
  network error instead of being replaced by the empty-workspace hint. Only
  the newest poll applies: a slow older response cannot hide a newer success
  or clear a newer failure gate. A failed history read keeps the conversation
  visible and shows an inline retry status, including at phone widths.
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
