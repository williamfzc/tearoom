# Tearoom

[![Test](https://github.com/williamfzc/tearoom/actions/workflows/test.yml/badge.svg)](https://github.com/williamfzc/tearoom/actions/workflows/test.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

**Stop pasting context between agent chats: a team of Bots, project management Rooms, child task Rooms, and durable history that survives sessions.**

Tearoom is a local workspace where you first set up a team of **Bots** — each
with a name, its own home directory (`SOUL.md`, `MEMORY.md`, `memory/`), and an
editable `herdr core` launch command — organize work into top-level project
management **Rooms**, and break deliverables into child task **Rooms** with
shared append-only **Record** streams. Bots can use different Agent CLIs and
models, so a builder, reviewer, or custom team can collaborate without a single
provider.

> **Cutover notice:** On 2026-11-30, the docs cut over cleanly to the **Bot,
> Room, and Record** single-workspace model ([product.md](docs/product.md),
> [cli.md](docs/reference/cli.md)). The currently shipped binary (`v0.3.0` and
> `main`) still runs the pre-cutover `role` / `.tearoom` implementation; track
> the cutover gap in
> [docs/architecture/status.md](docs/architecture/status.md#bot-model-cutover).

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

- **Bots** live globally with metadata (`id`, editable `name`, `command` argv)
  in `tearoom.sqlite` and pure Markdown homes under `~/.tearoom/bots/<id>/`
  (`SOUL.md`, `MEMORY.md`, `memory/`, and Tearoom-generated `AGENTS.md` /
  `CLAUDE.md`), launching via their editable `herdr core` `command` argv. Heavy
  execution can be delegated to ephemeral `hc` child workhorse terminals owned
  by the Bot.
- **Rooms** organize projects (top-level management Rooms) and deliverables
  (child task Rooms via optional `parent`). Every Room has at least one Bot and
  one shared append-only **Record** stream with known-author validation.
- **Events, not chatter:** child Room discussion stays local; explicit task
  lifecycle transitions (`delivered`, `reopened`) propagate one hop to the
  direct parent Room, while `Needs you` (`blocked`/`error`/`unknown`) routes
  directly to the owner.
- **Embedded `herdr core` (`tearoom hc`):** manages Bot terminals rendered in
  the desktop terminal drawer. Only explicit `@Bot` recipients wake; *PTY
  writes prove handoff, not consumption.* See
  [agent-integration.md](docs/reference/agent-integration.md).

Tearoom is local first: the single workspace is a single-user trust boundary,
not a hosted service or an access-control system.

For build checks, run `make check`. Read [product.md](docs/product.md) for
scope, [concepts.md](docs/domain/concepts.md) for entity rules,
[status.md](docs/architecture/status.md#bot-model-cutover) for the cutover gap,
[cli.md](docs/reference/cli.md) for the command contract, and
[evaluations.md](docs/evaluations.md) for proof status. See the
[open-source references](docs/architecture/index.md#open-source-references) for
the projects that inform Tearoom's design.
