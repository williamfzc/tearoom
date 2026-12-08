---
type: runbook
title: Building and testing
description: Build the single Tearoom binary and run its verification suites.
resource: Makefile
tags: [runbook, build, testing]
timestamp: 2026-12-08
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
make journeys       # S9 and S10 at process level, with a mock Agent
make target-room    # E1: the Format-6 entity contract through the shipped binary
make target-replay  # E2: replay across real processes, no read progress
make check-evals    # the evaluation set stays bidirectionally consistent
make docs           # the docs bundle stays consistent (frontmatter, links)
make check          # formatting, Clippy, tests, the story journeys, E1/E2, docs, line budget and release checks
```

The [evaluation set](../evaluations.md) is the authority for what each suite
proves; `check-evals` enforces that every shipped evaluation has its script
marker and its place in `make check`.

The [Test workflow](../../.github/workflows/test.yml) runs `make check` for
branch pushes and pull requests on Ubuntu using the release toolchain.

Process-level tests are marked ignored because each starts its own isolated
service and hc core; `make journeys` runs those in `tests/service.rs`, with
[a mock Agent](../../tests/mock/mock_agent.py) where a real one would run.
The mock follows or misreads the Bot guide on purpose, so those tests prove
the mechanism and not that a real Agent reads the guide that way: a
real-Agent journey still needs an installed and authenticated Agent CLI and
is recorded by hand in the [evaluation set](../evaluations.md). The remaining
ignored tests (`tests/cli_hc.rs`, `tests/hc_rpc.rs`, `tests/panel_attach.rs`)
each start an isolated hc core; run them explicitly when validating that
boundary.

## Desktop development

Run `make app-dev` from the repository root with Rust, Zig 0.16, and Node.js
with npm installed. Tauri's built-in development server reloads the
desktop webview when HTML, CSS, or JavaScript changes. Rust edits rebuild
the desktop and its companion CLI, then restart the development window.
The pinned Tauri CLI is fetched through npm on first use.
An already running collaboration service keeps its current process.

The development window uses the configured Tearoom workspace (see
[storage layout](../reference/storage-layout.md)). Use `make app-build` to
build the desktop executable with its UI assets embedded.

## Focused checks

Use Node.js 24 and the locked browser tools for the desktop and phone UI.
From the repository root, set them up once per checkout:

```bash
npm ci --prefix scripts
./scripts/node_modules/.bin/playwright install chromium
```

The composer's offline TipTap/ProseMirror ESM bundle is checked in at
`app/ui/vendor/composer.min.js`, with attribution in
`app/ui/vendor/composer.LICENSES.txt`. After changing its locked dependencies in
`scripts/package.json`, regenerate both with `node scripts/build-composer.mjs`
(or `npm run build:composer --prefix scripts`). The bundle has no runtime CDN
imports, matching the desktop CSP; do not edit the minified file by hand.

On Linux, add `--with-deps` to the browser install command if the host lacks
Chromium's system libraries. The [Test workflow](../../.github/workflows/test.yml)
runs `make check-browser` in a separate job.

| Change | Smallest relevant check |
|---|---|
| Desktop chat or composer | `make check-browser` for mention tokens, IME-safe Enter, multiline drafts, attachments, and focus across polls; `cargo test --locked --manifest-path app/Cargo.toml --test app_commands` for desktop command wiring |
| Dispatch decisions | `cargo test --locked --lib collab::dispatch` for the decisions and `make journeys` for the service carrying them out at process level |
| Wakes, plan takeover, the firing envelope, or the Bot guide | `make journeys`; `cargo test --locked --test service known_gap_ -- --ignored` to watch a known gap fail |

`make check-browser` serves the production UI in headless Chromium with
controlled desktop command or LAN responses. Pair it with `make app-test`,
which uses Tauri's mock runtime to exercise the real desktop command
handlers without opening a window. A browser failure writes a screenshot and
details under `target/browser-tests/`, which the browser job uploads.
For platform-specific automation that needs the native WebView, run
[Tauri's WebDriver setup](https://v2.tauri.app/develop/tests/webdriver/) in a
separate desktop session. The
[evaluation set](../evaluations.md#acceptance-journeys) defines the
separate journeys that require real Agents.

For the next three comparable desktop changes, record minutes from task start
to the first repeatable check, review rounds that require another change, and
occasions when a person must unblock the Agent. Compare medians with comparable
prior changes if records exist. Otherwise, use those first runs as the baseline.
