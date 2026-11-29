---
type: reference
title: Agent integration guide
description: Configure Agent roles, hc panels, readiness, and safe handoffs in a Tearoom workspace.
tags: [reference, agents, integration, cli, hc]
timestamp: 2026-11-28
---

# Agent integration guide

This guide covers local Agent setup, terminal visibility, and recovery limits.
The binary carries a short setup path in `tearoom skill`. Command names, flags,
and behavior are owned by [cli.md](cli.md); validation evidence is in
[evaluations](../evaluations.md) and implementation gaps are in
[status](../architecture/status.md).

The everyday path is to define reusable roles, create a Room and select its
roles, give the Room a goal, then let the worker and reviewer use its shared
history. Roles can be assigned or changed later. Herdr shows the running
panels when available. Each role may use its own Agent CLI, configured with
the command and arguments supported by that CLI; model selection belongs in
the Role's `--model` value, which the launch maps to that CLI's own model
flag (see the [CLI contract](cli.md#room-lifecycle)). The setup below is an
example, not a required choice of Agents; it includes readiness and recovery
details for operators.

## Example: configure a Room and its roles

Run from the project directory. The first `role init` creates `.tearoom`; each
role is a reusable launch definition. A Room selects at least one definition
when created and can change its roster later while keeping at least one role.
This roster routes addressed messages and is not an access-control list.

```bash
(
set -eu
export PI_BIN="${PI_BIN:-pi}"
"$PI_BIN" --version

tearoom role init --name builder --description 'Implement the requested change' \
  --agent-type pi --command "$PI_BIN" \
  --instructions 'Implement the change and record evidence. Address @reviewer with --to when ready for review.'

(set -C; tearoom skill --pi-extension > .tearoom/pi-hc-status.ts)
export PI_HC_STATUS_EXTENSION="$PWD/.tearoom/pi-hc-status.ts"
test -r "$PI_HC_STATUS_EXTENSION"

tearoom role update --name builder --command "$PI_BIN" \
  --arg=--extension --arg="$PI_HC_STATUS_EXTENSION"

tearoom role init --name reviewer --description 'Review implementation evidence' \
  --agent-type pi --command "$PI_BIN" \
  --arg=--extension --arg="$PI_HC_STATUS_EXTENSION" \
  --instructions 'Review the implementation and its evidence. Record a verdict with concrete findings.'

tearoom room init --name project --role builder,reviewer
)
```

The example assumes Pi and a configured provider and model. The two roles use
separate Pi instances. The shell redirection refuses to overwrite an existing
extension file. Inspect and reuse a suitable file if one already exists.
The `PI_BIN` override selects the Pi executable. The version check confirms what it resolves to,
while provider and model availability still need local verification. Replace the
command and repeated `--arg` values with the local Agent CLI and its
configuration. Finish [readiness checks](#startup-and-observed-readiness) before
sending the Room's goal.
Role definitions and Room bindings are stored
in the project's `.tearoom` workspace metadata. Do not put tokens or passwords
in these records or in role instructions.

Role definitions can launch different Agent CLIs and can be reused across
Rooms. Each Room-role binding has its own hc panel. A roster routes addressed
messages; it does not grant access to Room history or writes. See the
[CLI contract](cli.md#room-lifecycle) for roster changes and definition updates.
Changes to a running process's executable, agent type, or
working directory take effect when a new process starts.

## Herdr session per Room

Each Room has its own named local Herdr session, with its role panels in tabs.
Run `tearoom room open --room <name>` from the workspace to open it. Room
creation prepares the session when Herdr is available; if that fails, Room
history remains usable and `tearoom room herdr ensure --room <name>` retries.
A role panel appears when an addressed message starts it; its displayed state
comes from Tearoom's built-in terminal runtime. Run runtime commands through
`tearoom hc`; `tearoom hc update` is disabled because it could replace Tearoom
itself. Update the embedded runtime with a new Tearoom release. Existing panels
in the former shared session are not closed.
The passthrough exposes upstream commands; Tearoom's collaboration behavior
and recovery guarantees cover its local Room panels, not every upstream remote
machine feature.

Herdr 0.9.5 also remembers a separate selected machine for its interface.
If it opens on a previously selected remote machine, select Local in the
Herdr sidebar to view the Room session. Tearoom does not change the user's
saved machine selection or disable machines.

If Herdr restarts and a pane becomes a shell, Tearoom marks the state unknown
and does not type into that pane. Inspect the pane and the panel name from
`tearoom collab deliveries`, then reconnect it with
`tearoom hc attach <panel>` in that pane, using the same runtime session as the
dispatcher. If a pane creation outcome
is uncertain, Tearoom refuses to create another automatically. Inspect the
workspace and the local `.tearoom/herdr.json` binding; no recovery command for
that ambiguous case is currently provided.
When the dispatcher or Herdr is unavailable, the last displayed status can be
stale. A visible status or successful attachment does not prove task completion.

## Conversation continuity and panel replacement

An interactive Agent keeps its conversation in its own process. While its panel
stays alive, every later wake is typed into that same conversation; the
dispatcher does not restart the Agent per record. The
[wake](../architecture/collaboration.md#message-and-addressing) includes the
addressed message and a command for reading the rest of the Room.

A previously used missing panel is reported as uncertain; an operator may
explicitly restart it. The new process starts a fresh Agent conversation. Tearoom does
not record or pass a session identifier, and it does not use a "continue the
most recent conversation" flag on the Agent's behalf: the Agents name
continuation differently, and with several roles sharing one working directory
the most recent conversation may belong to another role. A restarted role is
therefore a new instance that reconstructs its state from Room records.

`tearoom collab restart --room <room> --role <role>` replaces a panel on
purpose, for example after changing a role command. It refuses while the panel
is working and, without `--confirm`, while a submitted or uncertain delivery
still awaits inspection. After the restart, check the new panel: a terminal UI
can show a sign-in screen, first-run guide, or session list while hc reports
`idle`. In that state hc does not start a turn and Tearoom records the delivery
as uncertain. Finish or skip the setup, leave the panel at a chat prompt, then
retry the delivery as described under [startup and observed
readiness](#startup-and-observed-readiness). The
[delivery contract](../architecture/collaboration.md#conversation-continuity-and-replacement)
owns these rules.

## Message routing

Address a configured Room role with `--to`, then run the
dispatcher. Exact mention, message, and reply-reference behavior is in the
[CLI contract](cli.md#append-and-read):

```bash
tearoom send --room project --as builder \
  --to @reviewer --reply-to project#1 \
  --text 'Implementation is ready. Please review the diff and the recorded test output.'
```

Addressed records remain in the shared Room stream. An unaddressed record has
no direct delivery target and can rearm
[silence mediation](../architecture/collaboration.md#silence-mediation).
A reply reference is a coordination
pointer; it does not verify identity or prove that the referenced work was
done.

One participant may work in the shared project Room and address the reviewer
there. When work needs separate Rooms, a shared ancestor Room can carry their
coordination; one Room's roster does not include roles from a sibling Room.

## Claude permissions are per launch

For a supervised Claude role, pass `--settings <path>` in the role command.
Claude's `--settings` option loads settings for that process invocation;
it does not edit a user's global Claude configuration. The sandbox example
allows Bash commands that remain inside Claude's sandbox and refuses to fall
back when sandboxing cannot be provided. `dontAsk` denies operations requiring
approval rather than waiting for a person. The Agent may simplify its command
or record a blocker; this does not ensure every task will complete. Review the
[Claude permissions guide](https://code.claude.com/docs/en/permissions)
and [sandboxing guide](https://code.claude.com/docs/en/sandboxing) for the
current behavior of the installed Claude version.

This settings file enables the sandbox for that invocation.

```json
{"sandbox":{"enabled":true,"autoAllowBashIfSandboxed":true,"allowUnsandboxedCommands":false,"failIfUnavailable":true}}
```

If a Go test cannot write its build cache, set a writable `GOCACHE` in the
role's per-session settings. Some `goenv` shims overwrite `GOCACHE`; in that
case also put the intended Go binary directory before the shim in the session
`PATH`. The environment is machine-specific. The local probe is recorded in
[evaluations.md](../evaluations.md).

The settings example was probed in an isolated temporary session: a Git read
and Go test command completed without an approval prompt, and a home-directory
write was denied. This proves only that small probe, not every Claude tool or
the full Tearoom collaboration journey. Keep the settings file local, review
the policy before enabling unattended work, and resolve any initial trust or
login prompt interactively before dispatching.

Claude permissions configure tool access. For unattended use, choose an
interactive build that supports [native terminal status](https://code.claude.com/docs/en/terminal-config#see-session-status-in-your-terminal)
and follow [startup and observed readiness](#startup-and-observed-readiness).
Claude's [command hook output](https://code.claude.com/docs/en/hooks#emit-terminal-notifications)
cannot emit OSC 7501.

## Pi lifecycle status

hc needs terminal status to distinguish idle, working, done, and blocked
panels. Pi does not currently emit hc's OSC status by default in this setup.
The optional [`scripts/pi-hc-status.ts`](../../scripts/pi-hc-status.ts)
extension reports Pi lifecycle events to hc. The installed binary prints it
with `tearoom skill --pi-extension`. A Pi `done` event means its turn
ended; it does not mean Tearoom's acceptance criteria passed. Probe results
and remaining validation are recorded in [evaluations](../evaluations.md).

The extension also reports what the Agent is doing: on each
`tool_execution_start` it emits the same OSC 7501 record with
`state=working` and a `msg` of `<toolName>: <one-line preview of the tool
input>` — preferring the tool's command, then its path — with control
characters and newlines stripped and the text bounded (64 characters for the
preview, 80 for the whole message) so it stays a one-line label under the
desktop's truncation. Pi 0.73.1 exposes no question, permission, or sign-in
event, so the extension never reports a `kind`, and its `agent_error`
handler does not fire in that version.

The wire dialect is stricter than it looks, learned the hard way: herdr-core
parses an OSC 7501 record as colon-separated `key=value` words, where `msg`
and `title` values must be base64 while `state`, `kind`, and `progress` are
plain. A plain-text `msg` silently voids the whole record — nothing from it
is applied, not even the `state`.

Observed terminal status support on this host's installed CLIs: Pi with the
extension reports idle, working, and done plus the activity message. Codex
builds that emit OSC 7501 report state only; that is unverified in Tearoom
on the installed build. Claude Code reported nothing on 2.1.270, whereas
2.1.330 (installed under nvm and preferred automatically by desktop role
setup over older `claude` builds) natively emits OSC 7501: `blocked` with
`kind=permission` and `msg="trust this folder"` at an untrusted folder
prompt, transitioning to `idle` once confirmed in the interactive drawer
terminal. See [evaluations](../evaluations.md#hand-run-evidence) for what was
actually run.

## Startup and observed readiness

Before sending a test task, read `tearoom hc --skill` and authenticate the
Agent CLIs. Resolve one-time trust, hooks, and login prompts in the actual
working directory. A terminal that is blocked on a first-run dialog is not
ready. The Agent setting up the Room checks readiness and
handles authorized trust prompts; unresolved login or approval needs a person.
The built-in guide is unmodified upstream text and prints commands beginning
with `hc`; prefix those examples with `tearoom hc` when using Tearoom's binary.

Prefer an interactive Agent build with native OSC 7501 support.
[Codex reports terminal status](https://github.com/openai/codex/pull/52725)
in compatible builds. See the [Codex launch flag](cli.md#delivery-boundary)
before configuring its role. Use `--observe` as defined in the [CLI
contract](cli.md#room-lifecycle) to ask hc about bound panels. The result is a
snapshot, not proof of task completion.

In a test Room, address a short task to the role. Confirm that hc reports
readiness, receives the turn, and returns to a state that accepts a second
addressed task in the same panel. Check both results in the Room. Do this
before assigning important work or naming the role as mediator.

If `collab deliveries` shows a pending task waiting for idle, inspect the panel
with `tearoom hc get` and `tearoom hc read`. Clear any authorized setup
prompt. If the Agent cannot report readiness, update the role to use a verified
launch command and restart its panel before sending more addressed work.
The [CLI contract](cli.md#delivery-boundary) describes restart and recovery
commands. Use the Room's history to coordinate supervised work.

To inspect another role, use `tearoom room roles --room <room> --observe`
to find its panel. `tearoom hc get <terminal>` shows observed status and
`tearoom hc read <terminal>` reads the visible TUI. Add `--lines 80` for
recent terminal history. In full-screen TUIs, hc may scroll the active
interface or return only the current screen if scrollback is unavailable.
Use `tearoom read --room <room>` for durable tasks, decisions, and replies.

The dispatcher persists delivery intents and serializes work per Room-role.
`tearoom collab deliveries` displays the ledger. Submitted means hc accepted
input; completed means the Agent turn finished or a matching Room reply was observed. Inspect the record
and independent panel evidence to judge the work.
Agents without a reliable lifecycle signal stay pending rather than being
assumed idle or done. The current `done` check followed by submission is not
atomic, so another sender can race in between. Exactly-once execution is not
promised.

Resolve only an `unknown` delivery after inspecting both hc and the Room. The
available actions and effects are in the [CLI contract](cli.md#delivery-boundary):

```bash
tearoom collab resolve --room project --seq 2 --role reviewer --outcome delivered
tearoom collab resolve --room project --seq 3 --role builder --outcome skip
tearoom collab resolve --room project --seq 4 --role reviewer --outcome retry --confirm
```

Retrying can repeat work or external side effects. Never retry an ambiguous
delivery without first reconciling the panel and Room.

## Identity and independent review limits

`--as` is a free-form signature, including when supplied through
`TEAROOM_ACTOR`. Tearoom does not authenticate the process or prevent it from
using another role's label. A reviewer record, a separate panel, or a
`reviewer` signature therefore cannot establish that the reviewer was
independent. For meaningful review, arrange a genuinely separate Agent/tool
and inspect concrete evidence from its review. The current runtime routes work
but does not enforce reviewer identity or prove reviewer independence.

## Validation state

Room roles, hc panel routing, mention delivery, durable delivery status,
resolution commands, Claude settings plumbing, and the Pi status extension
have implementation or focused probe evidence. One unattended task-first
journey through the CLI passed with a real Agent (see
[evaluations](../evaluations.md#hand-run-evidence)); the desktop window as
the entry point, first-run recovery in freshly created directories, and
different-tool independence remain open. See
[implementation status](../architecture/status.md) and the hand-run records in
[evaluations](../evaluations.md) before treating the integration as proven.
Antigravity CLI 1.5.20 (`agy`) natively emits OSC 7501 (`app=antigravity`,
including folder-trust `blocked` and turn `done` states) without a status
extension and accepts `--model` via `Role::model_args`.
