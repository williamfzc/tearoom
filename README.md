<div align="center">
  <img src="app/icons/icon.png" alt="Tearoom logo" width="76" />
  <h1>Tearoom</h1>
  <p>
    <strong>A local-first multi-agent workspace built on <a href="https://github.com/herdrdev/herdr-core">herdr-core</a> — persistent Bot memory, Project Task boards, isolated Workers, live terminals, and scheduled Wakes.</strong>
  </p>
  <p>
    <a href="https://github.com/williamfzc/tearoom/actions/workflows/test.yml"><img src="https://github.com/williamfzc/tearoom/actions/workflows/test.yml/badge.svg" alt="Test" /></a>
    <a href="docs/architecture/status.md"><img src="https://img.shields.io/badge/Status-Experimental%20(pre--1.0)-f59e0b" alt="Status: Experimental (pre-1.0)" /></a>
    <a href="https://github.com/herdrdev/herdr-core"><img src="https://img.shields.io/badge/Powered%20by-herdr--core-18181b" alt="Powered by herdr-core" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-Apache%202.0-blue.svg" alt="License: Apache-2.0" /></a>
  </p>
</div>

> [!NOTE]
> **Experimental / Active Development (pre-1.0):** Tearoom is still evolving rapidly. Storage formats, CLI flags, and UI workflows may change between commits before 1.0. See [status.md](docs/architecture/status.md) for current shipped boundaries and known gaps.

Tearoom lets you coordinate **Claude Code**, **OpenAI Codex**, **OpenCode**, **Pi**, **Antigravity CLI**, or any custom coding agent CLI from one desktop app, CLI, or headless browser server — without copy-pasting context between terminal tabs.

![Tearoom Project Board and Task Side Peek](docs/assets/desktop-board-peek.png)
*Calm attention control: one `Needs you` Decision card surfaces the only call that needs your input, while `@planner`, `@reviewer`, and `@ops` keep Tasks moving and let you jump in with a click or `@mention`.*

## Why Tearoom

- **Four clean primitives:** **Bots** (long-lived collaborators with persistent memory), **Projects** (Task containers and workspaces), **Tasks** (concrete deliverables with explicit status, assignees, decisions, and an append-only timeline), and **Workers** (disposable one-shot execution runs).
- **Persistent memory without runaway context:** each Bot owns a Markdown home (`~/.tearoom/bots/<id>/` with `SOUL.md`, `MEMORY.md`, and `memory/`) and runs a warm Direct Chat session alongside optional closable Side sessions.
- **Isolated execution over embedded `herdr-core`:** Bots (or you) spawn one-shot **Workers** bound to a single Task. Each Worker runs in its own persistent PTY, writes results back to the Task, notifies its caller on completion, and has no Bot home. ([Worker isolation](docs/architecture/workers.md#worker-prompt-envelope-and-write-rules) does not sandbox filesystem access.)
- **Two faces over one workspace — Desktop App & CLI:**
  - **Desktop App (`Tearoom.app`):** visual workspace for humans — Project Task boards, `Needs you` Decisions, Bot Direct Chat, split-view live terminals, and LAN phone pairing.
  - **CLI (`tearoom`):** works standalone without a GUI, **can be handed directly to any Agent as a shared Task board** (Agents read/claim Tasks, post progress to the timeline, raise Decisions, and spawn Workers), and includes the built-in Web UI gateway (`tearoom server serve` / `tearoom server pair`) for browser or always-on Linux devbox access.
- **Scheduled Wakes:** attach one-shot, interval, `cron` (with IANA timezone), or command-triggered Wakes to Projects, Bots, or waiting Tasks.
- **Local-first by design:** one single-user SQLite + Markdown workspace under `~/.tearoom` (overridable via `TEAROOM_HOME`), with no hosted backend required.

Each deployment works independently today. A phone or computer browser can open each reachable [paired endpoint](docs/reference/app.md#browser-remote-access) separately. The [desktop app](docs/architecture/status.md#server-and-laptop) combines Local and paired servers in one sidebar. Direct Bot communication between deployments remains a [design target](docs/product.md#deployment-and-access).

## Built on `herdr-core`

Tearoom embeds [`herdr-core`](https://github.com/herdrdev/herdr-core) (`tearoom hc`) directly as its agent-native terminal runtime and builds a structured multi-agent collaboration layer on top of it:

![Tearoom split-view live herdr-core Worker terminal](docs/assets/desktop-worker-terminal.png)
*Split-view live embedded `herdr-core` (`hc`) Worker PTY attached alongside the Project Task board, with live OSC 7501 `working` status.*

```mermaid
flowchart TB
    UI["Tearoom Clients<br/>Tauri Desktop · CLI · Remote Web / Phone"]
    COLLAB["Tearoom Collaboration & Memory Plane<br/>Bots (SOUL.md / MEMORY.md) · Projects & Tasks · Needs-you Decisions · Workers · Wakes"]
    HC["Embedded herdr-core (tearoom hc)<br/>Persistent PTYs · terminal.attach Wire Streams · events.subscribe · OSC 7501 · ~/.config/herdr-core/templates"]
    AGENTS["Coding Agent CLIs<br/>Claude Code · Codex · OpenCode · Pi · Antigravity · Custom CLIs"]

    UI --> COLLAB --> HC --> AGENTS
```

| Layer | Provided by embedded [`herdr-core`](https://github.com/herdrdev/herdr-core) | Added by **Tearoom** |
|---|---|---|
| **Runtime & PTYs** | Persistent background terminals (`terminal.run/send/read/kill`), framed `terminal.attach` streams, `events.subscribe` | Workspace-scoped ownership, crash reconciliation, idle release, and embedded `tearoom hc` passthrough |
| **Agent Status & Templates** | OSC 7501 status protocol (`working`, `blocked`, `idle`, `done`, `error`) and `~/.config/herdr-core/templates/*.md` | Built-in presets, bundled Pi/OpenCode OSC 7501 hooks, `agent probe`, and live `Needs you` surfacing |
| **Coordination & Memory** | — | Persistent Bot Markdown homes, Project Task boards, append-only Task timelines, owner Decisions, task-bound Worker callbacks, and Cron/Command Wakes |
| **Interfaces** | Headless runtime (`hc` CLI) | Native Tauri desktop app and unified `tearoom` CLI (with built-in `tearoom server` Web UI gateway & LAN/phone pairing) |

## Supported Agents

Tearoom executes each Bot or Worker's configured launch command verbatim inside an embedded `herdr-core` (`tearoom hc`) PTY, and automatically discovers native `~/.config/herdr-core/templates/*.md` agent templates (`ready: quiet` / `submit` / `paste_gap_ms`). Out-of-the-box presets and OSC 7501 readiness integration cover:

- **Claude Code** (`claude`)
- **OpenAI Codex** (`codex --no-daemon`)
- **OpenCode** (`opencode`, with bundled OSC 7501 plugin)
- **Pi** (`pi`, with bundled OSC 7501 extension)
- **Antigravity CLI** (`agy`)
- **Any custom CLI** via explicit `--command` / `--arg` templates or native `herdr-core` templates

See [agent-integration.md](docs/reference/agent-integration.md) for per-Agent launch flags, sandboxing, and OSC 7501 status details.

## How It Works

![Tearoom Bot Direct Chat with side sessions and inline Task links](docs/assets/desktop-bot-chat.png)
*Natural human-in-the-loop collaboration: talk to `@planner` like a teammate while it coordinates `@reviewer`, `@ops`, and isolated Workers across `#1`, `#2`, and `#3`.*

- **Bots** live under `~/.tearoom/bots/<id>/` (`SOUL.md`, `MEMORY.md`, `memory/`, and generated `AGENTS.md` / `CLAUDE.md`) and own a warm **Direct Chat** plus optional closable **Side sessions**.
- **Projects** hold indexed **Tasks** and a [shared folder](docs/reference/storage-layout.md#file-contracts) organized by the owner and Agents. User Projects require zero upfront Bot wiring.
- **Tasks** track a title, completion criteria, tags, `assignees`, explicit status (`todo`, `in_progress`, `waiting`, `delivered`, `canceled`), owner Decision asks, a `files/` directory, and an append-only timeline. Comments wake assigned Bots and `@`-mentioned Bots through their Direct inbox.
- **Workers** are stateless `Agent CLI + Prompt + cwd` runs bound to one Task. They report back to the Task, enqueue a callback to their caller, and close their PTY on settlement.
- **Needs you** is derived live (never stored as a stale flag) from three explicit signals: unresolved owner Decisions (`ask`), live `blocked`/`error` terminals (`blocked`), and runtime recovery items (`attention`).

## Quick Start

### Install prebuilt release (no Rust/Zig/Node required)

Tearoom ships as both a **CLI** (`tearoom`, which you can also give directly to Agents as a shared Task board) and a self-contained **macOS Desktop App** (`Tearoom.app`, which bundles the matching `tearoom` CLI and embedded `herdr-core` runtime inside the app):

```sh
# CLI only (macOS / Linux) — great for terminal workflows or giving Agents a shared board
curl -fsSL https://raw.githubusercontent.com/williamfzc/tearoom/main/install.sh | sh

# macOS Desktop App only — self-contained Tearoom.app in /Applications (clears Gatekeeper quarantine)
curl -fsSL https://raw.githubusercontent.com/williamfzc/tearoom/main/install.sh | sh -s -- --desktop

# macOS: install both CLI (in PATH) and Desktop App
curl -fsSL https://raw.githubusercontent.com/williamfzc/tearoom/main/install.sh | sh -s -- --all
```

You can also download `Tearoom_<version>_darwin_<arm64|amd64>.dmg` directly from [GitHub Releases](https://github.com/williamfzc/tearoom/releases) and drag `Tearoom.app` to `/Applications`. Because releases are ad-hoc signed (not Apple-notarized), clear quarantine once after a browser download:

```sh
xattr -cr /Applications/Tearoom.app
```

> You only need at least one Coding Agent CLI (`claude`, `codex`, `opencode`, `pi`, `agy`, etc.) installed on your machine. Prebuilt macOS `.dmg` installers and unified `tearoom server` binaries start from `v0.5.0`; `v0.4.0` and earlier are pre-cutover CLI-only releases (see the [release runbook](docs/operations/releasing.md)).

### Build from source

Prerequisites: **Rust & Cargo** ([rustup](https://www.rust-lang.org/tools/install)), **Zig 0.16** ([ziglang.org](https://ziglang.org/download/)), and **Node.js 24+ / pnpm** (builds the embedded Web UI for `tearoom server` and the desktop app).

`main` runs the current Format-6 model (**Bot, Project, Task, Worker**):

```sh
git clone https://github.com/williamfzc/tearoom.git
cd tearoom

# Build the Web UI bundle and install the unified CLI (`tearoom`, including `tearoom server`)
make frontend-build
cargo install --path . --locked
```

Run the desktop app in development mode:

```sh
make app-dev
```

Run the built-in Web UI gateway from the CLI:

```sh
tearoom server serve
# In another shell, generate a single-use pairing URL / QR code:
tearoom server pair
```

See [server startup and pairing](docs/operations/building.md#run-a-headless-deployment) for details.

> Prebuilt binaries for earlier pre-cutover releases are archived on [GitHub Releases](https://github.com/williamfzc/tearoom/releases) (see the [release runbook](docs/operations/releasing.md)). `main` uses Format-6 SQLite storage (`~/.tearoom`) and exits with code `4` if pointed at a pre-cutover workspace rather than silently migrating it — move `~/.tearoom` aside or set `TEAROOM_HOME` to a fresh directory.

### First workflow (CLI)

```sh
# 1. Register a Bot with its Agent CLI command
tearoom bot create --name planner --command claude

# 2. Create a Project and a Task assigned to that Bot
tearoom project create --title "Auth Hardening"
tearoom task create --project 1 --title "Audit session middleware" --assign planner

# 3. Spawn an isolated one-shot Worker on the Task
tearoom worker spawn \
  --task 1 \
  --agent codex \
  --prompt "Inspect auth middleware, list edge cases, and report findings."

# 4. Inspect Task state, timeline, and live sessions
tearoom task show --task 1 --observe
```

## Development & Verification

```sh
make check          # fmt, clippy, Rust/app/server tests, journeys, docs, line budget
make check-browser  # Playwright Chromium desktop renderer checks
```

## Documentation

- [Product definition](docs/product.md) — authoritative scope, entities, and invariants
- [Domain concepts](docs/domain/concepts.md) — entity fields and boundary rules
- [CLI reference](docs/reference/cli.md) — complete `tearoom` command contract
- [Desktop app contract](docs/reference/app.md) — UI layers, Task side peek, terminal split view, and LAN phone access
- [Remote servers](docs/architecture/remote-servers.md) — headless `tearoom server` gateway and Host-as-Workspace architecture
- [Agent integration](docs/reference/agent-integration.md) — Agent CLI setup, OSC 7501 readiness, and custom templates
- [Implementation status](docs/architecture/status.md) — shipped boundaries and known open gaps
- [Evaluations](docs/evaluations.md) — automated and hand-run proof registry
- [Open-source references](docs/architecture/index.md#open-source-references) — projects informing Tearoom's design (including `herdr-core`)

## License

[Apache-2.0](LICENSE)
