---
type: architecture
title: Desktop frontend architecture
description: The pnpm, Vite, TypeScript, and React architecture of the Tauri desktop UI, and the cutover that replaced the unbundled vanilla JS renderer.
resource: app/tauri.conf.json
tags: [architecture, desktop, frontend, tauri, typescript, react, vite]
timestamp: 2026-12-13
---

# Desktop frontend architecture

This document owns the architecture of Tearoom's Tauri desktop UI under `app/`:
one pnpm, Vite, TypeScript, and React renderer embedded by Tauri. It also records
the cutover that replaced the unbundled vanilla JS prototype, so the decisions
that shaped it are not rediscovered later. Product behavior stays governed by
[../product.md](../product.md) and [../reference/app.md](../reference/app.md);
the cutover stayed strictly inside the Outside UI layer ([layers.md](layers.md))
and added no entity, Store schema change, or desktop-only backend capability.

## Why the vanilla JS renderer was replaced

The desktop UI began as a small prototype embedded straight from `app/ui/` with
no build step. By the 2026-12-08 cutover it had grown to about 5,200 lines
across 30 untyped ES modules plus hand-bundled vendor scripts. Continuing on
imperative vanilla DOM carried four concrete costs:

1. **Full-tree demolition on every poll:** the old `app/ui/app.js` replaced
   entire DOM subtrees on refresh, forcing brittle focus guards,
   scroll-restoration logic, side-table `Map`/`Set` caches, and a global
   `MutationObserver` to dispose editor instances.
2. **Untyped Rust ↔ UI boundary:** IPC payloads have no static TypeScript
   contract, producing defensive multi-alias field reads (`started_ms ??
   startedMs`, `last_error || lastError`) across views.
3. **Friction adopting mature UI primitives:** integrating TipTap required a
   bespoke esbuild vendor script (`scripts/build-composer.mjs`); layout panes,
   dialogs, and menus were hand-rolled.
4. **No real zero-Node benefit left:** `make app-dev`, `make check-browser`,
   and vendor bundling already require Node.js.

## Stack

The renderer uses Tauri v2's standard static-SPA toolchain with a deliberately
restrained dependency budget:

| Concern | Choice | Rationale |
|---|---|---|
| Package manager | `pnpm` (Corepack / locked `pnpm-lock.yaml`) | Fast, strict lockfile, first-class Tauri support |
| Build tool | `Vite` (static SPA output to `app/dist/`) | Official Tauri v2 recommendation; fast HMR in `tauri dev`, clean static assets for WebView |
| Language | `TypeScript` (`strict: true`, `noUncheckedIndexedAccess: true`) | Static contract across the ~48 Tauri IPC commands and view props |
| UI framework | `React 19` | Declarative DOM reconciliation; first-class ecosystem for all required desktop primitives; highest accuracy for AI-assisted maintenance |
| Styling | CSS with [DESIGN.md](../../DESIGN.md) and shared [desktop tokens](../../app/ui/src/styles/tokens.css) | Single untinted monochrome dark/light theme with tea-green micro-accent for live state and amber for Needs you, backed by `$TEAROOM_HOME/theme.toml`. |
| Editor | `@tiptap/react` (+ Document, Paragraph, Text, HardBreak, History, Placeholder, Mention) | Replaces hand-bundled `vendor/composer.min.js` and manual `MutationObserver` cleanup |
| Pane layout | `react-resizable-panels` | Replaces hand-rolled pointer/keyboard resize formulas while enforcing bounded widths |
| Overlays & menus | `@radix-ui/react-dialog`, `@radix-ui/react-dropdown-menu` | Accessible focus trapping, `Esc` dismissal, focus return, and viewport-safe positioning |
| Terminal | `@xterm/xterm` + `@xterm/addon-fit` | Replaces checked-in `vendor/xterm.min.js` |
| State | Local React state + a single thin store hook (at most `zustand` if needed) | SQLite via Tauri IPC remains the single source of truth; no Redux or client cache framework |

Google Sans Flex supplies the Latin UI type, with platform CJK and other script
fallbacks and system monospace for the terminal and code. Vite packages the
Latin WOFF2 and the SIL Open Font License together for offline use.

### Explicit refusals

- **No SSR meta-framework** (Next.js, Remix, etc.): Tauri serves static assets.
- **No heavy opinionated UI kit** (MUI, Ant Design, Chakra): breaks Tearoom's
  restrained tinted-neutral + micro-accent + amber `Needs you` visual contract.
- **No dual parallel UIs:** per the [clean-break policy](../product.md#clean-break-policy),
  retire the old vanilla JS files and their temporary hosts before merging the cutover.
- **No `tauri-specta` or Rust codegen macros in the initial migration:** define
  explicit TypeScript types in `transport.ts` first; reopen codegen only if
  IPC schema drift becomes a recurring defect.
- **No runtime CDN requests:** preserve the strict offline CSP in
  `app/tauri.conf.json`.

## Directory layout

Rust stays in `app/src/`; the TypeScript/React source lives in `app/ui/`:

```text
app/
  Cargo.toml
  tauri.conf.json          # frontendDist: "./dist", devUrl: "http://127.0.0.1:1420"
  src/                     # unchanged Rust Tauri command handlers
  tests/                   # unchanged Tauri IPC integration tests
  dist/                    # gitignored Vite build output embedded by Tauri
  ui/
    package.json           # pnpm scripts: dev, build, typecheck
    pnpm-lock.yaml
    tsconfig.json
    vite.config.ts         # base: "./", build.outDir: "../dist", server.port: 1420
    index.html
    src/
      main.tsx
      styles/tokens.css    # dark/light CSS custom properties
      ipc/
        types.ts           # typed DTOs matching app/src/ JSON responses
        transport.ts       # Tauri IPC or same-origin browser transport
      state/
        useWorkspace.ts    # polling, selection/route, draft preservation, mutation notice
      components/          # Composer, TerminalDrawer, MediaPreview, Attachments, Reply, LiveDot
      features/
        rail/              # Projects + Bots rail
        projects/          # Project Task Board, filters, Wakes, Project composer
        tasks/             # Task Side Peek, ActiveWorkersBar, Decisions, Activity Timeline, Files
        bots/              # Bot Direct Chat, Bot recovery menu, Bot Settings modal
        settings/          # Appearance, Worker access policy, Runtime & recovery, Workspace path
```

Every source file under `app/ui/src/` must open with a concise two-line module
header and stay within the 300-line production budget (`AGENTS.md`,
`scripts/check-line-budget.sh`).

## Boundary & build-pipeline touchpoints

The cutover had to change every boundary below together so local dev, browser
checks, CI, and release packaging stayed green:

1. **Tauri config (`app/tauri.conf.json`):**
   - Set `build.frontendDist` to `"./dist"`.
   - Set `build.devUrl` to `"http://127.0.0.1:1420"`.
   - Wire `beforeDevCommand` / `beforeBuildCommand` (or `Makefile` targets) so
     `make app-dev` runs Vite HMR alongside the Rust runner and `make app-build`
     builds `app/dist/` before compiling `app/Cargo.toml`.
   - Update `.gitignore` to ignore `app/dist/` and `app/ui/node_modules/`.
   - Keep `.taurignore` ignoring `/app/ui/` and `/app/dist/` during `tauri dev`
     so frontend edits reload via Vite without restarting Rust.
2. **IPC compatibility (`app/ui/src/ipc/transport.ts`):**
   - Preserve exact command names and argument shapes from `app/src/lib.rs`
     (zero Rust IPC renames required).
   - Keep `invoke` and `createChannel` compatible with both Tauri runtime
     globals (`window.__TAURI_INTERNALS__`, `window.__TAURI__`) and the mocked
     globals injected by `scripts/desktop-chat.mjs`.
3. **Browser harness (`scripts/desktop-chat.mjs` & `Makefile`):**
   - `make desktop-chat` builds `app/dist/` and serves it via `startUiServer`
     (extending `scripts/browser-support.mjs` MIME types for `.svg`, `.woff2`,
     `.png` if emitted by Vite).
   - Preserve all existing accessible labels, roles, and stable `name` /
     `aria-label` / `data-*` contracts exercised by `scripts/desktop-chat.mjs`
     so the full Playwright suite acts as the regression oracle across the
     rewrite.
4. **Line budget (`scripts/check-line-budget.sh`):**
   - Include `.ts` and `.tsx` in `FRONTEND`.
   - Scan `app/ui/src` (and `app/ui/index.html`) rather than `node_modules/` or
     generated `app/dist/`.
5. **CI & releases (`.github/workflows/test.yml`, `scripts/release-package.sh`, `Makefile`):**
   - Ensure `pnpm --dir app/ui install --frozen-lockfile && pnpm --dir app/ui build`
     and `pnpm --dir app/ui typecheck` run before `cargo test`/`cargo build` on
     `app/Cargo.toml` in CI (`check` and `browser` jobs) and release builds.
   - Update [../operations/building.md](../operations/building.md) and
     [../reference/app.md](../reference/app.md) with the new build prerequisites.

## Cutover record

The cutover ran in reviewable checkpoints on one branch and now has one Vite
entry and one renderer. During the cutover React mounted the shell around the
remaining imperative feature hosts so the browser suite could run at each
checkpoint; those hosts are gone.

1. **Toolchain:** `app/ui/` moved to `pnpm`, Vite, strict TypeScript, React 19,
   and the typed `transport.ts` / `types.ts` boundary; `Makefile`,
   `app/tauri.conf.json`, `check-line-budget.sh`, and CI followed.
2. **Shell, layout, and navigation:** the shell, token stylesheet, rail, and
   terminal moved to React first. Splitters use `react-resizable-panels` with
   the workspace state that controls the pane lifecycle.
3. **Core surfaces:** Bot Direct Chat (`@tiptap/react` Composer, attachments,
   replies, recovery menu, `session_reset` divider), Project Task Board + Wakes,
   Task Side Peek (active-only Worker bar, Decisions, Activity timeline with
   collapsed diagnostics, Files preview, shared Composer), Settings (Appearance,
   Worker access, Runtime & recovery), and the `@xterm/xterm` Terminal drawer.
4. **Clean break:** the vanilla JS modules, the transition hosts
   (`mountLegacyView`, the composer island), `app/ui/vendor/`, and
   `scripts/build-composer.mjs` were deleted. The browser suite remained the
   regression oracle; one assertion changed because React reconciliation now
   keeps the focused editor and its draft while fresh Task data lands, which the
   old full-subtree rebuild could not do.

## State machine and invariants

The [native quit coordinator](../../app/src/lifecycle.rs) owns window and
process lifetime. While idle, a macOS close hides the window. An exit
request enters confirmation once. Cancel returns to idle. Continuing stops
the desktop endpoint, requests local service shutdown, cleans up terminals
and permits the final exit. Shutdown is best effort. The Worker count falls
back to zero on read failure. The independent server has its own
[process lifetime](remote-servers.md#deployment-boundaries).

After service stop, desktop cleanup requires a workspace identity and
targets that workspace and the global service. A live external session,
another workspace or an unscoped probe keeps the shared daemon running.

Browser pairing and reload read `capabilities.terminal` from the session.
Only an explicit grant exposes terminal actions. A blocked Worker remains
visible with Stop and guidance to use the desktop. Native IPC has terminal
access. Gateway authorization still applies to every request.

The desktop renderer's client-side state machines live in
`app/ui/src/state/useWorkspace.ts`, `app/ui/src/Shell.tsx`, and
`app/ui/src/components/TerminalDrawer.tsx`. Visual and layout rules in
[../../DESIGN.md](../../DESIGN.md) reference this section as the sole source
of truth for UI state transitions.

| Machine | State variables | Event | Guard / Transition |
|---|---|---|---|
| **Workspace sync** (`useWorkspace.ts`) | `sequence`, `pending`, `dirty`, `liveWork` | SSE `change` event | If `pending == true`, set `dirty = true`; on `refresh()` completion, if `dirty && !hidden`, immediately re-run `refresh()` |
| **Route & peek selection** (`useWorkspace.ts`, `Shell.tsx`) | `selection(hostKey, route, taskId)`, `hosts`, `botThreads` | User `select(..., hostKey)` vs background `refresh()` | User `select` synchronously updates `activeHost`, bumps `sequence`, and clears `pending`. Each home also has a read version shared by foreground and background requests. Superseded results are discarded. A failed registry read preserves the last known homes, and older registry responses cannot replace newer ones. Background refreshes use offline backoff and drop cached snapshots on `revoked`/`mismatch`. |
| **Composer submission** (`Composer.tsx`, `ProjectThread.tsx`, `TaskInspector.tsx`) | synchronous submit lock, draft, failed payload, optimistic entries | Submit, write acknowledgement, refresh | Block submission while uploads wait or another submit is active; preserve a failed payload alongside any new draft. Clear the sent attachments on acknowledgement and refresh in the background; reconcile optimistic records by returned sequence and queued entries by returned ID. |
| **Overlay & focus stack** (`Shell.tsx`, `ContextMenu.tsx`, `Select.tsx`, `TerminalDrawer.tsx`) | `modal`, open popovers/menus, `previewFile`, `drawer.open`, `taskId` | `Escape` or outside `pointerdown` | Dismisses strictly outermost layer first (floating menu/popover/confirm/lightbox → `modal` → `previewFile` → `drawer` → `taskId` Side Peek) and restores origin focus. All `DropdownMenu`s run `modal={false}`; `ContextMenu`/`Select` stop outside `pointerdown` propagation; `Shell.tsx` aborts dismissal when any floating overlay is present or target matches `[data-drawer-trigger]`. `TerminalDrawer` passes `Escape` to PTY when focus is in `.xterm-helper-textarea`; inline edit forms intercept `Escape` locally |
| **Terminal attach** (`TerminalDrawer.tsx`) | `session`, `generation`, `attaching`, `terminal`, `viewer` | `show` / `hide` / 2.5s `refresh` | `attaching` guards per-`generation` attach so slow connections never queue duplicate `openTerminal` handshakes. Browser handles are returned after the server confirms attachment. A live terminal clears the empty message. `hide` increments `generation` and disposes the viewer immediately. Clipboard reads write only to the viewer that requested them. |
| **Bot settings** (`BotSettingsModal.tsx`, `BotSchedulesModal.tsx`) | originating `hostKey`, loaded form | Open, load, save | Read and write through the originating home. The settings form mounts after its role and Agent data load, so a delayed response cannot replace edits. |

Invariants:
- **I-UI-1 (Liveness):** An SSE change notification arriving while `refresh()` is in flight is never dropped; `dirty` guarantees a follow-up sync without waiting for the 30 s remote fallback poll.
- **I-UI-2 (Safety):** Stale foreground, background, and registry responses never clobber a newer user navigation, settings switch, host switch, or newly opened Task Side Peek. An unavailable home never redirects writes to another deployment. A failed registry read preserves the active home. Bot settings and schedules retain their originating home for mutations.
- **I-UI-3 (Safety):** At most one live `TerminalHandle` and at most one in-flight `openTerminal` handshake exist per `TerminalDrawer` generation. Clipboard input cannot reach a replacement viewer.
- **I-UI-4 (Safety):** Overlay dismissal (`Escape` / outside click) never skips layers, pre-closes an open drawer when clicking a `[data-drawer-trigger]` control, steals `Escape` from an active xterm PTY or inline edit form, or strands keyboard focus inside a hidden pane.
- **I-UI-5 (Safety):** A second submit cannot race an in-flight write, and a failed write does not overwrite a newly typed draft. A refresh failure does not turn an acknowledged write into a retry.

## Acceptance

The cutover is complete and stays complete only while all of the following pass:

- `pnpm --dir app/ui typecheck` passes with zero errors under `strict: true`.
- `pnpm --dir app/ui build` emits a self-contained offline bundle in `app/dist/`.
- `make check` passes (`fmt`, `vet`, Rust tests, `app-test`, `journeys`, E1/E2,
  `check-evals`, `line-budget`, `docs`, `release-test`).
- `make check-browser` passes all existing desktop scenarios against `app/dist/`
  with zero page errors across desktop and minimum widths.
- Manual smoke check in `make app-dev` verifies native macOS overlay titlebar,
  live Terminal attach/detach, real CJK IME input in the TipTap composer, and
  Workspace Settings recovery controls (recorded in
  [../evaluations.md](../evaluations.md)).

The current verification results, including partial native WebView evidence,
are recorded in [evaluations.md](../evaluations.md#hand-run-evidence). The
remaining native window checks are tracked in
[status.md](status.md#known-open-gaps).
