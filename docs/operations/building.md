---
type: runbook
title: Building and testing
description: Build the single Tearoom binary and run its verification suites.
resource: Makefile
tags: [runbook, build, testing]
timestamp: 2026-11-14
---

# Building and testing

Requires Rust with Cargo, Clippy and rustfmt, Zig 0.16, and a Unix-like OS.
Zig is required for any cargo build: the Ghostty terminal component vendored
inside the herdr-core dependency compiles Zig source in its cargo build
script, so the requirement is invisible to a repository-only search. The
Linux release targets additionally need the musl cross toolchain (the
release workflow installs `musl-tools`).
Cargo fetches herdr-core and its pinned Ghostty terminal component from Git
when needed. The release workflow pins the Rust toolchain version; build with
the same version when reproducing release artifacts.

```bash
make build          # bin/tearoom
make cli            # the shipped binary, built fresh
make test           # unit and independent-process concurrency tests
make target-room    # E1: the room-tree contract through the shipped binary
make target-replay  # E2: replay across real processes, no read progress
make check-evals    # the evaluation set stays bidirectionally consistent
make docs           # the docs bundle stays consistent (frontmatter, links)
make check          # formatting, Clippy, tests, E1/E2, docs, line budget and release checks
```

The [evaluation set](../evaluations.md) is the authority for what each suite
proves; `check-evals` enforces that every shipped evaluation has its script
marker and its place in `make check`.

The [Test workflow](../../.github/workflows/test.yml) runs `make check` for
branch pushes and pull requests on Ubuntu using the release toolchain.

Go compatibility tests are marked ignored because they require external
binaries. The hc runtime is built into Tearoom; real-Agent integration journeys
still require an installed and authenticated Agent CLI. Run ignored integration
tests explicitly when validating those boundaries.

## Focused checks

Use Node.js 24 and the locked browser tools for the desktop and phone UI.
From the repository root, set them up once per checkout:

```bash
npm ci --prefix scripts
./scripts/node_modules/.bin/playwright install chromium
```

On Linux, add `--with-deps` to the browser install command if the host lacks
Chromium's system libraries. The [Test workflow](../../.github/workflows/test.yml)
runs `make check-browser` in a separate job.

| Change | Smallest relevant check |
|---|---|
| Desktop chat or composer | `make desktop-chat` for the page and `cargo test --locked --manifest-path app/Cargo.toml --test app_commands` for desktop command wiring |
| Phone polling, drafts, or send retry | `make phone-poll` for the page and `cargo test --locked --test lan` for the LAN service |
| Dispatch decisions or service-crash recovery | `cargo test --locked --lib collab::dispatch` for dispatch decisions and `cargo test --locked --test service crashed_service_can_continue_the_room_after_reconciliation -- --ignored --exact` for recovery with an isolated service and a scripted role |

`make check-browser` runs both browser checks. They serve the production UI
in Chromium with controlled desktop command or LAN responses. A desktop
failure writes a screenshot and details under `target/browser-tests/`, which
the browser job uploads. The
[evaluation set](../evaluations.md#the-acceptance-journeys) defines the
separate journeys that require real Agents.

For the next three comparable desktop changes, record minutes from task start
to the first repeatable check, review rounds that require another change, and
occasions when a person must unblock the Agent. Compare medians with comparable
prior changes if records exist. Otherwise, use those first runs as the baseline.
