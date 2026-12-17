---
type: runbook
title: Building and testing
description: Build the CLI, desktop app and headless server and run their verification suites.
resource: Makefile
tags: [runbook, build, testing]
timestamp: 2026-12-18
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
make build          # bin/tearoom (with app/dist/ embedded for `tearoom server`)
make cli            # the shipped binary, built fresh with embedded Web UI
make test           # unit, workspace, gateway, and independent-process concurrency tests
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

## Run a headless deployment

The single `tearoom` binary includes the headless Web UI gateway (`tearoom server`).
When built via `make cli` (or installed from a tagged release), `app/dist/` is
embedded directly in `tearoom`.

```bash
make cli
./bin/tearoom server serve
```

In a second shell with the same account and `TEAROOM_HOME`, run
`./bin/tearoom server pair` and open the single-use link locally.
For another device, configure a reachable
[private endpoint](../architecture/remote-servers.md#pairing-authentication-and-security-boundary)
before issuing the invite. Pair each deployment independently.

For unattended use, supervise the foreground `serve` process with the host's
service manager. Set the same home and executable paths at boot. After a
restart, check `tearoom server pair list`, reopen the paired browser and
verify the expected workspace. The gateway supervises `tearoom service`
when the Store exists. It cannot restart itself after the host reboots.

On Linux, a `systemd --user` unit (with `loginctl enable-linger "$USER"` so it
runs without an active login session) keeps `tearoom server serve` up across
reboots and unexpected exits:

```ini
# ~/.config/systemd/user/tearoom-server.service
[Unit]
Description=Tearoom headless server
After=network-online.target

[Service]
Type=simple
Environment=TEAROOM_HOME=%h/.tearoom
ExecStart=%h/.local/bin/tearoom server serve --bind 10.x.x.x:7761 --advertise http://10.x.x.x:7761
Restart=on-failure
RestartSec=5

[Install]
WantedBy=default.target
```

Enable and verify it with:

```bash
systemctl --user daemon-reload
systemctl --user enable --now tearoom-server.service
systemctl --user status tearoom-server.service
```

## Desktop development

Use Rust, Zig 0.16, Node.js 24, and the pnpm version pinned in
[`app/ui/package.json`](../../app/ui/package.json). The browser checks under
`scripts/` still install with npm.

For interactive UI work, always use **live hot reload (Vite HMR)** instead of
launching `target/debug/tearoom-app`:

- **Standard (`make app-dev`):** Run `make app-dev` from the repository root.
  Vite serves `app/ui/` at `http://127.0.0.1:1420` with instant HMR for `.tsx`
  and `.css` edits; Rust edits rebuild the desktop and companion CLI and restart
  the window. The pinned Tauri CLI is fetched through npm on first use, and an
  already running collaboration service keeps its current process.
- **Direct Vite + Cargo (when `pnpm` shim/corepack is broken or `tauri dev` is
  unwanted):**

  ```bash
  # Terminal 1: Vite HMR server
  (cd app/ui && ./node_modules/.bin/vite --host 127.0.0.1 --port 1420 --strictPort)

  # Terminal 2: Tauri dev binary without embedded dist (loads devUrl)
  cargo run --locked --manifest-path app/Cargo.toml --no-default-features
  ```

  If a corporate `HTTP_PROXY`/`HTTPS_PROXY` is set and you have paired LAN/VPN
  servers, pass `NO_PROXY="10.0.0.0/8,127.0.0.1,localhost"` when launching so
  host RPC and WebSocket terminals connect directly.

The development window uses the configured Tearoom workspace (see
[storage layout](../reference/storage-layout.md)). Because `app/Cargo.toml`
enables `custom-protocol` by default, `make app-build` compiles a standalone
debug binary (`target/debug/tearoom-app`) with `app/dist/` embedded (no HMR);
only `--no-default-features` connects to `devUrl` (`http://127.0.0.1:1420`).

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
| Headless server, remote pairing, or web transport | `cargo test --locked --test gateway` for pairing, CSRF, RPC, SSE, and `/ws/terminal` contracts; drive headless Chromium (desktop `1280×800` and mobile `390×844` touch) against a live `tearoom server serve` for end-to-end UI and real-Agent flows |
| Dispatch decisions | `cargo test --locked --lib collab::dispatch` for the decisions and `make journeys` for the service carrying them out at process level |
| Wakes, Task recovery, the firing envelope, or the Bot guide | `make journeys`; `cargo test --locked --test service known_gap_ -- --ignored` to watch a known gap fail |

### UI and Tauri v2 testing tiers and non-focus-stealing rules

Desktop and web verification follows three layers so routine agent and CI
checks never steal desktop focus while keeping Chromium as the primary UI test
harness:

1. **Tier 1 — Rust IPC, workspace, and gateway contracts (`make app-test`, `cargo test --locked --test gateway`)**:
   uses Tauri v2's `tauri::test::MockRuntime`
   ([`app_commands.rs`](../../app/tests/app_commands.rs)), `axum`/`tower` LAN
   pairing tests ([`app/src/remote/tests.rs`](../../app/src/remote/tests.rs)),
   and headless server tests ([`gateway.rs`](../../tests/gateway.rs))
   covering HTTP RPC, pairing/CSRF, SSE `/api/events`, and `/ws/terminal`
   without spawning a GUI window.
2. **Tier 2 — Headless Chromium for desktop and mobile (`make check-browser` and live `tearoom server`)**:
   Because `app/ui/` shares one frontend over `WorkspaceTransport`
   ([`transport.ts`](../../app/ui/src/ipc/transport.ts)) and the same
   `tearoom::workspace` Rust layer as Tauri, headless Chromium is the
   default harness for both desktop and mobile UI/flow checks:
   - **Controlled UI checks (`make check-browser` / `node scripts/desktop-chat.mjs`)**:
     serves the production `app/dist/` bundle in headless Chromium with
     controlled IPC (covering 760–1920 px desktop layouts now, and narrow
     mobile viewports once Phase 1b mobile layout lands; see
     [remote-servers.md](../architecture/remote-servers.md#proof-plan)). Set
     `TEAROOM_BROWSER_FILTER="<substring>"` for a focused subset; failures
     write a full-page `.png` screenshot and Playwright `.zip` trace under
     `target/browser-tests/`.
   - **Live full-stack & real-Agent checks (Chromium + `tearoom server`)**:
     run `tearoom server serve` against an isolated `TEAROOM_HOME` (local or
     remote host) and drive Playwright Chromium at desktop (`1280×800`) and
     mobile touch (`390×844`, `isMobile: true`, `hasTouch: true`) viewports
     through `#invite` pairing, real Agent turns, SSE live updates, and
     `/ws/terminal` PTY I/O.
3. **Tier 3 — Native Tauri shell & WebView-only acceptance**:
   Reserve Tier 3 strictly for behavior Chromium cannot verify: platform WebView
   differences (`WKWebView`/`WebKitGTK`/`WebView2` clipboard paste and TIFF
   transcoding, physical CJK IME candidate windows, WebKit scroll/layout
   quirks) and desktop-only capabilities disabled in browser mode (`openFiles` /
   Finder open, `localRemoteControl`, native titlebar `data-tauri-drag-region`
   and traffic-light clearance, Tauri `Channel` terminal stream, and signed
   `.app`/`.dmg` packaging). Apple ships no `WKWebView` WebDriver on macOS, so
   bare [Tauri WebDriver (`tauri-driver`)](https://v2.tauri.app/develop/tests/webdriver/)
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

### Visual readback snapshots (`make ui-snapshot`)

Every UI layout, token, or component change should be inspected visually against
rendered screenshots before finishing (`DESIGN.md` Visual Readback):

```bash
make ui-snapshot
make ui-snapshot UI_SNAPSHOT_ARGS="--scene rail --out target/ui-snapshots"
```

[`scripts/ui-snapshot.mjs`](../../scripts/ui-snapshot.mjs) builds `app/dist/`
and renders deterministic mock scenes under `target/ui-snapshots/` (dark/light
Project boards, multi-host rail, Bot Direct Chat, Task Side Peek, collapsed
desktop rail, cropped rails, and mobile navigation drawer) using mixed
long/short names, `Needs you` signals, active Workers, and idle states.
Whenever a UI feature introduces new visual states, update the mock fixture in
[`scripts/ui-snapshot.mjs`](../../scripts/ui-snapshot.mjs) so `make ui-snapshot`
continues to exercise them.

The [evaluation set](../evaluations.md#acceptance-journeys) defines the
separate journeys that require real Agents.

For the next three comparable desktop changes, record minutes from task start
to the first repeatable check, review rounds that require another change, and
occasions when a person must unblock the Agent. Compare medians with comparable
prior changes if records exist. Otherwise, use those first runs as the baseline.
