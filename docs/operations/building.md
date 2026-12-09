---
type: runbook
title: Building and testing
description: Build the single Tearoom binary and run its verification suites.
resource: Makefile
tags: [runbook, build, testing]
timestamp: 2026-12-09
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

Use Rust, Zig 0.16, Node.js 24, and the pnpm version pinned in
[`app/ui/package.json`](../../app/ui/package.json). The browser checks under
`scripts/` still install with npm. Run `make app-dev` from
the repository root. Vite serves the renderer at `127.0.0.1:1420` with HMR.
Rust edits rebuild the desktop and companion CLI and restart the window.
The pinned Tauri CLI is fetched through npm on first use. An already running
collaboration service keeps its current process.

The development window uses the configured Tearoom workspace (see
[storage layout](../reference/storage-layout.md)). `make app-build` builds
the renderer into `app/dist/` and compiles the debug desktop binary (without
`custom-protocol`, expecting `devUrl` from `make app-dev`).

To build a standalone release desktop executable with `app/dist/` embedded:

```bash
pnpm --dir app/ui run build
cargo build --locked --release --manifest-path app/Cargo.toml --features tauri/custom-protocol
strings target/release/tearoom-app | rg "index-.*\.js"
```

Verify the printed `index-*.js` hash matches `app/dist/assets/index-*.js`. When
updating a local macOS `.app` bundle (for example
`target/local-preview/remote/Tearoom.app`), replace its binary by rename for a
fresh inode and re-sign ad-hoc:

```bash
cp target/release/tearoom-app <Tearoom.app>/Contents/MacOS/.tearoom-app.tmp
mv -f <Tearoom.app>/Contents/MacOS/.tearoom-app.tmp <Tearoom.app>/Contents/MacOS/tearoom-app
codesign --force --deep --sign - <Tearoom.app>
codesign --verify --deep --strict <Tearoom.app>
```

The [desktop frontend architecture](../architecture/desktop-frontend.md)
owns the toolchain and asset contracts.

## Focused checks

Install the locked browser tools once per checkout:

```bash
npm ci --prefix scripts
./scripts/node_modules/.bin/playwright install chromium
```

On Linux, add `--with-deps` to the browser install command if the host lacks
Chromium's system libraries. The [Test workflow](../../.github/workflows/test.yml)
runs `make check-browser` in a separate job.

| Change | Smallest relevant check |
|---|---|
| Desktop chat or composer | `make check-browser` for mention tokens, IME-safe Enter, multiline drafts, attachments, and focus across polls; `cargo test --locked --manifest-path app/Cargo.toml --test app_commands` for desktop command wiring |
| Dispatch decisions | `cargo test --locked --lib collab::dispatch` for the decisions and `make journeys` for the service carrying them out at process level |
| Wakes, Task recovery, the firing envelope, or the Bot guide | `make journeys`; `cargo test --locked --test service known_gap_ -- --ignored` to watch a known gap fail |

### Tauri v2 desktop testing tiers and non-focus-stealing rules

Desktop verification follows Tauri v2's three testing layers so routine agent
and CI checks never steal desktop focus:

1. **Tier 1 — Rust IPC & backend (`make app-test`, `cargo test --locked --manifest-path app/Cargo.toml`)**:
   uses Tauri v2's official `tauri::test::MockRuntime`
   ([`app_commands.rs`](../../app/tests/app_commands.rs)) and `axum`/`tower`
   remote pairing tests ([`app/src/remote/tests.rs`](../../app/src/remote/tests.rs))
   to exercise real command handlers without spawning a window.
2. **Tier 2 — Headless renderer & interaction (`make check-browser` / `node scripts/desktop-chat.mjs`)**:
   serves the production `app/dist/` bundle in headless Chromium with controlled
   Tauri IPC. Set `TEAROOM_BROWSER_FILTER="<substring>"` to run a focused
   subset of scenarios; failures write a full-page `.png` screenshot and a
   Playwright `.zip` trace under `target/browser-tests/`.
3. **Tier 3 — Native WebView & platform acceptance**:
   Apple ships no `WKWebView` WebDriver on macOS, so bare
   [Tauri WebDriver (`tauri-driver`)](https://v2.tauri.app/develop/tests/webdriver/)
   covers Linux (`WebKitWebDriver`) and Windows (`msedgedriver`); cross-platform
   native E2E in Tauri v2 uses WebdriverIO (`@wdio/tauri-service` with
   `driverProvider: 'embedded'`).

**Non-focus-stealing rule for Agents:** Agents must run Tier 1 and Tier 2 by
default and must not pop visible native windows onto the owner's foreground
desktop during automated checks. When a native `WKWebView` or real-IPC smoke
check is needed, launch the desktop binary with `TEAROOM_HEADLESS=1` (hides the
main window and sets macOS `ActivationPolicy::Accessory`) against an isolated
`TEAROOM_HOME`. Reserve visible windows for explicit visual, titlebar, or IME
acceptance.

The [evaluation set](../evaluations.md#acceptance-journeys) defines the
separate journeys that require real Agents.

For the next three comparable desktop changes, record minutes from task start
to the first repeatable check, review rounds that require another change, and
occasions when a person must unblock the Agent. Compare medians with comparable
prior changes if records exist. Otherwise, use those first runs as the baseline.
