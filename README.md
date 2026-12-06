# Tearoom

[![Test](https://github.com/williamfzc/tearoom/actions/workflows/test.yml/badge.svg)](https://github.com/williamfzc/tearoom/actions/workflows/test.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

**Stop pasting context between agent chats: a team of Bots, Project conversations, Task boards, disposable Workers over `herdr core`, and durable history that survives sessions.**

Tearoom is a local workspace where you set up a team of **Bots** — each with a
name, persistent home (`SOUL.md`, `MEMORY.md`, `memory/`), implicit **Direct Chat**
stream, and editable `herdr core` launch command — organize deliverables as
**Tasks** inside **Projects**, comment on Tasks to wake assigned Bots, and let
Bots instantiate task-bound **Workers** that run in isolated `herdr core`
sessions and call back when each turn ends.

> **Cutover notice:** On 2026-12-05, the docs cut over cleanly to the Format-6
> **Bot, Project, Task, and Worker** model ([product.md](docs/product.md),
> [cli.md](docs/reference/cli.md)), and the code followed in the same tree: the
> CLI, Store, and desktop app now run Format 6 only. A workspace created by a
> pre-cutover binary is refused with exit 4 rather than migrated — move
> `~/.tearoom` aside or point `TEAROOM_HOME` elsewhere. Persistence rules live
> in [persistence.md](docs/architecture/persistence.md); remaining acceptance
> is tracked in [status.md](docs/architecture/status.md).

## Install

Install a pinned prebuilt binary from
[GitHub Releases](https://github.com/williamfzc/tearoom/releases) and verify
its checksum (see the [release runbook](docs/operations/releasing.md)):

```sh
version=v0.3.0
artifact=tearoom_${version}_darwin_arm64.tar.gz  # also darwin-amd64, linux-amd64, linux-arm64
base_url="https://github.com/williamfzc/tearoom/releases/download/$version"
curl --fail --location --output "$artifact" "$base_url/$artifact"
curl --fail --location --output SHA256SUMS "$base_url/SHA256SUMS"
grep "  $artifact$" SHA256SUMS | shasum -a 256 --check -
tar --extract --gzip --file "$artifact"
```

Or build from source with [Rust and Cargo](https://www.rust-lang.org/tools/install)
and [Zig 0.16](https://ziglang.org/download/):

```sh
git clone https://github.com/williamfzc/tearoom.git
cd tearoom
cargo install --path . --locked
```

## How Tearoom works

- **Bots** are long-lived collaborators with persistent Markdown homes under
  `~/.tearoom/bots/<id>/` (`SOUL.md`, `MEMORY.md`, `memory/`, and generated
  `AGENTS.md` / `CLAUDE.md`) plus an implicit single-Bot **Direct Chat**
  (`direct_bot_id`). A Bot operates across the workspace through the `tearoom` CLI.
- **Projects** are pure **Task** workspaces (zero explicit Bots required on
  creation; optional CLI Bot rosters still supported) holding indexed Tasks
  and shared deliverables under `projects/<id>/files/`.
- **Tasks** are work items with a title, completion criteria, tags, GitHub-Issue-style
  `assignees`, explicit status (`todo`, `in_progress`, `waiting`, `delivered`,
  `canceled`), Task-scoped owner Decision asks, a `files/` directory, and an
  append-only Timeline Record stream whose comments wake all `assignees` plus
  `@`-mentioned Bots on their direct mailboxes. Tasks never hold persistent Bot
  conversation panels.
- **Workers** are temporary, one-shot execution instances
  (`Agent CLI + Prompt + cwd`) bound to one **Task** and running in their own
  `herdr core` session without touching any Bot's `MEMORY.md`. Each run writes
  its result to the Task, enqueues a callback in the spawning `(Project, Bot)`
  inbox, and tears down its terminal cleanly on settlement.
- **Embedded `herdr core` (`tearoom hc`):** hosts both Bot sessions and Worker
  sessions, rendered on demand in the desktop terminal drawer. *PTY writes prove
  handoff, not consumption.* See
  [agent-integration.md](docs/reference/agent-integration.md).

Tearoom is local first: the single workspace is a single-user trust boundary,
not a hosted service or an access-control system.

For build checks, run `make check`. Read [product.md](docs/product.md) for
scope, [concepts.md](docs/domain/concepts.md) for entity rules,
[status.md](docs/architecture/status.md#format-6-cutover) for remaining acceptance,
[cli.md](docs/reference/cli.md) for the command contract, and
[evaluations.md](docs/evaluations.md) for proof status. See the
[open-source references](docs/architecture/index.md#open-source-references) for
the projects that inform Tearoom's design.
