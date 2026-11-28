---
type: decision
title: Open questions
description: Runtime design questions left open after adopting shared Room conversation and hc-based collaboration, with dated decisions and their reopening conditions.
tags: [domain, decision, open]
timestamp: 2026-11-28
---

# Open questions

Each question needs usage evidence rather than a speculative abstraction.

## Task-first v1 decisions (2026-11-28)

Choices that shipped with the task list, each with what it refused and when
to reopen it:

- **No model catalog or validation.** A Role's `model` is an optional trimmed
  string on the definition; the launch maps it to the Agent CLI's own flag.
  Reopen when a person needs a fetched list of a provider's models.
- **No usage or quota display.** No installed Agent CLI exposes usage in any
  observable signal, so there is nothing to show. Reopen when a report
  carries one.
- **No version field for the service protocol.** Both sides ship in one
  binary; a service that predates task binding gets the
  `tearoom service stop` remediation, and an ignored test pins that pairing.
  Reopen when the service can outlive a release by more than one stop.
- **The desktop does not read the service's pinned hc session.** Each side
  resolves hc from its own process environment, and a mismatch leaves every
  Bot "Not running" in the desktop
  ([collaboration.md](../architecture/collaboration.md#local-collaboration-service)).
  Reopen on a second report of a silent desktop.
- **No pre-trust for freshly created task directories, and no "Needs you"
  for a panel that reports nothing.** A trust prompt in a directory created
  seconds earlier stopped Claude Code, and the desktop cannot derive an
  attention state from silence. Reopen when a CLI reports a trust or
  sign-in condition, or when a hook channel exists.
- **The progress projection stays in `src/collab/progress.rs`.** One owner
  serves `room show`, `task list`, and the desktop. Reopen when a second
  projection consumer appears outside collaboration.
- **`--task-list` scopes by changing the process directory.** The CLI is a
  single-use process, so the cwd change is the whole scope
  (`src/cli/tasks.rs`). Reopen if an in-process caller appears.

## Retention

The record streams grow forever. Compaction, snapshots, and export require a
rule that preserves replay and audit semantics without introducing editable
history. Measure real workspace growth before designing anything.

## Serving beyond one machine

The shipped profile is one workspace on one machine. If a multi-host or
remote need returns, it must reuse the same `core.Store` contract and the
same room tree — the v1 hosted control plane, credentials, and owner tokens
were removed on 2026-11-07 and must not return in that shape. Reopen only
with a concrete deployment whose trust model the signature-label design can
honestly carry.

## Room organization

The CLI can move a Room without changing its name or history, and delete a
leaf Room under `--confirm`, refusing children and unresolved deliveries (see
the [CLI reference](../reference/cli.md#room-lifecycle)). Moving is not part of
the main journey, and its place in a simpler command surface needs a real
reorganization case. Renaming settled on 2026-11-14 as label editing: a
Room's id (its birth directory name) is immutable while its name and
description are edited through `room update`. Whether reads such as `tree`,
`collab deliveries`, and record output should resolve ids to current names
for display or print ids verbatim stays open until real renamed-Room use
says which reads better.

## Presentation of multiple roots

A workspace may hold several independent roots. The CLI prints a forest; how
a human or Agent should navigate many concurrent roots is a reading-order
question, not a data-model one.

## Room board and collaborator discovery

Room-role configuration and commands exist; see the
[CLI reference](../reference/cli.md). How reliably availability is reported
across real Agent runtimes remains to be validated.

## Long-lived Roles

Working proposal from the desktop review on 2026-11-28. Present a
[Role](concepts.md#role) as a long-lived collaborator a person can address by
name. Its standing instructions describe what it does across tasks. A Room
message supplies the request for this task, and each Room has its own
[conversation for that Role](../architecture/collaboration.md#conversation-continuity-and-replacement).

In the task UI, show the Role name and responsibility when choosing whom to
assign. In execution details, show the Agent runtime (for example, Pi or
Codex CLI), the provider or gateway handling model calls when known, and the
requested model or runtime default. Treat Bot as another name for Role while
testing this wording. Changing the execution configuration should preserve
the Role's address and Room history. The UI should make clear whether the next
assignment continues an existing conversation or starts a fresh one.

Explore using the existing [Role home](../product.md#conversation-and-runtime-policy)
for reusable instructions, checklists, and memory files. The
[task directory](../product.md#task-directory) remains the location for work
on a particular task, and its Room records the handoff, evidence, and outcome.
How the Role loads or updates its memory across projects remains open.

Test the proposal with two differently instructed Roles using the same
runtime, then with one Role switching runtimes between tasks. Check whether
people can tell whom they are assigning and what context will carry forward.

## Seeing a shared Room conversation

Role terminals in the same Room occupy separate Herdr tabs. They use one
shared record history, but the interface does not present that conversation
alongside their work; a reader must use the CLI to see it. Determine from real
use whether a shared conversation view or a different panel layout makes the
collaboration clear, without treating role terminals as separate Rooms.

## Broadcast and addressed delivery

The targeting contract is in the [CLI reference](../reference/cli.md).
Validate broadcast and the resulting delivery behavior with real Agents
before claiming the group conversation journey is proven.

## Delivery recovery

The reconciliation boundary is in
[collaboration.md](../architecture/collaboration.md). Validate the durable
store, agent-specific readiness, and ambiguous spawn or send outcomes with
interruption tests. hc does not guarantee task completion or recovery.

## Wake and delivery scanning

The kernel has no notification surface: observation is a plain read, and the
dispatcher scans Room records from its durable boundary as specified in
[collaboration.md](../architecture/collaboration.md). Whether that scan and
the hc event stream together cover every interruption case remains open until
exercised.
