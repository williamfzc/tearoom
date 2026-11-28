---
type: architecture
title: Layers and dependency direction
description: The package boundaries of the room-tree kernel, its task catalog, and its herdr-core collaboration integration.
resource: src/
tags: [architecture, boundaries, layering, clean-break]
timestamp: 2026-11-28
---

# Layers and dependency direction

The Rust implementation has these boundaries:

| Layer | Package or owner | Owns |
|---|---|---|
| Domain | `src/core.rs` | Room and Record data, content compaction, and idempotency fingerprints |
| Persistence | `src/store.rs` and `store/` | The `.tearoom` JSONL layout, Store operations, recovery, and the cross-process lock |
| Persistence | `src/store/catalog.rs` | Catalog Room metadata and `task-directory.json` for the task Store |
| Application | `src/collab.rs` and `collab/` | Roles, delivery state, and Room-to-panel coordination |
| Application | `src/collab/progress.rs` | The progress projection read by `room show`, `task list`, and the desktop |
| Application | `src/tasks.rs` | Task-catalog use cases — intake, binding, managed and Bot directories — over the normal Store |
| Application | `src/mentions.rs` | The addressing parser and the one owner of role-name validity |
| Outside | `hc.rs`, `herdr/` | Embedded herdr-core runtime client and Herdr command adapters |
| Outside | `src/cli.rs`, `cli/`, `app/`, `main.rs` | Command parsing, output, the optional desktop app face, and process entry |
| Outside | `src/cli/tasks.rs` | The `task` commands and `--task-list` scoping |
| Outside | `src/cli/room_roles.rs` | `room roles`; Role-definition commands remain in `src/cli/roles.rs` |
| Outside | `app/src/cli_runner.rs` | The one place the desktop locates and runs the `tearoom` CLI and reads its output |
| Outside | `app/src/task_directory.rs`, `app/src/room_creation.rs` | Desktop task-directory and task-intake commands over the shared task API |

Dependencies point inward. `core` imports no project package. Persistence
uses the domain types; the CLI translates commands. The kernel never imports a
scheduler, launcher, or Agent runtime. Credentials,
admission, and the hosted multi-room service were removed with the v1 model on
2026-11-07 (see [../log.md](../log.md)).

## Foundation boundary

`src/core.rs` defines the shared Room and Record data:

- Room identity: a name, an optional parent, and a creation time;
- Record: `seq`, `author`, `at`, `content` — the author is an unverified
  label, and message addressing remains in content/convention rather than a
  recipient field;
- content compaction and fingerprints used for idempotent appends.

The Store never checks identity: reading and writing require no admission,
and no Store operation creates membership as a side effect. What one Room
sees is bounded by the tree, not by permissions.

## Persistence boundary

`src/store.rs` and `store/` own the `.tearoom` layout: one workspace directory holds
the whole room tree as JSONL files behind a format marker, and the JSONL
Store operates under a cross-process flock. It may not:

- filter records by author or message addressing;
- validate or transform a signature beyond storing it verbatim;
- cache a parent's child list or any derived tree shape;
- host delivery claims, wake state, or process state.

One append holds the exclusive lock across room verification, idempotency
resolution, sequence assignment, and the append, so concurrent writers
receive a dense per-room sequence. The format boundary is specified in
[persistence.md](persistence.md).

## Outside boundary

`src/cli.rs` and `cli/` expose the command surface documented in the
[CLI reference](../reference/cli.md). The CLI owns formatting and
invocation-local options, not shared invariants. The
v1 commands `room join`, `room credential`, and the hosted `server` profile
are deleted; no alias keeps them alive. The 2026-11-09 concept pass removed
the watch and HTTP faces with the notification concept (see
[../log.md](../log.md)); the loopback `server start` and `TEAROOM_SERVER`
client mode died with it. The desktop app (`app/`) is a new optional view,
not a restoration of that remote-capable server: it opens only local
workspaces, serves nothing over the network, and owns no product or storage
invariant. It shows a role's live panel through the framed viewer protocol
the hc runtime already serves (`hc/attach.rs`, the stream Herdr panes use).
Its write paths are two by design, and that split is the rule for adding a
new desktop mutation: invariant-bearing mutations — roster changes, sends,
deletion — go through the CLI (`app/src/cli_runner.rs`) so composition,
service activation, and refusal wording keep one owner, and the desktop
surfaces the CLI's refusals verbatim; task-catalog mutations — creating a
task, binding a directory — call `tearoom::tasks` in-process
(`app/src/room_creation.rs`, `app/src/task_directory.rs`) so creation never
starts the collaboration service and never allocates a Herdr session.
The per-user local collaboration service is a new lifecycle boundary, not the
removed hosted profile or HTTP face; its contract and limits are in
[collaboration.md](collaboration.md#local-collaboration-service).

### Where to change a collaboration flow

Keep each rule with its owner and use the owning entry point in a focused
check. Changes to the desktop or phone adapter verify the outcome shown to
the user as well as any affected command or service behavior.

| Behavior | Start here | Verification |
|---|---|---|
| Set up roles or edit participants | [Role setup](../../app/ui/bot-setup.js) and the [Room roster editor](../../app/ui/room-roster.js) own their desktop dialogs. The desktop commands translate changes into the [CLI's Room and Role operations](../reference/cli.md). | [Desktop browser and command checks](../operations/building.md#focused-checks) |
| Compose, address, or send a message | [`app/ui/composer.js`](../../app/ui/composer.js) owns drafts and explicit recipient selection. [`app/ui/transport.js`](../../app/ui/transport.js) adapts desktop and phone responses to the [app's send behavior](../reference/app.md#behavior). The CLI and Store own delivery activation and record persistence, respectively. | [Desktop, phone, and LAN send checks](../operations/building.md#focused-checks) |
| Recover delivery after a service interruption | [`src/collab/dispatch.rs`](../../src/collab/dispatch.rs) coordinates dispatch state through the [runtime boundary](#collaboration-runtime-boundary). The [delivery contract](collaboration.md#delivery-and-recovery) defines what can be retried or reconciled. | [Dispatch and isolated recovery checks](../operations/building.md#focused-checks) |
| Task intake (a new To do) | [`src/tasks.rs`](../../src/tasks.rs) owns creation over the task Store. The CLI path is [`src/cli/tasks.rs`](../../src/cli/tasks.rs) (`task add`); the desktop path is `create_task` in [`app/src/room_creation.rs`](../../app/src/room_creation.rs), which calls the same API in-process. | [Desktop browser and command checks](../operations/building.md#focused-checks), app tests |
| Bind a task directory, or change its kind | [`src/tasks.rs`](../../src/tasks.rs) owns the binding; [`app/src/task_directory.rs`](../../app/src/task_directory.rs) owns the desktop picker, Git worktrees, and the managed/worktree/checkout/folder kind. The CLI path is `task bind`. | App tests and [desktop checks](../operations/building.md#focused-checks) |
| Progress actions (delivered, reopened) | [`src/collab/progress.rs`](../../src/collab/progress.rs) owns the projection; the desktop writes a shared record through the CLI per [task progress records](../reference/cli.md#task-progress-records). | `make check` (projection tests) and the CLI round trip in the desktop checks |
| Attention markers (a blocked panel) | [`src/collab/dispatch.rs`](../../src/collab/dispatch.rs) and the runtime's `blocked_panels` in [`src/collab/runtime.rs`](../../src/collab/runtime.rs) own the wake; the desktop reads the same reports in [`app/src/dashboard.rs`](../../app/src/dashboard.rs). | [Dispatch checks](../operations/building.md#focused-checks) |
| A Bot's model | `Role::model_args` in [`src/collab.rs`](../../src/collab.rs) is the one owner of the agent-type-to-flag mapping; `--model` is a Role field ([CLI contract](../reference/cli.md#room-lifecycle)), and the desktop's role setup passes it through. | `make check` and `make app-test` |
| Add an Agent type | The launch conventions in [`src/collab/runtime.rs`](../../src/collab/runtime.rs) and the model mapping in [`src/collab.rs`](../../src/collab.rs); document its readiness expectations in the [Agent integration guide](../reference/agent-integration.md). | `make check`; a real-Agent readiness probe recorded in [evaluations](../evaluations.md#hand-run-evidence) |
| Add a Tauri command | Register it in the `generate_handler!` list in [`app/src/lib.rs`](../../app/src/lib.rs). [`app/ui/transport.js`](../../app/ui/transport.js) is the only UI module that may reference the Tauri global; [`scripts/desktop-chat.mjs`](../../scripts/desktop-chat.mjs) mocks the command for browser checks. | `cargo test --locked --manifest-path app/Cargo.toml` and `make check-browser` |
| Add a CLI flag the desktop exposes | Add it to the owning command's option list under `src/cli/` ([CLI contract](../reference/cli.md)), then build it in the desktop caller in [`app/src/commands.rs`](../../app/src/commands.rs) or the command's own module. | The command's CLI test in `make test` plus `make app-test` |

## Collaboration runtime boundary

`herdr-core` (`hc`) is compiled into Tearoom and runs as a separate background
process for Agent terminals, prompt delivery, parent-child execution, and
lifecycle events. It has no native Tearoom board or role-routing policy. An
integration outside the kernel defines reusable roles (command, working directory, and role
instructions), configures collaborators for a Room, and binds each
Room's role instance to its own hc panel. All those roles share the Room's one
record stream; reusing a role definition in another Room creates a separate
panel instance. An explicit recipient routes through hc to that Room-scoped panel. Different
Rooms can coordinate through a shared ancestor Room; build and review use
separate Agent instances and roles in the same Room.

The `tearoom hc` command exposes the embedded runtime CLI. The integration also
exposes configured collaborators and reconciles Room records with hc
snapshots/events after interruption. `tearoom hc update` is disabled so the
embedded runtime cannot replace the Tearoom executable; updates arrive through
Tearoom releases. The
collaborator roster is discovery and routing data, not admission; it does not
affect who can read or write a local Room. Role instructions are an initial message, not a native system prompt. Panel-failure handling and reliable
recovery are not existing hc guarantees. The delivery contract is in
[collaboration.md](collaboration.md); configuration is in the
[Agent integration guide](../reference/agent-integration.md).
The integration may depend on `core` and the Store; neither may depend on it.

## Clean-break dependency checks

1. `core` has no import path to persistence or CLI.
2. The current Store has one format and no parallel old/new reader or writer.
3. No Store operation validates identity or admits anyone.
4. The hc client (`hc.rs`) is one JSON-RPC vocabulary with no authorization
   paths and no Room semantics.
5. CLI, scripts, tests, and docs use only the command and record vocabulary
   above.
6. The hc integration stays outside the kernel and does not add
   recipient, membership, or process-state fields to core Records.

Automated checks cover only part of these boundaries; review dependencies and
repository searches when a change could cross them.
Rollback is a Git rollback to a matched revision and data snapshot; adding a
deprecated dependency or compatibility layer is not an allowed recovery.

## Related

- [persistence.md](persistence.md)
- [status.md](status.md)
- [../domain/concepts.md](../domain/concepts.md)
