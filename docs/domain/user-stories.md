---
type: domain
title: Collaboration journeys
description: User-facing journeys and acceptance criteria for Room collaboration and hc-backed Agent delivery.
tags: [user-stories, collaboration, acceptance]
timestamp: 2026-11-07
---

# Collaboration journeys

These stories define how people and Agents use Rooms together. The product
model lives in [product.md](../product.md); this document owns the story
triggers and observable acceptance criteria. Proof status and evidence live in
the [evaluation registry](../evaluations.md).

The current design places builder and reviewer roles in the same project
Room. This supersedes the earlier review boundary that required a separate
review Room; that requirement is withdrawn by the latest user decision.
Separate child Rooms can coordinate through their common parent Room.

## Shared context and continuity

### S1: One Agent completes one task

**When** a person writes a goal and acceptance conditions in a Room, **an
Agent can** read that Room, do the work, and leave progress and evidence there.

**Accept when:** the Agent completes the task with zero human relays and a
fresh reader of that Room can identify the goal, result, evidence, and next
step.

### S2: Builder and reviewer share a project Room

**When** a builder works in a project Room, **a reviewer can** join the same
Room's conversation, read the shared records, and write a pass or fail verdict
with evidence there. Builder and reviewer are distinct roles with independent
hc panels. The builder never certifies its own work.

**Accept when:** the reviewer needs no human summary, cites commands and
outputs available in the project Room, and the verdict is preserved in that
Room's history.

### S3: A new process resumes later

**When** the original process has ended and a day has passed, **a new Agent
can** read the relevant Rooms and continue, optionally using a different tool.

**Accept when:** from Room records alone it answers the goal, prior work,
whether acceptance is met, and the next step. A person reopening the Room can
find the latest handoff or decision request and reach its supporting record.

## Room conversation and routing

### S4: A message reaches its intended collaborator

**When** a Room message explicitly addresses a configured collaborator
whose Agent can report readiness,
**the collaboration runtime can** use hc to notify or start that Agent and
deliver new Room records.

**Accept when:** only the selected Agent receives the handoff without a human
relay, and it writes its result to the same Room. Text that merely mentions a
role does not wake it. If readiness cannot be established, the addressed
record remains visible and the delivery state explains why it is waiting.
See [delivery and recovery](../architecture/collaboration.md#delivery-and-recovery).

### S5: An Agent discovers who can help

**When** an Agent needs a reviewer or another skill, **it can** list the roles
configured in the Room and their descriptions, then choose whom to address.

**Accept when:** the selection can be made from the displayed information,
and a missing or unavailable role is reported clearly. This
listing helps route work; it does not grant or restrict permission to read or
write a Room.

### S6: A Room behaves like a group conversation

When someone writes a normal message, all collaborators can read it in the
shared Room history. Direct message delivery wakes only explicitly selected
recipients. A role name in message text is ordinary shared content.
The shipped syntax is in the [CLI reference](../reference/cli.md).

**Accept when:** broadcast visibility is preserved, only selected recipients
are woken by direct delivery, and ordinary discussion remains unaddressed.
[Silence mediation](#s12-a-quiet-room-is-adjudicated-once-per-stop) may
independently write an addressed wake.

### S7: Review and revision continue in one Room

**When** a builder asks for review, **the runtime can** start or notify a
reviewer through hc in the same project Room. The reviewer and builder share
the Room history and address one another by explicitly selecting recipients.
A failed verdict can explicitly address the builder to continue work in that
Room.

**Accept when:** the reviewer is independent, the evidence and verdict live in
the shared Room, and a requested revision can continue without a human moving
context between separate Rooms.

### S9: Separate Rooms coordinate through their common parent

**When** work is split across child Rooms, **the Agents can** coordinate by
writing shared decisions and handoffs in their common parent Room. Each child
Room keeps its own execution history; the parent carries the conversation
needed by the branches together.

**Accept when:** an Agent in either child can read the parent Room and its own
Room to understand shared decisions and continue, without writing directly
into a sibling Room.

## Reusable roles and Room setup

### S10: Reuse role definitions across Rooms

**When** a person wants to start or resume a task, **they can** find its Room
in the project task list, open the group conversation, and inspect a Bot's
live work without leaving that conversation. The layout and progress rules
are in the [desktop task workspace](../product.md#desktop-task-workspace).

**Accept when:**

- A person can save Bots in the project's Bots view before opening a chat.
  Each Bot's name and purpose are visible when choosing participants.
- Start creating a task from the project list. Choose one or more saved
  Bots before saving the Room. Canceling creates no Room. Selecting a task
  opens its conversation, and opening it starts no Agent work. Reopen a task
  and find its goal and acceptance conditions in the same Room history.
- An ordinary desktop message reaches the first Bot in the roster. Selecting
  an `@` mention directs the message to the selected Bot or Bots. Clearing
  the recipient lets the person leave a shared note.
- Adding a reviewer preserves the conversation and starts no work on its own.
  Once addressed, the reviewer can read the existing records and start
  without a human relay.
- Removing one of several participants leaves the remaining roles and records
  in place. Removing the final role is refused.
- A new Room can reuse the same role definition with its own Agent
  conversation. Reopening the original Room keeps its shared history.
- From the conversation, a person can tell which Bot is working and which
  needs a reply. A specific action is shown only when observed. The working
  animation stops when the Bot stops working, and the indicator remains
  understandable with reduced motion and on keyboard focus.
- Open Builder's live terminal from its avatar, switch to Reviewer's, and
  close the drawer. Each terminal belongs to the selected Bot in the open
  Room. Switching and closing preserve the draft and position in the chat.
  Opening or closing the drawer leaves Agent execution as it was.
- A first addressed assignment moves a task into progress. A Bot finishing
  its turn leaves the task in progress. A recorded acceptance moves the task
  to Delivered, where opening it shows the evidence in the same conversation.
  A reopening record returns it to In progress. When Reviewer is waiting for
  a human reply, the list shows Needs you alongside progress. Open the
  request from the list and find the original message in the same Room.

### S11: Choose a collaborator by role and agent type

**When** a role has to be configured or its availability investigated,
**a person or Agent can** inspect which Agent implementation it uses.

**Accept when:** the role's purpose is distinguishable from the concrete
Agent type that will run it, and a missing or unavailable implementation is
reported clearly rather than silently substituted. Role discovery and choosing
a collaborator are covered by [S5](#s5-an-agent-discovers-who-can-help).

## Delivery and recovery

### S8: Pending work survives runtime interruption

**When** the runtime or an Agent stops after a message is written, **a later
runtime can** find the pending handoff from durable state and continue delivery.

**Accept when:** a message is not silently lost; after interruption, the
runtime reconciles the Room record with observed delivery and execution before
retrying. It must not blindly repeat effects whose completion is uncertain,
and must show unresolved ambiguity to a person. This does not assume exactly
once execution of external side effects.

### S12: A quiet Room is adjudicated once per stop

**When** assigned work in a Room with an explicitly designated coordinator
goes quiet, **the runtime can** wake that role through an ordinary addressed
record in the Room stream.

**Accept when:** the wake reaches the mediator like any addressed message; the
mediator closes the Room, addresses the next step, or records a blocker; and a
Room that falls quiet again after a wake is treated as ended, waking nobody,
until a record from someone other than the runtime and the mediator begins a
new stop. A Room before its first addressed assignment, or a Room without a
designated coordinator, generates no automatic wake. The wake uses the
readiness and recovery behavior of
[S4](#s4-a-message-reaches-its-intended-collaborator).

If a role reports that its terminal needs attention, the same coordinator can
wake while work is in flight. The wake identifies the role and terminal so
the mediator can investigate, act within its authority, or request input.

## Current design boundaries

- A project Room can host several roles in one shared conversation. Each
  configured Room-role has an independent hc panel. A common parent Room can
  carry shared conversation across child Rooms.
- Room history is the durable shared context; hc provides Agent terminals,
  prompt delivery, and runtime observations. Delivery and recovery belong to
  the [integration](../architecture/collaboration.md).
- Reusable role definitions and Room role assignments support discovery and
  routing; they do not authenticate a signature or create a permission boundary.
- Normal messages are visible to roles in the Room, but only explicitly
  selected recipients are woken; a role name in text is not a routing
  instruction.
- Implementation status and remaining evidence are tracked in
  [implementation status](../architecture/status.md).

