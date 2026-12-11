# DESIGN.md

Visual and layout contract for Tearoom's desktop UI (`app/ui/`).

## Scope & Single Source of Truth

- **Visual & layout contract:** This file owns the aesthetic thesis, token semantics, surface hierarchy, spacing rhythm, alignment grids, component guardrails, and visual refusals for `app/ui/`.
- **Token values:** [app/ui/src/styles/tokens.css](app/ui/src/styles/tokens.css) is the sole authoritative source for raw CSS custom property values (colors, type stacks, spacing, radii, shadows, and layout track dimensions). Reference token names here; never duplicate raw hex values that can drift.
- **Behavior, architecture & state machines:** Product behavior is governed by [docs/reference/app.md](docs/reference/app.md); desktop renderer architecture, dependency boundaries, and app-level UI state machines (workspace sync, route/peek selection, overlay/focus stack, and terminal drawer lifecycle) live in [docs/architecture/desktop-frontend.md](docs/architecture/desktop-frontend.md#state-machine-and-invariants). Visual changes must respect those invariants rather than duplicating state rules here.

## Aesthetic Thesis

Tearoom is a calm, high-signal, low-noise workspace instrument built on the **95% neutral / 5% micro-accent** principle. Both dark and light appearances pair clean, untinted monochrome surfaces (a subtly recessed navigation rail behind the main canvas) with scannable typography, crisp hairline structure, and unambiguous alignment over decorative chrome. Primary buttons remain high-contrast neutral ink/white (`--btn-primary-bg`), restrained steel-blue micro-accent (`--accent`) marks active work, links, focus rings, and the teacup brand sparkle (with optional `[dark]` / `[light]` overrides in `$TEAROOM_HOME/theme.toml`), and amber (`--warn`) remains strictly reserved for moments that genuinely require human attention (`Needs you`).

## Occam's Razor (Default to Removal)

Do not add a visual element unless removing it loses necessary meaning or an immediate action. Every UI decision defaults to subtraction:

1. **One fact, one place:** Never restate the same status, count, or identity across a header pill, group heading, row badge, and secondary label simultaneously.
2. **Peer symmetry over lone ornaments:** Sibling items in the same rail, list, or toolbar share one visual grammar. Never attach an icon, dot, or badge to a single item whose peers carry none — drop the lone ornament rather than decorating peers to match.
3. **Rest state is silent:** Idle, zero, cold, and normal states render nothing — no `0` badges, no `Idle`/`Normal` pills, no empty metadata strips. Surface chrome only when work is actively advancing or needs human attention.
4. **Typography and alignment before boxes and pills:** Prefer bare text, whitespace, and `1px` hairlines over bordered pills, icon wells, and nested cards. Reserve pills for live status or interactive tokens that genuinely need a boundary.
5. **Subtract before adding:** Before introducing a new control, badge, or section, check what existing element can carry it or be removed. Every addition must leave net visual noise lower or explicitly justified.

## Token Semantics

### Surfaces & Borders
- `--bg`: Primary main canvas background (Project Board, Bot Direct Chat, Settings).
- `--rail-bg`: Subtle tonal step separating the left navigation rail from the main canvas.
- `--sheet-bg`: Surface for right-hand auxiliary panels (`Task Side Peek`, `Terminal / File Drawer`).
- `--surface`: Elevated controls, input frames, cards, and popovers/menus.
- `--surface-subtle`: Quiet fills for pill tracks, inline code, and icon wells.
- `--hover` / `--active-tint`: Subtle interactive state shifts; active selection uses a clean filled tint without heavy accent borders.
- `--border` / `--border-strong`: Hairline (`1px`) structural dividers and focused control outlines.

### Ink & Semantic Accents
- `--ink`: Primary titles, body copy, and active controls.
- `--muted`: Secondary labels, descriptions, inactive navigation items, and metadata.
- `--faint`: Quietest metadata (timestamps, section labels, counters, column headers).
- `--btn-primary-bg` / `--btn-primary-hover` / `--btn-primary-ink`: High-contrast neutral ink/ivory primary buttons (never saturated color fills).
- `--accent` / `--accent-soft`: Restrained steel-blue micro-accent for focus rings, inline Task/reply links, active-worker indicators (`.live-dot.is-working` and subtle 4% strip tint), and the brand teacup sparkle (with optional `[dark]` / `[light]` token overrides in `$TEAROOM_HOME/theme.toml`).
- `--warn` / `--warn-bg`: **Strictly reserved for `Needs you` states** (open Decisions, blocked/error terminals, attention badges, and attention counts).
- `--ok`: Live ready / passed status indicators.
- `--danger` / `--danger-bg`: Destructive actions, errors, and failed states.

### Typography
- **UI Sans:** `--font-sans` (`Google Sans Flex` Latin WOFF2 with platform CJK and system UI fallbacks). Bold/semibold titles (`--text-lg` / `--text-xl`, tight negative tracking) establish hierarchy against quiet metadata (`--text-xs` / `--text-2xs`).
- **Monospace & Numeric:** `--font-mono` for `#number` task IDs, CLI paths, terminal contexts, and diagnostic logs. Use `font-variant-numeric: tabular-nums` on all counters, elapsed timers, and relative timestamps so columns never jitter.

### Elevation & Radii
- Flat surfaces separated by `1px` hairlines (`--border`) are the default.
- `--shadow-md` and `--shadow-sheet` are strictly for floating overlays (menus, modals, lightbox, right-hand overlay sheets).
- Radii follow `--radius-sm` (compact controls/tags), `--radius-md` (rows/buttons/inputs), `--radius-lg` (cards/composer), and `--radius-xl` (modals).

## Spacing, Rhythm & Alignment Rules

All spacing derives from the 4px scale (`--space-1` through `--space-8`). Every pane, list, and form aligns to explicit shared axes rather than ad-hoc nested padding.

### 1. Pane Topbar Alignment
- `.f6-head` (main workspace), `.peek-bar` (Task Side Peek), and `.drawer-head` (terminal/file overlay drawer) are locked to `height: var(--topbar-h)` (`56px`) with `padding-block: 0` and `align-items: center`. Their `1px` bottom hairline must form a continuous horizontal line across the workspace and overlay sheets without squeezing the main canvas.
- `.room-title` uses `line-height: 1.2` so titles never stretch `.f6-head` past `--topbar-h`.
- `.rail-head` preserves `40px` top clearance (`padding: 40px calc(var(--rail-inset) + var(--space-3)) var(--space-3)`) below macOS `titleBarStyle: "Overlay"` traffic lights while aligning its brand text to the rail's left axis.

### 2. Left Rail Axis & Vertical Rhythm
- All leading glyphs, monograms, and section labels in the left rail share a **`20px` left axis**: `--rail-inset` (`8px`) on `.rail-scroll` and `.rail-footer`, plus `--space-3` (`12px`) horizontal padding on `.rail-group-head`, `.rail-item`, and `.rail-bot-item`.
- `.rail-head` uses `calc(var(--rail-inset) + var(--space-3))` horizontal padding so `Tearoom`, `PROJECTS`, project icons, `BOTS`, bot avatars, and the `Settings` icon align along the `20px` guide, while Project titles, Bot names, and `Settings` label share the aligned `46px` text axis (`18px` leading slot + `--space-2` gap).
- `PROJECTS` sits at the top of `#rail-scroll`, while `BOTS` is anchored above `Settings` (`margin-top: auto; padding-top: var(--space-3); border-top: 1px solid var(--border)` on `.rail-bots-section`) so Bots sit near Settings at the bottom of the rail. Only `Settings` stays pinned in `.rail-footer`.
- Section `+` triggers (`.rail-add`), Project counters, and Bot live dots share the aligned right control slot inside `--space-3` row padding without hugging or clipping the rail edge.
- The shared `24×24`, `1.8`-stroke icon system in [app/ui/src/components/Icon.tsx](app/ui/src/components/Icon.tsx) unifies left-rail entries (`project`, Bot monograms, `settings`), Settings sub-navigation (`settings`, `phone`, `cpu`, `pulse`), and action menus (`terminal`, `clock`, `settings`, `plus`, `reset`).

### 3. Canvas Content Axis & Interactive Row Bleed
- All primary content edges inside `.f6-canvas` (header title/actions, filter bar, group titles, Bot Direct Chat transcript, and composer dock) align strictly to `[0 .. 100%]` inside `--canvas-px` horizontal padding.
- In Bot Direct Chat, `.thread-records` renders before `.thread-minimap` so messages align flush at `0px` with the Bot header and composer dock; `.thread-minimap` appears only on scrollable threads with 6+ turns as minimal hairline ticks on the right edge and opens `.minimap-popover` leftward (`right: calc(100% + var(--space-2))`).
- Interactive full-width rows (`.task-row`, `.group-more`) use negative horizontal bleed (`--row-bleed: var(--space-3)`) via `margin-inline: calc(-1 * var(--row-bleed))` and `width: calc(100% + 2 * var(--row-bleed))` with matching `--row-bleed` horizontal padding. Hover and selected fills breathe outward without indenting content off the canvas grid.
- `.settings-nav` offsets left by `-var(--space-3)` on desktop so `.settings-nav-item` text (`padding: var(--space-2) var(--space-3)`) aligns flush with the `Settings` heading at `0px`, and `.settings-row` pairs left-aligned labels/descriptions (`.settings-row-info`) with a unified `300px` right control column (`.settings-row-control`).

### 4. Project Task Board Grid
- `.task-filters` uses quiet `28px` ghost controls (subtle/transparent borders until hover or focus). All select controls use the shared Tearoom `Select` component (`.select-trigger` + top-layer `.menu-panel.floating-menu.select-menu`) so dropdowns, `⋯` menus, and right-click context menus share one consistent visual grammar across platforms.
- Group headers (`NEEDS YOU`, `IN PROGRESS`, `WAITING`, `TO DO`, `DONE`, `CANCELED`) structure the board directly without a redundant `Task / Status` column header bar.
- `.task-row` uses a 3-column grid: `grid-template-columns: var(--board-glyph-col) minmax(0, 1fr) var(--board-status-col)` with `gap: var(--space-3)`.
- Column 1 (`--board-glyph-col`: `18px`) holds a bare, crisp 18px status glyph/dot with a transparent background (no circular background well).
- Column 3 (`--board-status-col`: `168px`) right-aligns `.task-row-side` (`justify-items: end; text-align: right;`) flush to `100%`. Outside `NEEDS YOU`, rows omit the group's own status text and show only `@assignee · Just now` or active worker state.
- `.group-title` uses zero horizontal padding so group titles align at `0px` with the Project title, Filter bar, and glyph edge, while the disclosure chevron aligns at `100%`.
- `.group-more` indents its label to `calc(var(--row-bleed) + var(--board-glyph-col) + var(--space-3))` so `Show N more` aligns directly beneath task titles.

### 5. Task Side Peek Key-Value Axis
- `.task-meta-strip` (`Status`, `Assigned`, and custom `Workspace` when bound) and `.task-overview` (`Goal`) share `grid-template-columns: var(--meta-label-w) minmax(0, 1fr)` (`72px` label column + `--space-3` column gap).
- Labels in column 1 share unified typography (`--text-xs`, weight `500`, `--faint`); values in column 2 (selects, wrapped assignee pills, `+ Assign`, goal, and progress) stay strictly in column 2 without colliding empty labels.
- `.task-bot-sessions` surfaces live, unread, or attention-needing Task Bot side-threads in a compact hairline strip (amber strictly on `is-needs`); idle/cold tasks remain uncluttered, with session actions accessible in the Task `⋯` menu.
- `.task-tabs` sits on a full-width bottom hairline (`border-bottom: 1px solid var(--border)`) separating task metadata from `Activity`, `Workers`, and `Files`, using `--active-tint` / `--ink` for the selected tab.

### Motion & Loading
- **Tokens & stylesheet:** `--ease-out` (`cubic-bezier(0.16, 1, 0.3, 1)`) governs entrances (sheets, modals, floating menus, popovers, incoming messages) across `--dur-fast` (`120ms`), `--dur-base` (`180ms`), and `--dur-slow` (`260ms`); `--ease-in-out` governs state shifts and calm breathing loops. Shared motion, indicator, and loading rules live in [app/ui/src/styles/motion.css](app/ui/src/styles/motion.css).
- **Icons & status indicators:** Controls, status glyphs, disclosure chevrons, rail items, Settings sub-navigation, action menus, and terminal triggers use the `24×24`, `1.8`-stroke rounded SVG set in [app/ui/src/components/Icon.tsx](app/ui/src/components/Icon.tsx) (and matching `--select-chevron` tokens for native `<select>` elements) rather than raw text/ASCII glyphs (`×`, `>_`, `›`, `▸`). Live and settled status dots share the single `.live-dot` system across the rail, board, tabs, Worker rows, and settings.
- **Calm loading indicators:** Never use expanding radar-ping rings (`scale(2+)`) or linear top-edge gradient sweep bars. Active working states use a restrained halo-ring breathing on `.live-dot.is-working` (a `1.5px→4px` accent ring with a slight opacity dip, never a `scale` transform), a hollow accent ring for waking/launching, a static hollow faint ring for idle or paused Tasks, a staggered 3-dot pulse (`.working-dots`) paired with a calm multi-step live activity stream (`.activity-stream`, with a subtle accent caret typewriter reveal on the latest step) inside active working cards and Worker rows, calm opacity-breathing monochrome skeleton bars (`.loading-skeleton`) for async threads/timelines, and a smooth linear `1.8`-stroke SVG spinner (`.spin-icon`) for inline actions, uploads, pairing, and terminal connection.
- **Reduced motion:** Every keyframe animation is wrapped in `@media (prefers-reduced-motion: no-preference)` so `prefers-reduced-motion: reduce` disables motion cleanly while preserving static state highlights.

## Component Guardrails & Explicit Refusals

- **No decorative gradients, rainbow avatars, or colored button blocks:** Primary buttons, rails, Bot avatars, and headers stay within the restrained tinted-neutral surface palette (`--btn-primary-bg`, `--surface`, `--hover`); never introduce decorative gradients, multi-color Bot rainbows, or large saturated brand blocks.
- **No heavy card-in-card nesting:** Lists and task groups use `1px` hairlines (`--border`) instead of boxed drop-shadow cards.
- **No ad-hoc pixel spacing:** Use `--space-*` and layout tokens from `tokens.css`; never invent one-off margins or paddings that break shared axes.
- **No nested unaligned paddings:** Never pad a header differently from the rows beneath it; column headers and row cells must share the same grid tracks and edges.
- **No amber outside `Needs you`:** Do not use `--warn` or `--warn-bg` for normal running states, counts, or decorative badges.
- **No redundant chrome or lone ornaments:** Reject duplicated status labels/counters, zero/idle badges, and one-off icons on a single peer inside a text-only list.
