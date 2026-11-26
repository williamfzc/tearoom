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

**When** a person has a new goal, **they can** open New chat from the current
project, write the first message, and start with one role or choose several
participants. A direct chat can grow into a group in the same Room as the
work changes.

**Accept when:**

- On the first visit, a person can choose an available Agent and save its
  role in the project from the draft. On later visits the project's saved
  roles are available by name and purpose. One selected role is the visible default
  recipient; with several participants the person explicitly chooses who
  receives the first assignment. Choosing a participant alone starts no work.
- The first send saves the goal and opens the Room under the selected project,
  then wakes the addressed roles. Starting with no roles prompts for a choice
  or first-time setup. A blank or canceled draft creates no Room. A refusal
  keeps the draft, and a saved assignment with a delivery problem remains
  visible in the Room. Retrying an uncertain first send preserves one Room and
  one opening record.
- With a builder and reviewer both selected, directing the goal to the
  builder leaves the reviewer waiting until addressed. Starting with only the
  builder also works. When review is needed, the person adds a reviewer in
  the same Room. Adding the reviewer preserves the conversation and starts no
  work on its own. Once addressed, the reviewer can read the existing records
  and start without a human relay.
- Removing one of several participants leaves the remaining roles and records
  in place. Removing the final role is refused.
- A new Room can reuse the same role definition with its own Agent
  conversation. Reopening the original Room keeps the original shared
  history. From the shared conversation a person can open the role's live
  panel and return to the same place in the conversation.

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

