---
type: reference
title: Agent integration guide
description: Operator setup for Agent CLIs over embedded herdr core for Bot and Worker sessions, OSC 7501 readiness, and review independence limits.
tags: [reference, agents, integration, cli, hc]
timestamp: 2026-12-05
---

# Agent integration guide

This guide covers per-Agent CLI setup over Tearoom's embedded `herdr-core`
runtime (`tearoom hc`) for both **Bot sessions** (`(Project, Bot)`) and
**Worker sessions** (`worker_id`), readiness checks, and recovery limits.
Entity fields live in [concepts.md](../domain/concepts.md), workspace layout in
[storage-layout.md](storage-layout.md), CLI commands in [cli.md](cli.md),
Bot mailbox delivery in
[collaboration.md](../architecture/collaboration.md#mailbox-bot_inbox-and-doorbell-hooks),
and Worker settlement in [workers.md](../architecture/workers.md).

## Per-Agent launch settings

Both Bot sessions (in `bots/<id>/`) and Worker sessions (default
`tasks/<id>/files/` or explicit `--cwd`) execute their configured `command`
argv verbatim over `herdr core`. Tearoom appends nothing silently. Credentials
stay in the Agent's own environment — never in `command`, `SOUL.md`,
`MEMORY.md`, or Records.

Managed Bots and Workers receive `TEAROOM_CLI`, the absolute path to the
running workspace's Tearoom binary. Invoke `"$TEAROOM_CLI"` inside those
sessions so a login shell's `PATH` cannot select a different installation.

### Claude Code

For unattended work, either include the owner's explicit skip-permissions flag
in `command` or pass `--settings <path>` for per-invocation sandboxing without
editing global Claude config:

```json
{"sandbox":{"enabled":true,"autoAllowBashIfSandboxed":true,"allowUnsandboxedCommands":false,"failIfUnavailable":true}}
```

Use an interactive Claude Code build with native OSC 7501 support (observed on
2.1.330+ reporting `blocked`/`idle` natively). Claude's command hook output
cannot emit OSC 7501. Review the
[Claude permissions](https://code.claude.com/docs/en/permissions) and
[sandboxing](https://code.claude.com/docs/en/sandboxing) docs for your
installed version.

### Codex

Codex launches (detected from `command[0]`) must include `--no-daemon` in
`command`. Compatible Codex builds emit native
[OSC 7501 terminal status](https://github.com/openai/codex/pull/52725).

### Pi lifecycle status

Pi does not emit OSC 7501 by default; pass the bundled
[`scripts/pi-hc-status.ts`](../../scripts/pi-hc-status.ts) extension (printed
by `tearoom skill --pi-extension`) via `--extension` in the Bot or Worker
`command` argv. On `tool_execution_start`, it emits OSC 7501 `state=working`
with a bounded one-line `msg` (`<toolName>: <preview>`, 64 chars preview / 80
total). `herdr-core` requires `msg` and `title` to be base64-encoded while
`state`, `kind`, and `progress` stay plain `key=value` words — a plain-text
`msg` voids the entire OSC 7501 record. Pi 0.73.1 exposes no
question/permission/sign-in event and its `agent_error` handler does not fire.

### Antigravity CLI

Antigravity CLI 1.5.20 (`agy`) natively emits OSC 7501 (`app=antigravity`,
including folder-trust `blocked` and turn `done`) without a status extension.

## Startup and observed readiness

Before assigning real work, read `tearoom hc --skill` (prefix upstream `hc`
examples with `tearoom hc`; `tearoom hc update` is disabled because updates
ship with Tearoom releases), authenticate each Agent CLI, and clear one-time
folder-trust, update, or sign-in prompts. A terminal blocked on a startup
dialog is not ready and surfaces as `Needs you` (`blocked`).

Automated PTY input uses hc's atomic `idle` guard. An Agent that remains in
`done` or never reports readiness requires manual input or an integration
that reliably reports `idle` when the input box is ready. The bundled Pi
extension reports `idle` on turn end for this reason.

Smoke-test a new Bot in a 1-Bot Project: send a short message, verify `hc`
reports readiness, accepts the doorbell hook, runs `project inbox`, responds
via `project send`, acknowledges with `project inbox ack`, and accepts a second
message in the same session. Smoke-test a Worker preset with `worker spawn` on
a scratch Task and verify explicit `worker report` settlement and terminal
teardown.

When `tearoom service inbox` shows unacknowledged items with an exhausted knock
budget, or `tearoom worker list` shows a Worker stuck `running` or
`unconfirmed`:

- Inspect live terminals with `tearoom project show --project <p> --observe`,
  `tearoom task show --task <t> --observe`, `tearoom worker show --worker <w> --observe`,
  `tearoom hc get <terminal>`, and `tearoom hc read <terminal> --lines 80`.
- Read canonical history with `tearoom project read --project <p>`,
  `tearoom project inbox --project <p>`, or `tearoom task read --task <t>`.
- After clearing a startup blocker or fixing a Bot command, re-arm knocks via
  `tearoom service reset-knock --project <p> --bot <name>` (or `project restart`).
- Stop a wedged Worker explicitly with `tearoom worker stop --worker <w>`.

## Identity and independent review limits

`Record.author` is validated against known IDs on write (`owner`, existing Bot
`id`, bound Worker `id`, or `tearoom`), and sessions receive `TEAROOM_ACTOR` or
`TEAROOM_WORKER`, but Tearoom does **not** authenticate local processes. To
achieve real independent review, spawn a separate review Worker backed by a
genuinely distinct Agent CLI/model on the same Task and verify concrete
evidence in `tasks/<id>/files/`.

## Validation state

Observed CLI probe results and acceptance runs live in
[evaluations.md](../evaluations.md#hand-run-evidence); remaining acceptance
lives in [status.md](../architecture/status.md#format-6-cutover).
