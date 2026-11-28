---
type: product
title: Product definition
description: Authoritative definition of Tearoom's room conversation, record stream, and completion standard.
tags: [product, scope, authority]
timestamp: 2026-11-07
---

# Product definition

This document is the only authority for product scope. The implementation gap
is in [status.md](architecture/status.md), executable proof in
[evaluations.md](evaluations.md), machine-facing behavior under
[reference/](reference/index.md), and dated decisions in [log.md](log.md).
Historical behavior does not redefine this document.

## One sentence

**Tearoom is a long-lived collaborative workspace where people and Agents
write, continue, and deliver work inside Rooms; Rooms form a single-parent
tree, and whoever reads a Room can pick up the work — across Agents, tools,
and process restarts.**

## The kernel: two concepts

| Concept | Sole responsibility |
|---|---|
| **Room** | One span of context. It has a parent (or none) and carries one ordered record stream. |
| **Record** | One entry in that stream: sequence number, time, signature, content. Append-only; never edited. |

Two orthogonal axes: Room scopes the conversation, Record carries its
content. A task, handoff, verdict, approval, or status remains content or a
convention over records — never a kernel field. The Room is the shared
conversation: readers of a Room see its same ordered history.

Role is the collaboration entity above the kernel: a reusable launch
definition and Room assignment, not a Room or Record field. Earlier naming
and retired interfaces are recorded in [log.md](log.md).

## Who it is for

The primary user is a person coordinating work that Agents split, advance, and
verify. The goal is to reduce manual handoffs while keeping it easy for the
person to set direction, review progress, make decisions, and intervene.

## Everyday use

The task list is the work queue. Each task opens its group discussion in the
same Room. Ready local coding agents (`Claude Code`, `Codex`, `Pi`) are
probed on startup and bootstrapped once as reusable Roles with their configured
models, so desktop users can type a task and dispatch it immediately without
filling out setup dialogs first. Discussion, planning, and other work can still
start without a repository; messages in an unstaffed Room (or tasks created
without selected Agents) remain shared notes, and the first addressed
assignment starts Agent work.

Reusable roles are configured in **Agents & prompts**. A Bot has its own home
directory for instructions, local notes, and tool configuration, and users can
customize any Role's instructions or override its model in place or add
specialized Roles. The task can acquire a separate execution directory as its
work takes shape.

Reopening the same Room shows the goal, discussion, execution context, and
results. A directory binding is task context, not a new product entity. The
directory rules are defined in [Task directory](#task-directory).

The product should make this path understandable without requiring users to
learn delivery recovery, storage details, or every available tree operation.
A shipped operation is not automatically a required part of the main journey.

### Task directory

The execution directory belongs to the task Room. From **Bind directory** in
the task header, choose a folder, use a Tearoom-managed task directory, or pick
a recent repository. Recents come from directories the person chose before.
For a Git repository, the picker distinguishes the primary checkout from
existing worktrees and offers to create a new worktree. With no binding, the
first execution that needs a directory allocates a durable, Tearoom-managed
directory for this task.

Changing the binding does not move existing files or rewrite Room history. An
active Agent keeps its original directory. Future runs use the selected
binding. A missing directory is surfaced for repair before a new run starts,
with no silent fallback.

### Desktop task workspace

This section describes the design target. The [app reference](reference/app.md)
describes the current desktop interface.

The app opens to the task list and a centered **New task** composer whenever no
Room is selected (`+ New task` or `⌘N` returns to it at any time). Pick an
optional execution directory or worktree, write the prompt (the first line
becomes the Room title), toggle one or more ready Agents (remembering your last
selection, defaulting to one configured Agent on first run, or leaving none
selected for an unstaffed shared note), and press `Enter` to create the Room,
apply the directory binding, add the Roles, and send the assignment in one
step. Selecting an existing To do from the rail still opens its group,
including notes from CLI intake. **Add participants** in an open group brings in
or adjusts reusable Bots; the person can start with one and invite others as
needed. The Room header shows **Bind directory** or the current binding.
Selecting the binding opens the controls to open or change the
[task directory](#task-directory).
The right pane is an optional live terminal for a Bot in that Room. It starts
closed. Open it from the Bot's avatar, switch between participants' terminals,
or close it to give the conversation more space. Each terminal shows its
actual directory and branch when available.

The design shows [opening a CLI-created To do](domain/task-intake.png),
[choosing a directory from the group](domain/task-directory.png), and
[working in a bound worktree with a Bot terminal open](domain/task-workspace.png).
[S10](domain/user-stories.md#s10-reuse-role-definitions-across-rooms) defines
the acceptance criteria.

The task list and group chat show the same Room. Group the list by recorded
progress: **To do** before the first addressed assignment, **In progress**
after it, and **Delivered** once a person or designated reviewer records
explicit acceptance with evidence. An explicit reopening brings the task
back to **In progress**. Delivery and reopening are shared Room records with
a readable reason and an explicit outcome in their content. The CLI and task
list read the same history. **Needs you** is a separate indicator for a pending
human decision or intervention. It leads to the Room message or Bot terminal
that needs a response. A Bot ending its turn only updates its own activity.

Keep the conversation visually primary. Each Bot has a compact activity
indicator. Show an observed action such as running tests or a specific reason
such as needing a reply when available, with a brief lifecycle label as the
fallback. Working avatars pulse gently. Requests for attention and
reduced-motion indicators stay still. The live terminal carries the detailed
output and provides the place to intervene.

## Concept budget

The product has three entities: Room, Record, and Role. A new need extends one
of them, or is a view over them; it does not add a fourth entity. A new noun is
a product decision that must say what it replaces or why the existing three
cannot carry it. Launch details and integration state are fields, not peers.

## Invariants

- **Single-parent forward tree.** Each Room records its own parent. A parent's
  child list is derived by reading, never cached. Cycles are refused. Rooms are
  peers; a root is just the Room without a parent.
- **One stream per Room.** Records receive dense increasing sequence numbers
  per Room, assigned by the Store under one serialization boundary. Streams of
  different Rooms are independent.
- **Append only.** Accepted records are never edited in place.
- **No cross-Room writes.** A participant writes only to the Room it is working
  in. Nothing writes into two Rooms at once.
- **Signature is a label.** The author field is an unverified string. Nothing
  checks it, blocks on it, or requires joining to use it.
- **Caller-owned read boundaries.** Reading is repeatable; the caller supplies
  its boundary. The Room store keeps no reader cursor, unread marker, or
  acknowledgement; the delivery runtime tracks its own progress separately.
- **Idempotent retries.** A caller may attach an idempotency key so an
  uncertain retry returns the original record instead of a duplicate.
- **Durable by default.** Shared Room history lives in the workspace and does
  not depend on any session, process, or tool transcript. An Agent's own
  conversation and context remain with its tool. The history stays in the Room's
  Store when execution uses a different directory.
- **One conversation per Room.** Every collaborator role configured for a Room
  reads and writes the same ordered record stream; roles do not get private
  streams within that Room.
- **Execution context is attached to the Room.** The optional directory and
  rebinding rules are defined in [Task directory](#task-directory). It is a
  view and runtime input, not a fourth entity.

## Conversation and runtime policy

These rules shape conversation and dispatch. Roles and role instances belong to
the collaboration runtime; they do not add kernel concepts or an authorization
boundary:

- A new To do Room may be unstaffed. Its roster must contain at least one role
  before the first addressed assignment. Once collaboration has started, its
  roster can change as work progresses but must retain at least one role. Each
  role has a reusable definition with its command, Bot home, instructions,
  and optional model.
  Each Room gets a separate runtime instance bound to an hc panel. Task runs
  resolve their working directory through the [task directory](#task-directory)
  rules. The [CLI reference](reference/cli.md#room-lifecycle) describes how the
  current command uses `--cwd`.
- A Room-role instance continues its existing Agent conversation across wakes;
  the first wake creates one when none exists. A busy instance queues addressed
  messages. A panel is a view and transport for that conversation, not proof of
  its continuity. Recovery and intentional replacement must not silently start
  a fresh conversation as though it continued the old one. The runtime contract
  and limitations are in [collaboration delivery](architecture/collaboration.md).
- Tearoom routes addressed messages, queues delivery, and manages role
  lifecycles. It does not decide how an Agent interprets work, manages or
  compresses its context, or reaches a verdict. On a wake, deliver the new
  Room messages directly; the Agent may read Room history when it needs to.
  Delivery is not proof that the Agent understood or completed the work.
- Local collaboration uses short-lived CLI commands and one background
  service per user for active workspaces. An addressed message written in the
  CLI or web view starts the service after its Room record is saved; reads and
  Room creation do not.
  Closing a command or optional view leaves work running. `service stop`
  attempts to end the service's managed Agent terminals. Its implementation
  and limits are in
  [collaboration delivery](architecture/collaboration.md#local-collaboration-service);
  [implementation status](architecture/status.md) records what has been
  verified.
- Each Room should open in its own named Herdr session. Roles assigned to that
  Room appear as tabs within the session, so viewing one Room does not mix its
  collaborators with other Rooms. Herdr is an optional view: Room history
  remains usable if it is unavailable. The intended mapping and current
  implementation state are in the
  [integration guide](reference/agent-integration.md#herdr-session-per-room).
- Room messages are shared by all configured roles. A message may be a
  broadcast or explicitly address one or more roles; addressing asks the runtime
  to route the message through hc and does not hide the record from other
  readers or grant access. Recipients live in the record's structured content,
  never in the kernel Record itself.
- The CLI exposes the collaborators configured for a Room so an Agent can
  inspect roles and decide whom to involve. This roster is coordination
  information, not admission: it neither authorizes reads/writes nor validates
  a record signature.
- Plain-text citations such as `room-name#seq` are not interpreted as delivery
  instructions; the CLI also supports an explicit reply reference.
- Closure writes a sentence; reopening writes a sentence. There is no status
  field and no state machine.
- When independent review is needed, the executor can check its own work but
  cannot provide that review; a different Agent instance records an
  evidence-based verdict in the same Room.
- When work spans Rooms, a shared ancestor Room can hold the decisions and
  handoffs needed by both branches. The Room tree remains the scope and history
  boundary; the [cross-Room story](domain/user-stories.md#s9-separate-rooms-coordinate-through-their-common-parent)
  tests this arrangement.
- A handoff should make progress, blockers, and the next step clear.
- Which wake happens, and how, is decided by the collaboration runtime: direct
  delivery routes an explicit recipient to that role's
  Room-scoped panel. [Agent setup](reference/agent-integration.md#startup-and-observed-readiness)
  covers readiness checks before relying on unattended wakes.
- A Room can explicitly designate a coordinator from its roster. Automatic
  coordination starts after the person sends the first addressed assignment.
  After that, the runtime can wake that role through an ordinary addressed
  record when work goes quiet or a role needs attention. See
  [S12](domain/user-stories.md#s12-a-quiet-room-is-adjudicated-once-per-stop)
  for acceptance and [implementation status](architecture/status.md) for
  the remaining gap.

## Command surface

The CLI must support configuring and discovering collaborators, creating a
Room, sending and reading messages, and seeing the Room structure. CLI intake
lets an external tool add a To do from a title and optional shared note without
a Bot or repository. It returns the stable Room ID and leaves the task ready to
open in the desktop list. Work starts with the first addressed assignment.

The local desktop app is a view over the same Store and message rules. It
can set up Bot homes and role definitions, create a task with or without roles,
bind or inspect a Room's execution directory, adjust a Room's participants and
coordinator, navigate Rooms, read history, append messages, remove a leaf
Room, and open a role's live panel. Its Room and Role mutations and sends use
the CLI's commands. A local directory or repository may be execution context,
but opening one is not required to create a Room. It adds no entity, identity,
or remote-serving boundary. The
[CLI reference](reference/cli.md) documents what ships, including lower-frequency
operations; inclusion there does not make an operation essential to the main
journey.

For the [task workspace](#desktop-task-workspace), `room show` exposes the
derived progress. The CLI writes acceptance and reopening through `send`
using structured record content. Agents still use the existing commands for
Room creation, addressed assignments, and terminal inspection.

## What it refuses

- No permission-based membership, admission, credentials, or join ceremony.
  Room collaborator roles are a coordination roster only; anyone within the
  workspace trust domain may read and write without being added to it.
- No per-record visibility filtering. Addressed messages do not make Room
  records private.
- No multi-parent Rooms, merges, sibling links, leaf cross-links, a global
  kernel index, or a child-list cache. The desktop task list is a second
  local Store — a task catalog holding Rooms under the same Room and Record
  model — at `$XDG_STATE_HOME/tearoom/tasks`; its file layout is in the
  [storage layout](reference/storage-layout.md#task-list-store). It does not
  change this storage boundary.
- No status, closure, or handoff fields; no state machine.
- No hosted control plane, owner tokens, or per-Actor bearer credentials.
  Serving beyond one trusted machine is a future need and would reuse the
  same Store contract.
- No workflow engine, scheduler, or launcher in the Tearoom kernel; no hidden
  compatibility model beside Room and Record. Collaboration routing sits
  outside the kernel and starts from the record history itself.

## Persistence direction

Room history lives in a local workspace and can outlive an Agent session.
The file layout and its portability limits are in
[architecture/persistence.md](architecture/persistence.md).

## Completion standard

The product is proven only when these three journeys hold with real Agents:

1. **Solo delivery.** One Agent completes a task end to end with zero human
   intervention, reading only its Room.
2. **Build and review.** Separate Agent instances use builder and reviewer
   roles in the same Room; the reviewer evaluates the shared record history
   and returns pass or fail with evidence. The executor cannot certify its own
   work.
3. **Resume across a day.** A new process, optionally a new tool, reads only
   the Rooms and answers: what is the goal, what did the previous worker do,
   does it meet acceptance, and what is next.

Delivery additionally requires addressed Room messages to reach the intended
role through the `hc`-based runtime without a human relay. Reliable recovery
and panel-failure behavior remain to be designed and proven. User stories and
proof status belong in
[domain/user-stories.md](domain/user-stories.md) and
[evaluations.md](evaluations.md), respectively.

## Clean-break policy

No release carries command aliases, dual schemas, a compatibility layer, or a
second path beside the single tree model. Retired formats are refused, not
migrated: an old workspace is converted once by an operator with the release
that still reads it, and the old layout is never read again. Rollback uses a
matched release and a data backup rather than an in-product compatibility
mode.
