---
type: reference
title: Agent integration guide
description: Operator setup for Agent CLIs over embedded herdr core, OSC 7501 readiness, three-tier onboarding for custom models and unsupported CLIs, and review independence limits.
tags: [reference, agents, integration, cli, hc]
timestamp: 2026-12-07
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

Pi does not emit OSC 7501 by default; the bundled
[`scripts/pi-hc-status.ts`](../../scripts/pi-hc-status.ts) extension (printed
by `tearoom skill --pi-extension`) supplies it. Every Pi spawn — a Bot panel
from its stored `command` or a Worker preset launch — normalizes the argv at
the shared launch boundary and materializes the current extension in
Tearoom's service state (`$TEAROOM_SERVICE_DIR/pi-hc-status.ts`), so launches
do not depend on a Bot home or the source checkout. A command without
`--extension` gets the state copy appended; a command naming the pre-cutover
managed path `bots/<bot-id>/tearoom-pi-status.ts` is redirected to the refreshed
state copy (the old file is left on disk); any other explicit `--extension`
path is an owner extension and is preserved untouched.
On `tool_execution_start`, it emits OSC 7501 `state=working` with a bounded
one-line `msg` (`<toolName>: <preview>`, 64 chars preview / 80 total).
`herdr-core` requires `msg` and `title` to be base64-encoded while `state`,
`kind`, and `progress` stay plain `key=value` words — a plain-text `msg` voids
the entire OSC 7501 record. Failed Pi attempts report `error`, and a retry
returns to `working`. When Pi emits `agent_settled` after a failed final
attempt, a one-shot Worker prints the failure reason and exits nonzero. The
Bot session stays available for inspection. Older Pi builds without that
event retain the error status for inspection.

### Antigravity CLI

Antigravity CLI 1.5.20+ (`agy`) natively emits OSC 7501 (`app=antigravity`,
including folder-trust `blocked` and turn `done`) without a status extension.
Because `agy` rests in `done` rather than `idle` after a turn, multi-turn Bot
knocks rely on the `done`-state readiness contract in
[collaboration.md](../architecture/collaboration.md#mailbox-bot_inbox-and-doorbell-hooks)
(implementation status tracked in [status.md](../architecture/status.md#known-open-gaps)).

### OpenCode

OpenCode (`opencode`) supports two clean paths:

- **Interactive Bot & Worker sessions (OSC 7501 plugin):** Tearoom discovers
  installed models from `~/.config/opencode/opencode.json` (and `opencode
  models`) and ships a minimal JS plugin (`tearoom skill --opencode-plugin`)
  that listens to OpenCode's `session.status`, `permission.asked`, and
  `question.asked` hooks and emits OSC 7501 (`idle`, `working`, `blocked`).
  Note that legacy `herdr` plugins (`HERDR_SOCKET_PATH` / `HERDR_PANE_ID`) do
  not speak to embedded `herdr-core`.
- **Zero-adapter one-shot Workers:** pass `--command opencode --arg run --arg
  "{prompt}"` (plus `--arg -m --arg <provider/model>` when overriding models) to
  use launch-with-prompt exit settlement with no plugin required.

### DeepSeek CLI (`dsh`)

`dsh` is discovered with default launch command `dsh tui` (OSC 7501 tier) and
supports `project compact` (`/compact`).

## Onboarding custom models and unsupported CLIs

`herdr-core` deliberately stores program-reported status (OSC 7501) and never
scrapes screen text to guess Agent brands. Tearoom aligns directly with
`herdr-core` and exposes three official onboarding tiers for custom models or
unlisted CLIs:

| Tier | Best for | Setup | Guarantees |
|---|---|---|---|
| **1. OSC 7501 (native or hook plugin)** | Long-lived Bots and interactive Workers (`claude`, `codex`, `agy`, `pi`, `opencode`, or any hookable custom CLI) | Native OSC 7501, a bundled plugin (`tearoom skill --pi-extension` / `--opencode-plugin`), or a ~30-line hook following `tearoom skill --osc-adapter` | Full readiness (`idle` / `done`), `blocked`/`error` surfacing to `Needs you`, clean turn settlement |
| **2. Launch-with-prompt one-shot Worker (`{prompt}`)** | Custom model wrappers, internal CLIs (`trae`, `freebuff`), `opencode run`, `claude -p`, `codex exec`, or scripts | `tearoom worker spawn --task <t> --command <prog> --arg ... --arg "{prompt}" --prompt "..."` | Zero OSC adapter needed; settles strictly on process exit + `worker report` |
| **3. `herdr-core` Template (`ready: quiet`)** | Interactive third-party CLIs that have no hook/plugin API | Save `~/.config/herdr-core/templates/<name>.md` with `command:`, `ready: quiet`, and optional `submit:` / `stop:` / `paste_gap_ms:`, then set Bot `command` to `["<name>"]` | Reuses `hc`'s native template delivery; explicitly degraded (no `blocked` dialog detection) |

Verify any custom, updated, or saved Bot CLI before assigning production work
with `tearoom agent probe (--command <prog> [--arg ...] | --bot <bot>) [--cwd <dir>]`,
which launches an isolated `hc` terminal (avoiding `/` by falling back to the
Bot home, workspace root, or `$HOME`) and reports `cwd`, trimmed terminal
`output` (to diagnose bad flags or startup trust/login prompts), whether OSC
7501 arrived, whether turn end rests in `idle` or `done`, and whether a second
knock is accepted.

## Startup and observed readiness

Before assigning real work, read `tearoom hc --skill` (prefix upstream `hc`
examples with `tearoom hc`; `tearoom hc update` is disabled because updates
ship with Tearoom releases), authenticate each Agent CLI, and clear one-time
folder-trust, update, or sign-in prompts. A terminal blocked on a startup
dialog is not ready and surfaces as `Needs you` (`blocked`).

Automated PTY input aligns with `herdr-core` readiness: OSC 7501 `idle` uses
`hc`'s atomic `if: "idle"` guard, OSC 7501 `done` follows the `done`-state knock
rule in [collaboration.md](../architecture/collaboration.md#mailbox-bot_inbox-and-doorbell-hooks),
and non-OSC interactive CLIs opt in explicitly through an `hc` template
(`ready: quiet`). Unconfigured CLIs that never report readiness are never guessed
as ready from silence.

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
