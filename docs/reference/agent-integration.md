---
type: reference
title: Agent integration guide
description: Operator setup for Agent CLIs over herdr core, Herdr visibility, OSC 7501 readiness, and review independence limits.
tags: [reference, agents, integration, cli, hc]
timestamp: 2026-11-30
---

# Agent integration guide

This guide covers per-Agent CLI setup, Herdr visibility, readiness checks, and
recovery limits. Bot fields live in [concepts.md](../domain/concepts.md#bot),
Bot home files in [storage-layout.md](storage-layout.md), CLI commands in
[cli.md](cli.md), and prompt delivery / trust framing rules in
[collaboration.md](../architecture/collaboration.md#prompt-delivery-and-trust-framing).

## Herdr session per Room

Each Room has its own named local Herdr session with its Bot panels in tabs.
Run `tearoom room open --room <room>` to open it; if session preparation fails,
Room history remains usable and `tearoom room herdr ensure --room <room>`
retries. Run embedded runtime commands through `tearoom hc` (`tearoom hc
update` is disabled; updates ship with Tearoom releases).

Herdr 0.9.5 remembers an independent selected machine in its sidebar; select
**Local** if it opens on a remote machine. If Herdr restarts and a pane drops
to a shell, Tearoom marks state `unknown` and never types into it — inspect
`tearoom collab deliveries` and reattach with `tearoom hc attach <panel>` in
the same runtime session.

## Per-Agent launch settings

Each Bot runs `bot.json`'s full editable `command` argv in `bots/<id>/`.
Credentials stay in the Agent's own environment, never in `bot.json`,
`SOUL.md`, `MEMORY.md`, or Room records. A Bot may run internal workhorses as
direct child processes, built-in subagents, or optional `tearoom hc` child
terminals; Tearoom tracks only the Bot's Room panel (stopping any owned `hc`
children alongside it on `Delivered` / `service stop`).

### Claude Code

For unattended work, either include the owner's explicit skip-permissions flag
in `command` or pass `--settings <path>` for per-invocation sandboxing without
editing global Claude config:

```json
{"sandbox":{"enabled":true,"autoAllowBashIfSandboxed":true,"allowUnsandboxedCommands":false,"failIfUnavailable":true}}
```

Tearoom shows the full `command` and never injects permission-bypass flags
silently. Use an interactive Claude Code build with native OSC 7501 support
(observed on 2.1.330+ reporting `blocked`/`idle` natively). Claude's command
hook output cannot emit OSC 7501. Review the
[Claude permissions](https://code.claude.com/docs/en/permissions) and
[sandboxing](https://code.claude.com/docs/en/sandboxing) docs for your
installed version.

### Codex

Codex launches must include `--no-daemon` in `command` (enforced by
`src/collab/runtime.rs`). Compatible Codex builds emit native
[OSC 7501 terminal status](https://github.com/openai/codex/pull/52725).

### Pi lifecycle status

Pi does not emit OSC 7501 by default; pass the bundled
[`scripts/pi-hc-status.ts`](../../scripts/pi-hc-status.ts) extension (printed
by `tearoom skill --pi-extension`) via `--extension` in the Bot's `command`
argv. On `tool_execution_start`, it emits OSC 7501 `state=working` with a
bounded one-line `msg` (`<toolName>: <preview>`, 64 chars preview / 80 total).
`herdr-core` requires `msg` and `title` to be base64-encoded while `state`,
`kind`, and `progress` stay plain `key=value` words — a plain-text `msg` voids
the entire OSC 7501 record. Pi 0.73.1 exposes no question/permission/sign-in
event and its `agent_error` handler does not fire.

### Antigravity CLI

Antigravity CLI 1.5.20 (`agy`) natively emits OSC 7501 (`app=antigravity`,
including folder-trust `blocked` and turn `done`) without a status extension
and accepts `--model` via Tearoom's model mapping.

## Startup and observed readiness

Before assigning real work, read `tearoom hc --skill` (prefix upstream `hc`
examples with `tearoom hc`), authenticate each Agent CLI, and clear one-time
folder-trust, update, or sign-in prompts inside `bots/<id>/`. A terminal
blocked on a startup dialog is not ready.

Smoke-test a new Bot in a test Room: send a short addressed task, verify `hc`
reports readiness, accepts the turn, and returns to a state accepting a second
addressed turn in the same panel.

When `tearoom collab deliveries` shows a task stuck `pending` or `unknown`:

- Inspect the panel with `tearoom room bots --room <room> --observe`,
  `tearoom hc get <terminal>`, and `tearoom hc read <terminal> --lines 80`
  (full-screen TUIs may return only the active screen).
- Read canonical history with `tearoom read --room <room>`.
- Resolve `unknown` deliveries only after reconciling both `hc` and the Room:
  `tearoom collab resolve --room <room> --seq <seq> --bot <name> --outcome <delivered|skip|retry [--confirm]>`.
  Never retry ambiguously without checking whether the turn already executed.

## Identity and independent review limits

`Record.author` is validated against known IDs on write, and Bot processes
receive `TEAROOM_ACTOR=<bot-id>`, but Tearoom does **not** authenticate local
processes. A `reviewer` signature or separate panel alone cannot
cryptographically prove independence: configure a genuinely separate Agent/tool
and verify concrete evidence in the Room.

## Validation state

Observed CLI probe results and acceptance runs live in
[evaluations.md](../evaluations.md#hand-run-evidence); cutover gaps live in
[status.md](../architecture/status.md#bot-model-cutover).
