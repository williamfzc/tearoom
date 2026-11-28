---
type: architecture
title: Room collaboration delivery
description: Proposed local role configuration, hc panel routing, and recoverable handoff contract.
tags: [architecture, collaboration, hc, delivery]
timestamp: 2026-11-28
---

# Room collaboration delivery

This is the local integration for the product and
[user journeys](../domain/user-stories.md). One unattended builder–reviewer
workflow has been exercised; wider acceptance remains open.
The [implementation status](status.md) records what ships. The kernel owns
Room history; this integration owns configuration, delivery and recovery.
The [product boundary](../product.md#conversation-and-runtime-policy) leaves
Agent context management and work decisions to the Agent and its tool.

## Roles and Room panels

The adapter defines a reusable role with a stable name, description,
agent command, and role instructions. The
[task-directory rules](../product.md#task-directory) govern new processes for
task list Rooms. Existing project Rooms use the Role's working-directory
setting. Role instructions are an
initial message, not a guaranteed system prompt. Credentials
remain with the agent environment; Room messages and role descriptions do not
store secrets.

The current collaboration setup selects at least one role when configuring a
Room roster. The [product policy](../product.md#conversation-and-runtime-policy)
also allows an unstaffed To do to exist before assignment. The roster is
discoverable through the CLI and controls routing, while Room reads and writes
use the Store's trust boundary.
One Room-role binding identifies one logical panel and at most one active hc
terminal at a time. Different Rooms using the same definition have separate
terminals and conversations. A panel may be created on demand; replacing a
terminal does not itself replace or resume the Agent conversation. A CLI view should
show the role name, description, agent type and observed availability, including
unknown or blocked; it must not claim that an absent or unready panel is ready.
Configuration and commands are documented in the
[Agent integration guide](../reference/agent-integration.md).

One projection serves every reader of an hc terminal's status — the
dispatcher's delivery decisions and the desktop's panel views alike:
`tearoom::collab::terminal_report` in `src/collab.rs`. It reads the
documented wire shape (`status.state`, or the same report as a bare string,
plus `msg`, `kind`, `progress`, and hc's `reported` marker), and a
bare-string status classifies in the runtime like a full object. Whether a
remote refusal means "terminal does not exist" is owned by the single
`HcError::is_not_found` check in `src/hc.rs`, not by per-caller string
matching.

### Conversation continuity and replacement

The [product policy](../product.md#conversation-and-runtime-policy) requires
one continuing Agent conversation for each Room-role instance. On its first
wake, start a conversation; later addressed messages go to that conversation,
queued while it is busy. A persistent panel alone is insufficient if the
program inside it starts a fresh conversation on each turn. Role definitions
remain reusable across Rooms, but their conversation histories are separate.
The current implementation starts a new conversation with each new panel;
Tearoom does not bind or resume an Agent session identity.

The product requires recovery of the existing conversation when supported,
and visible reconciliation when its state is uncertain. The current adapter
cannot resume an identified Agent conversation. If a previously used panel is
missing, delivery becomes uncertain instead of silently starting a new one.
An intentional fresh conversation is
an explicit replacement of the Room-role instance, with the prior outcome and
any pending delivery reconciled first. Room records remain the durable shared
history for rebuilding context; conversation and panel identifiers are runtime
integration state, not new product entities or Record fields.

`tearoom collab restart --room <room> --role <role>` is that explicit
replacement: it stops the live panel and starts the configured command again.
It refuses while the panel is working and refuses, without `--confirm`, while
a submitted or uncertain delivery still awaits reconciliation. A replacement
is a new conversation: Tearoom stores no conversation identifier and does not
resume one on the Agent's behalf, because the Agents name continuation
differently and a "most recent" choice can reach another role's conversation.
A restarted Agent can consult Room records; its context remains its own
responsibility. A newly started Agent may report `idle` before its own setup is
finished; the resulting delivery is uncertain and must be inspected rather
than assumed delivered. See
[implementation status](status.md#open-work).

## Message and addressing

All messages remain visible in the Room's single append-only stream. The CLI
stores target role names in structured message content; the Record contract
does not gain recipient fields. The [CLI reference](../reference/cli.md)
defines how explicit targets are selected and
validated. If an unknown role is found in a persisted record, the runtime
reports an undeliverable target without changing the record or routing to
another role.

Address a role only when its participation is needed and the message requests
action. Updates, acknowledgments, and completion reports stay in the shared
stream unless action is needed. The first wake in a conversation includes
this guidance and any configured role instructions.

Each wake includes the addressed record's sender, message, and reply
reference when present, with commands to read the Room and reply to that
record. The Agent can read the shared history and Room card as needed,
including after an explicit restart. Builder and reviewer work in the same
Room in separate Agent instances. A shared ancestor Room can carry
coordination across branches.

## Silence mediation

Mediation is off by default. A Room mediates quiet stops and reported terminal
blockages only when a roster role is explicitly designated with
`room roles --mediator <role>` and a person has sent at least one addressed
assignment to a Room role. Clearing the setting with `--mediator ""` disables
mediation again. See the [CLI reference](../reference/cli.md#room-lifecycle)
for the available flags and [S12](../domain/user-stories.md#s12-a-quiet-room-is-adjudicated-once-per-stop)
for acceptance criteria.
The mediator is an ordinary Role with its own command and instructions.

The dispatcher considers a quiet stop once every delivery is terminal and no
roster panel is observed working or blocked. It appends a silence wake only
if the Room still ends at the last scanned record. If another record arrives
first, the next pass evaluates the updated Room. The runtime signs the wake
`tearoom` and addresses it to the mediator, asking it to close the Room,
direct the next step, or record a blocker. The wake routes through hc like any
addressed message, appears in `collab deliveries`, and completes on the
mediator's turn or reply.

A live roster panel that reports `blocked` or `error` can wake the mediator
while a delivery is in flight or with no delivery at all. The runtime appends
one addressed record per observed blockage. The wake names the Room, role,
and terminal, includes the reported blockage type or state, and references
the panel's submitted task when available. The mediator follows the
[terminal inspection commands](../reference/agent-integration.md#startup-and-observed-readiness)
to help within its authority or record the human input required. A subsequent
blockage after the panel resumes can trigger another wake. The blocked role's deliveries
keep their original states. A blocked mediator cannot wake itself, and an
attention wake does not count as a silence wake.

One stop is mediated once. If the Room falls quiet again after a wake, it has
ended normally and the runtime does nothing; a new stop requires a record
authored by someone other than the runtime and the recipient of the previous
wake. This remains true if the roster or mediator selection changes. The
dispatch state records the last wake's sequence, so each pass reads from that
wake onward. The wake's idempotency key makes a crashed append
retry-safe. Consequences of the immediate, timeout-free detection: in a
designated, person-started mediated Room, every broadcast is followed by one
adjudication once the ledger settles; a service start mediates each historically
quiet person-started mediated Room once; and a mediator that answers without
involving anyone ends the Room until a third party writes again. Rooms without a
designated mediator or before their first person assignment stay quiet. An
`unknown` delivery awaiting recovery or a stuck `pending` delivery prevents a
silence wake.
The guard trusts record signatures, which are unverified labels like every
other signature in the product.

## Delivery and recovery

A local integration process observes Room appends and uses hc to start a role
terminal or deliver a prompt to it. hc events report terminal facts, not Room
appends. hc events are hints: on startup and reconnect the integration
scans Room records from its durable boundary, because no event stream
provides replay. The integration stores its delivery progress
outside the Room stream and kernel, keyed by workspace, Room, record sequence,
and target role. It persists delivery intents before moving its scan boundary;
each intent then tracks its own outcome. Re-scanning must not create a second
delivery for that key.
Room-role dispatch is serialized, with later messages pending while that role
is busy. Each service pump pass holds the workspace dispatch lock, as do
manual recovery operations. If the lock is busy, a pump pass skips the scan
and tries again on its next iteration. Other lock errors remain failures.
Manual operations may still report a busy dispatch lock and can be retried.

For each directed message, resolve the configured role and its panel. A first
missing panel is started with its configured command. Once ready, it receives
the same [wake format](#message-and-addressing) as an existing panel.
A busy panel leaves the message pending.

A task-list Room resolves its execution directory at launch, under the
[task-directory rules](../product.md#task-directory). When a bound directory
is missing, that one delivery stays `pending` carrying the launch error —
not a workspace-wide delay, and nothing is launched in another directory.
Each service pass retries the queue head, so rebinding the directory
resumes the work; no new message is needed. The user-facing contract is in
the [CLI reference](../reference/cli.md#task-list).
Never force input into a blocked or unready panel. hc readiness and reported
status vary by agent; a tool without reliable status cannot be assumed idle or
done. When readiness cannot be established, the delivery remains pending or is
escalated.

Agent-specific integration may translate reliable native lifecycle events
into hc's OSC 7501 protocol. Tearoom refuses optimistic input to a newly
launched panel with unknown readiness, including per-role opt-in. Startup can
still be in a dialog, and a Room reply can arrive while a turn is running.
Revisit support for an Agent when its integration can show safe startup and
repeated turns through hc without reading screen text to infer state. See the
[Agent setup guide](../reference/agent-integration.md#startup-and-observed-readiness).

hc 0.1.18 accepts an atomic `--if idle` guard but has no `--if done`. For a
panel reporting `done`, the current adapter rechecks its status and then sends
without `--force`; the check and send are not atomic. A concurrent actor could
start work in that gap. A blocked panel is still refused by hc. This remains
an open reliability limit, not an exactly-once or exclusive-use guarantee.

The runtime distinguishes pending, submission in progress, submitted, and
uncertain delivery. A finished turn can complete a submitted delivery. A
reply can complete a pending, submitted, or uncertain delivery when it is
written in the same Room, signed by the target role, and references the exact
addressed record. The first dispatch pass with these reply rules also checks
already-scanned replies for outstanding deliveries. A matching reply releases
later deliveries for that role in queue order. Signatures and reply
references are unverified. Inspect the Room and panel evidence when deciding
whether the Agent finished the claimed work.

On interruption, refresh hc's terminal snapshot and inspect the Room before
deciding what to do. hc event sequence numbers restart and missed events yield
a snapshot, not a complete replay. A spawn or send timeout can mean the action
already happened: reconcile the panel and Room first. If delivery or an
external effect remains ambiguous, expose it for resolution instead of
blindly starting another Agent or repeating the action. Exactly-once execution
is not promised.

## Local collaboration service

The service runs one background collaboration process for the local
user and registers by Store root. A task list registration requires a version
of the service that supports task directory binding. A running service that
predates it answers the `register-task` request with
`unknown service request` — the constant `UNKNOWN_REQUEST` in
`src/cli/service_actions.rs` is the producer, and the CLI's registration
client matches that exact text — after which the command fails with a
remediation naming `tearoom service stop`. The ignored service case
`an_old_service_refusing_task_registration_names_the_remediation`
(`tests/service.rs`) pins that pairing. The service starts on
demand: an
addressed CLI send — including one issued by the desktop app, which sends
through the CLI — starts it only after the Room record has been
saved, and `collab run` remains a short-lived way to register the current
workspace and ensure the service is running. If an addressed send cannot
activate the service, it reports that the record is already saved. `read` and
`room init` do not start the service. The CLI exits after the request; closing
it or Herdr does not stop ongoing collaboration.

The first activation chooses the hc socket for this per-user service. Further
workspace activations must use that same hc socket; a different session is
rejected with instructions to stop the service before switching. The service
does not change its hc session to match each later CLI command.
The service process also keeps the environment established when its hc
terminal starts. A later CLI's `PATH` or Agent credentials do not automatically
refresh the running service, and no environment-refresh operation is defined.

The service protocol is one Unix socket under the service state directory —
`XDG_STATE_HOME`-derived by default, `TEAROOM_SERVICE_DIR` overrides it —
where each request and its response are one line of JSON shaped by the
`Request` struct in `src/cli/service.rs`. On the first activation, when the
socket is absent, a short-lived CLI starts the service itself: the same
executable running as a detached hc terminal named `tearoom-service`. The
desktop app never speaks this protocol; its invariant-bearing mutations run
the CLI process instead (see [layers.md](layers.md#outside-boundary)).

The service and the desktop each resolve the hc socket from their own
process environment, in the order `src/hc/socket.rs` implements: the
`HC_SOCKET` variable, then the `socket` setting in herdr-core's
`config.toml`, then the runtime or state directory chosen by `HC_SESSION`.
The asymmetry matters in practice: the service pins its session at first
registration and refuses activations from another session, while the desktop
re-resolves hc for every panel lookup. When the two environments disagree,
collaboration keeps running but the desktop sees no panels — every Bot reads
"Not running" there.

The per-Agent launch conventions: the runtime (`src/collab/runtime.rs`)
refuses a Codex launch without `--no-daemon`, a Pi role carries its
lifecycle extension through `--extension`
(see the [Agent setup guide](../reference/agent-integration.md#pi-lifecycle-status)),
and a Role's `--model` value is appended per the mapping in
the [CLI reference](../reference/cli.md#room-lifecycle).

Use `service status` to inspect the running service and registered workspaces.
`service stop` asks it to stop its Tearoom-managed Agent terminals across the
registered workspaces. It does not stop the shared hc service or unrelated
terminals. If cleanup fails, dispatch stays stopped and `service stop` must be
retried before another activation. After a successful stop, the persistent
registry lets a later activation recover registered workspaces. On service
startup, submitted deliveries become unknown and follow the
[delivery recovery rules](#delivery-and-recovery).

```mermaid
flowchart TD
    cli[Short-lived CLI] -->|ensures terminal through hc| service[Tearoom service terminal]
    cli -->|Room reads and writes| records[Workspace Room records]
    service --> workspaceA[Workspace A collaboration]
    service --> workspaceB[Workspace B collaboration]
    service <-->|terminal requests| hc[hc runtime session]
    workspaceA --> hc
    workspaceB --> hc
    hc --> agents[Workspace-scoped Agent terminals]
    herdr[Optional Herdr view] -.-> agents
```

The service owns Room routing and delivery policy. hc owns terminal execution;
Herdr remains an optional separate view. hc starts Tearoom as a named,
long-lived terminal, independently of the short-lived CLI. Agent terminals use
that service terminal as their hc parent. Workspaces, Rooms, Records, and Roles
retain their existing meanings. Service bookkeeping is not a new product
entity, a Room store, or an authorization boundary. The service is local to the
user and does not expose a remote hosting interface or grant access beyond the
operating-system permissions of that user.

### Lifecycle contract

- Only a successfully appended addressed record activates its workspace
  automatically, whether written through the CLI directly or through the
  desktop app's CLI send. Broadcasts,
  reads, workspace initialization, and optional views do not. `collab run` is
  also an explicit activation command.
- The service keeps a per-user registration file and checks each workspace's
  identity before dispatching. Its identity evidence combines filesystem
  device and inode values with the workspace marker's device, inode, and
  content hash. This helps distinguish a replaced workspace at the same path,
  but is not permanent proof of identity and cannot make filesystem checks
  atomic. If the recorded path is missing or identity changes, dispatch pauses
  rather than recreating or silently replacing the registration. The service
  does not scan unrelated directories. Room records and delivery state stay
  in the workspace.
- If a workspace moved, inspect and clean any Agent terminals from its old
  registration, then run `service forget <absolute-old-path> --confirm` and
  activate from the new path. `forget` only removes a stale or missing
  registration; it does not stop terminals. Stop is restricted to an
  identity-derived owner label. Older terminals labeled only by their path are
  reported for manual review and are never killed by the service.
- The service processes registered workspaces serially, sleeping 500
  milliseconds after each pass. One slow workspace can delay delivery and
  control requests for every other registered workspace. Control requests
  wait up to 10 seconds; `service stop` allows up to 300 seconds for cleanup.
  Each workspace's dispatch lock still serializes delivery against manual
  recovery operations.
- Closing a CLI or Herdr view leaves the service and Agent terminals running.
  A normal `service stop` attempts to end terminals carrying the recorded
  identity-derived owner label, records stopped panels, and reports cleanup failures. On
  success, hc ends the service terminal and its children; on cleanup failure,
  dispatch is disabled and the stop must be retried. It preserves Room history
  and does not stop independent hc terminals or another user's work. The
  workspace registry is retained for later activation.
- A service restart changes submitted deliveries to unknown before resuming
  dispatch. If no matching Room reply exists, inspect the Room and panel
  before resolving the delivery.
- The per-user state directory and Unix socket use user-only permissions. The
  service protocol is local to the user's account; it is not a remote hosting
  interface or a separate workspace authorization boundary.

### Process ownership and recovery limits

The service stops terminals by a recorded identity-derived owner label; it
does not stop the shared hc core. Agent terminals are also children of the
service terminal, so hc can close those children when that parent terminal
ends. The scripted cases and their results are recorded in
[evaluations](../evaluations.md) and remain ignored in the regular test suite
because they start an isolated hc service. Linux,
hc-server failure, real Agent processes, detached descendants, and the race
between identity checks and workspace replacement have not been verified. The
service starts on a later activation; there is no independent login-time
supervisor that restarts it after a crash. An incomplete normal stop leaves
dispatch disabled until cleanup is retried.

## First validation

Create a Room containing a builder and an independent reviewer backed by two
different agent tools. The builder writes progress and explicitly addresses the reviewer;
the reviewer reads that Room, records evidence and a verdict there, and asks
the builder to revise when needed. Verify roster discovery, per-Room panel
isolation, busy and unavailable targets, and no human relay. Include an agent
that does not report hc status and verify pending or escalation. Interrupt the
integration before and after submission and during a turn; show that pending
work is recovered or ambiguity is visible. Record actual runs in
[evaluations.md](../evaluations.md). Authentication and one-time trust prompts
must be resolved before unattended operation.
