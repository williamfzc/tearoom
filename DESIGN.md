# DESIGN.md

Visual and layout contract for Tearoom's desktop UI (`app/ui/`).

## Scope & Single Source of Truth

- **Visual & layout contract:** This file owns the aesthetic thesis, token semantics, surface hierarchy, spacing rhythm, alignment grids, component guardrails, and visual refusals for `app/ui/`.
- **Token values:** [app/ui/src/styles/tokens.css](app/ui/src/styles/tokens.css) is the sole authoritative source for raw CSS custom property values (colors, type stacks, spacing, radii, shadows, and layout track dimensions). Reference token names here; never duplicate raw hex values that can drift.
- **Behavior, architecture & state machines:** Product behavior is governed by [docs/reference/app.md](docs/reference/app.md); desktop renderer architecture, dependency boundaries, and app-level UI state machines (workspace sync, route/peek selection, overlay/focus stack, and terminal drawer lifecycle) live in [docs/architecture/desktop-frontend.md](docs/architecture/desktop-frontend.md#state-machine-and-invariants). Visual changes must respect those invariants rather than duplicating state rules here.

## Aesthetic Thesis

Tearoom is a calm, high-signal, low-noise workspace instrument built on the **95% neutral / 5% micro-accent** principle. Both dark and light appearances pair clean, untinted monochrome surfaces (a subtly recessed navigation rail behind the main canvas) with scannable typography, crisp hairline structure, and unambiguous alignment over decorative chrome. Primary buttons remain high-contrast neutral ink/white (`--btn-primary-bg`), active work and loading states stay within the monochrome neutral palette (`--ink`, `--muted`, `--surface-subtle`, `--border-strong`), restrained tea-green micro-accent (`--accent`) marks interactive links, focus rings, and the teacup brand accent (with optional `[dark]` / `[light]` overrides in `$TEAROOM_HOME/theme.toml`), and amber (`--warn`) remains strictly reserved for moments that genuinely require human attention (`Needs you`).

## Occam's Razor (Default to Removal)

Do not add a visual element unless removing it loses necessary meaning or an immediate action. Every UI decision defaults to subtraction:

1. **One fact, one place:** Never restate the same status, count, or identity across a header pill, group heading, row badge, and secondary label simultaneously.
2. **Peer symmetry over lone ornaments:** Sibling items in the same rail, list, or toolbar share one visual grammar. Never attach an icon, dot, or badge to a single item whose peers carry none — drop the lone ornament rather than decorating peers to match.
3. **Rest state is silent:** Idle, zero, cold, and normal states render nothing — no `0` badges, no `Idle`/`Normal` pills, no empty metadata strips. Surface chrome only when work is actively advancing or needs human attention.
4. **Typography and alignment before boxes and pills:** Prefer bare text, whitespace, and `1px` hairlines over bordered pills, icon wells, and nested cards. Reserve pills for live status or interactive tokens that genuinely need a boundary.
5. **Subtract before adding:** Before introducing a new control, badge, or section, check what existing element can carry it or be removed. Every addition must leave net visual noise lower or explicitly justified.

## Progressive Disclosure (Reveal on Intent)

Keep the resting canvas quiet so human attention stays on content, active work, and `Needs you` signals. Secondary and auxiliary controls stay out of sight at rest and appear naturally when the user expresses intent:

1. **Reveal on hover or focus, never at rest:** Secondary row, pill, and section controls — rail group `+` triggers, Project tree fold chevrons, future desktop sidebar collapse controls (resting at `opacity: 0` inside `.rail-head` and revealing on `.rail:hover` / `:focus-within`, with a quiet docked or edge-triggered expand control when collapsed), queued-message actions (`Send now`, `Edit`, `Remove`), tab close buttons, message/timeline reply triggers, attachment remove buttons, and Task metadata edit/remove actions (`×`, `+ Assign`, `+ Tag`, Workspace `Edit` when clicking the path opens the folder) — rest at `opacity: 0` and reveal on container `:hover`, `:focus-within`, control `:focus-visible`, or open menu state (`[aria-expanded="true"]`, `[data-state="open"]`) via `transition: opacity var(--dur-fast) var(--ease-out)`.
2. **Zero layout shift:** Reserve the control's layout slot at rest. Never toggle `display: none` or collapse width on hover, and never use `visibility: hidden` on focusable buttons (which blocks keyboard `Tab` entry).
3. **Never hide primary focus or escape hatches:** Titles, body copy, `Needs you` amber signals and recovery buttons, active selection states, live status indicators, primary submit/CTA buttons, running `Stop` controls, drawer/modal close buttons, and collapsed-group disclosure chevrons (`details:not([open])`) remain permanently visible.
4. **Empty states stay actionable:** Creation triggers (`+` on empty rail groups, `+ Assign` when unassigned, `+ Tag` when untagged) stay visible when their container holds zero items.
5. **Touch and keyboard parity:** Every hover-revealed control must reveal on `:focus-within` / `:focus-visible` for keyboard users and restore visibility under `@media (hover: none), (pointer: coarse)` for touch devices.

## Direct Manipulation (Click the Thing, Not a Separate Button)

When an on-screen object or live status strip already represents an entity, active run, or destination, clicking that object itself is the primary action. Never place a separate proxy button (`Terminal`, `>_`, `Open`, `Edit`) next to an interactive object just to open or edit it.

1. **The object is the trigger:** Live status strips (`@bot is working…` in `.working-strip`), active session rows (`TaskBotThreads`, running `TaskWorkers` bodies, running `Wake` rows/cards/strips), bound resource paths (`TaskWorkspace`), and editable headings/descriptions (Project title/description, Task title) act directly when clicked — opening the corresponding terminal, folder, or inline editor without an adjacent proxy button.
2. **Idle and empty states keep quiet secondary entry points:** Because live strips disappear at rest (`Rest state is silent`), every direct-manipulation target that can become absent at rest must keep a predictable low-noise fallback in the owning `⋯` menu or context menu (e.g., `Open terminal` in the Bot `⋯` menu and rail context menu; `Set workspace…` / `Add description` when empty).
3. **Never disguise destructive or side-effecting actions as row clicks:** `Stop`, `Cancel`, `Delete`, `Remove`, `Fresh restart`, and `Send now` remain explicit, separate sibling controls (never nested inside the row `<button>`). Multi-choice `Needs you` recovery banners keep explicit action buttons; single-action `Needs you` strips may be whole-row clickable or keep a permanently visible explicit action button (`Open terminal`).
4. **Preserve text selection in prose and logs:** Message transcripts, timeline bodies, and diagnostic `<pre>` blocks exist to be read and copied; never turn them into whole-block click triggers.
5. **Unmistakable affordance, accessibility, and overlay parity:** Every direct-manipulation target uses a native `<button type="button">` (never a clickable `<div>`) with `cursor: pointer`, `:hover` surface/border feedback, `:focus-visible` ring, clear `aria-label`/`title`, and — when opening a drawer — `data-drawer-trigger` (preserving I-UI-4 overlay dismissal). For non-obvious destinations (such as clicking a working strip to open a terminal), reveal a subtle decorative trailing cue (`aria-hidden="true"`, e.g. a quiet `terminal` icon) on hover/focus without layout shift, and keep it visible under `@media (hover: none), (pointer: coarse)`.

## Contextual Action Morphing (Reuse the Action Slot)

When one primary control represents the next action for the same object, reuse its stable location as context changes instead of adding another control elsewhere. Morph only when the actions are mutually exclusive for the user's current intent; keep independent or simultaneously useful actions separately available.

1. **Keep the slot stable and the action explicit:** Preserve position and hit area while changing the icon, accessible name, tooltip, and visual treatment to match the action. Do not rely on color or animation alone. Keep focus and keyboard access predictable as the action changes.
2. **Protect intent and escape:** A running Bot with an empty direct-chat composer exposes `Stop` in the primary action slot. A draft exposes the applicable send action and keeps a clearly discoverable, keyboard-accessible `Stop` visible nearby. Stopping must not submit or discard a draft.
3. **Do not conceal meaningful choices:** Queue and Follow-up remain accessible as distinct intents when both are available. Never morph an action during activation or silently turn a submit shortcut into `Stop`. Pending, unavailable, and failed states communicate status and recovery.
4. **Do not merge unrelated or unsafe actions:** Keep destructive actions explicit and separate from object clicks; retain distinct controls when both can be needed together or have different targets. Preserve required confirmation and validation.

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
- `--accent` / `--accent-soft`: Restrained tea-green micro-accent for focus rings, inline Task/reply links, and the brand teacup accent (with optional `[dark]` / `[light]` token overrides in `$TEAROOM_HOME/theme.toml`). Active working and loading states stay strictly monochrome neutral (`--ink` / `--muted`).
- `--warn` / `--warn-bg`: **Strictly reserved for `Needs you` states** (open Decisions, blocked/error terminals, attention badges, and attention counts).
- `--ok`: Live ready / passed status indicators.
- `--danger` / `--danger-bg`: Destructive actions, errors, and failed states.

### Typography
- **UI Sans:** `--font-sans` (`Google Sans Flex` Latin WOFF2 with platform CJK and system UI fallbacks). Bold/semibold titles (`--text-lg` / `--text-xl`, tight negative tracking) establish hierarchy against quiet metadata (`--text-xs` / `--text-2xs`).
- **Monospace & Numeric:** `--font-mono` for `#number` task IDs, CLI paths, terminal contexts, and diagnostic logs. Use `font-variant-numeric: tabular-nums` on all counters, elapsed timers, and relative timestamps so columns never jitter.
- **Measure & Wrapping:** UI descriptions, helper text, errors, and empty-state copy cap at `--measure-ui` (`52ch`) with `overflow-wrap: break-word; text-wrap: pretty;`; long-form Bot replies and attention copy cap at `--measure-prose` (`72ch`) for readable line length while leaving code blocks full-width. Natural prose uses `overflow-wrap: break-word` (never mid-word `anywhere`), while file paths, URLs, invite links, and CLI commands use `overflow-wrap: anywhere` or single-line ellipsis (`min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap`). Keep per-field helper text to a single concise line.

### Elevation & Radii
- Flat surfaces separated by `1px` hairlines (`--border`) are the default.
- `--shadow-md` and `--shadow-sheet` are strictly for floating overlays (menus, modals, lightbox, right-hand overlay sheets).
- Radii follow `--radius-sm` (compact controls/tags), `--radius-md` (rows/buttons/inputs), `--radius-lg` (cards/composer), and `--radius-xl` (modals).

## Spacing, Rhythm & Alignment Rules

All spacing derives from the 4px scale (`--space-1` through `--space-8`). Every pane, list, and form aligns to explicit shared axes rather than ad-hoc nested padding.

### 1. Pane Topbar Alignment
- `.f6-head` (main workspace), `.peek-bar` (Task Side Peek), and `.drawer-head` (terminal/file overlay drawer) are locked to `height: var(--topbar-h)` (`56px`) with `padding-block: 0` and `align-items: center`. Their `1px` bottom hairline must form a continuous horizontal line across the workspace and overlay sheets without squeezing the main canvas.
- Right-hand overlay sheets anchor high-frequency dismissal (`×`) on the left, spaced `>= 12px` from the left border to clear the `4px` `.sheet-resize` hit zone, and isolate lower-frequency or destructive actions on the right: `.peek-bar` renders `[ × Close Task ] [ Project · #N ]` on the left and `[ ⋯ Task menu ]` on the right; `.drawer-head` renders `[ × Close ] [ Expand/Collapse ] [ Title (flex: 1) ]` on the left and `[ Status / Stop ]` or `[ Open folder ]` on the right. On narrow macOS desktop windows (`<= 760px`), both `.drawer-head` and `.side-peek.peek-overlay .peek-bar` add `padding-left: 84px` to clear native traffic lights.
- `.room-title` uses `line-height: 1.2` so titles never stretch `.f6-head` past `--topbar-h`.
- `.rail-head` preserves `40px` top clearance (`padding: 40px calc(var(--rail-inset) + var(--space-3)) var(--space-3)`) below macOS `titleBarStyle: "Overlay"` traffic lights while aligning its brand text to the rail's left axis.

### 2. Left Rail Axis & Vertical Rhythm
- All leading glyphs, monograms, and section labels in the left rail share a **`20px` left axis**: `--rail-inset` (`8px`) on `.rail-scroll` and `.rail-footer`, plus `--space-3` (`12px`) horizontal padding on `.rail-group-head`, `.rail-item`, and `.rail-bot-item`.
- `.rail-head` uses `calc(var(--rail-inset) + var(--space-3))` horizontal padding so `Tearoom`, `BOTS`, bot avatars, `PROJECTS`, project icons, and the `Settings` icon align along the `20px` guide, while Bot names, Project titles, and `Settings` label share the aligned `46px` text axis (`18px` leading slot + `--space-2` gap).
- `BOTS` sits at the top of `#rail-scroll`, followed immediately by `PROJECTS` (both `.rail-group`, separated by `padding-top: var(--space-3); border-top: 1px solid var(--border)` on `.rail-group + .rail-group`) so high-frequency Bot direct chats lead the rail while Projects flow naturally beneath them. Only `Settings` stays pinned in `.rail-footer`.
- Section `+` triggers (`.rail-add`), Project counters, and Bot live indicators share the aligned right control slot inside `--space-3` row padding without hugging or clipping the rail edge.
- **Single-focus & single-indicator rail rows:** Amber (`--warn`) is the sole colored focus across the rail and board, strictly reserved for `Needs you`. Every rail row carries at most one status indicator — never a paired dot and spinner: `Needs you` renders a single amber dot (plus amber count on Project rows), active `Working` renders a single restrained neutral `spin-icon` (in the leading `12px` `.rail-task-indicator` slot on Task rows, the trailing `.rail-bot-indicators` slot on Bot rows, and paired with a quiet `--muted` working-task count on collapsed Project rows). Expanded Project rows hide the aggregate working spinner while their Tasks are visible; needs indicators and counts remain. Resting Task status glyphs distinguish in-progress from todo without breathing motion. Parent Project counters count items needing attention or actively advancing Tasks, not raw Worker count.
- The shared `24×24`, `1.8`-stroke icon system in [app/ui/src/components/Icon.tsx](app/ui/src/components/Icon.tsx) unifies left-rail entries (`project`, `settings`), Settings sub-navigation (`settings`, `phone`, `cpu`, `pulse`), and action menus (`terminal`, `clock`, `settings`, `plus`, `reset`). Bot avatars across the rail (`18px`), task timeline (`22px`), and direct-chat empty state (`44px`) use the deterministic matte-pebble micro-face SVG in [app/ui/src/components/BotAvatar.tsx](app/ui/src/components/BotAvatar.tsx).

### 3. Canvas Content Axis & Interactive Row Bleed
- All primary content edges inside `.f6-canvas` (header title/actions, filter bar, group titles, Bot Direct Chat transcript, and composer dock) align strictly to `[0 .. 100%]` inside `--canvas-px` horizontal padding.
- In Bot Direct Chat, `.thread-records` renders before `.thread-minimap` so messages align flush at `0px` with the Bot header and composer dock; `.thread-minimap` appears only on scrollable threads with 6+ turns as minimal hairline ticks on the right edge and opens `.minimap-popover` leftward (`right: calc(100% + var(--space-2))`).
- **Working status strip & Composer Queue Tray:** Active Bot execution renders as a borderless single-line clickable `.working-strip` button (`data-drawer-trigger`) docked at the top of `.composer-dock` (monochrome `spin-icon` + `@bot is working` + single-line truncated latest activity + subtle hover-revealed `terminal` cue), serving as the primary running-state terminal trigger while the Bot header drops any permanent `Terminal` button (idle fallback lives in the Bot `⋯` menu and rail context menu). Pending queued messages render in `.composer-queue-tray` directly above `.project-composer` and `.task-comment-form` (silent when empty), sharing the composer width axis with seamless rounded top-join, monochrome ghost actions (`Send now`, `Edit`, `Remove`), and a quiet `Resume` control when paused.
- Interactive full-width rows (`.task-row`, `.group-more`) use negative horizontal bleed (`--row-bleed: var(--space-3)`) via `margin-inline: calc(-1 * var(--row-bleed))` and `width: calc(100% + 2 * var(--row-bleed))` with matching `--row-bleed` horizontal padding. Hover and selected fills breathe outward without indenting content off the canvas grid.
- `.settings-nav` offsets left by `-var(--space-3)` on desktop so `.settings-nav-item` text (`padding: var(--space-2) var(--space-3)`) aligns flush with the `Settings` heading at `0px`. Every Settings section opens with `h2.settings-section-title`, pairs left-aligned labels/descriptions (`.settings-row-info`) with a unified `320px` right control column (`--settings-control-w`, `align-items: start`), and places secondary panels (QR pairing, custom HTTPS, runtime diagnostics) inside `.settings-subpanel` without ad-hoc inline styles. Settings responsiveness uses CSS Container Queries (`@container settings-page (max-width: 700px)` for top nav collapse and `@container settings-pane (max-width: 540px)` for single-column row stacking) rather than viewport media queries so a wide left rail never squeezes row descriptions into narrow columns.
- **Modal & Form Action Bars:** All modal, confirmation, and inline edit action bars (`.modal-actions`, `.confirm-actions`, `.decision-actions`) right-align buttons (`justify-content: flex-end`) in `[Cancel] [Primary]` order. Destructive actions (e.g. `Delete Bot`, `Reset to auto`) isolate to the far left via `.modal-actions-start` (`margin-right: auto`).

### 4. Project Task Board Grid
- `.task-filters` uses quiet `28px` ghost controls (subtle/transparent borders until hover or focus). All select controls use the shared Tearoom `Select` component (`.select-trigger` + top-layer `.menu-panel.floating-menu.select-menu`) so dropdowns, `⋯` menus, and right-click context menus share one consistent visual grammar across platforms.
- Group headers (`NEEDS YOU`, `IN PROGRESS`, `WAITING`, `TO DO`, `DONE`, `CANCELED`) structure the board directly without a redundant `Task / Status` column header bar.
- `.task-row` uses a 3-column grid: `grid-template-columns: var(--board-glyph-col) minmax(0, 1fr) var(--board-status-col)` with `gap: var(--space-3)`.
- Column 1 (`--board-glyph-col`: `18px`) holds a bare, crisp 18px status glyph/dot with a transparent background (no circular background well).
- Column 3 (`--board-status-col`: `168px`) right-aligns `.task-row-side` (`justify-items: end; text-align: right;`) flush to `100%`. Each row pairs a compact Bot avatar stack (`BotAvatarStack` from [app/ui/src/components/BotAvatar.tsx](app/ui/src/components/BotAvatar.tsx)) with its live status or relative time: `NEEDS YOU` shows the asking/assigned Bot in amber `needs` state beside the badge, active advancing Tasks show working Bot avatars plus a tabular `×N` Worker count chip when `N > 1` beside live progress, and resting rows show quiet idle avatars beside relative time. Expanded active/needs Task rows in the left rail mirror this with a single trailing `15px` Bot avatar (and `×N` when `N > 1`).
- `.group-title` uses zero horizontal padding so group titles align at `0px` with the Project title, Filter bar, and glyph edge, while the disclosure chevron aligns at `100%`.
- `.group-more` indents its label to `calc(var(--row-bleed) + var(--board-glyph-col) + var(--space-3))` so `Show N more` aligns directly beneath task titles.

### 5. Task Side Peek Key-Value Axis
- Static task metadata stays grouped together above dynamic strips in one vertical flow: title → `.task-meta-strip` (`Status`, `Assigned`, `Tags`, and custom `Workspace` when bound) → `.task-overview` (`Goal`), followed by live/attention strips (`.task-decisions`, `.active-workers`, `.wait-strip`, `.task-bot-sessions`) and `.task-tabs`.
- `.task-meta-strip` and `.task-overview` share `grid-template-columns: var(--meta-label-w) minmax(0, 1fr)` (`72px` label column + `--space-3` column gap) with compact `4px` row gaps and `26px` row height. Labels in column 1 share unified typography (`--text-xs`, weight `500`, `--faint`); values stay strictly in column 2.
- All property controls stay within the monochrome neutral grammar: `Status` uses a ghost-at-rest trigger with a leading status glyph (transparent until hover/focus/open), `Assigned` (`--ink`) and `Tags` (`--muted`) share isomorphic `22px` `--radius-sm` (`6px`) `--surface-subtle` tokens, `+ Assign` and `+ Tag` are borderless ghost buttons (never dashed borders) following Progressive Disclosure, `Workspace` branch badges stay neutral monochrome (`--muted` on `--surface-subtle`, never `--accent` tea-green), and collapsible `Goal` rows use the shared SVG `chevron` without repeating the preview line when expanded.
- `.task-bot-sessions` renders live working/waking Task Bot side-threads as borderless single-line strips (monochrome `spin-icon` for working, directly clickable to open the Bot terminal without a redundant trailing `>_` button); amber styling and the permanent `Open terminal` button remain strictly reserved for `is-needs`.
- `.task-tabs` uses underline tabs (`2px` `--ink` bottom indicator flush on the `1px solid var(--border)` hairline) separating task metadata from `Activity`, `Workers`, and `Files`.

### Motion & Loading
- **Tokens & stylesheet:** `--ease-out` (`cubic-bezier(0.16, 1, 0.3, 1)`) governs entrances (sheets, modals, floating menus, popovers, incoming messages) across `--dur-fast` (`120ms`), `--dur-base` (`180ms`), and `--dur-slow` (`260ms`); `--ease-in-out` governs state shifts and calm breathing loops. Shared motion, indicator, and loading rules live in [app/ui/src/styles/motion.css](app/ui/src/styles/motion.css).
- **Icons & status indicators:** Controls, status glyphs, disclosure chevrons, rail items, Settings sub-navigation, action menus, and terminal triggers use the `24×24`, `1.8`-stroke rounded SVG set in [app/ui/src/components/Icon.tsx](app/ui/src/components/Icon.tsx) (and matching `--select-chevron` tokens for native `<select>` elements) rather than raw text/ASCII glyphs (`×`, `>_`, `›`, `▸`). Live and settled status dots share the single `.live-dot` system across the rail, board, tabs, Worker rows, and settings.
- **Calm loading indicators:** Never use expanding radar-ping rings (`scale(2+)`) or linear top-edge gradient sweep bars. All active working and loading indicators stay monochrome neutral (`--ink` / `--muted`, never `--accent` tea-green): `.live-dot.is-working` uses a restrained neutral halo-ring breathing (a `1.5px→4px` `--ink` ring with a slight opacity dip, never a `scale` transform), `.live-dot.is-waking` uses a hollow `--muted` ring for waking/launching, `.live-dot.is-idle` uses a static hollow faint ring for idle or paused Tasks, a smooth linear `1.8`-stroke monochrome SVG spinner (`.spin-icon`) unifies active working cards, rail working rows, inline actions, uploads, pairing, and terminal connection (paired with `.activity-stream` for calm multi-step live activity updates); all spinners share the same rotation phase, including newly mounted indicators. Calm opacity-breathing monochrome skeleton bars (`.loading-skeleton`) cover async threads and timelines. Bot pebble avatars stay silent at rest, blink gently on row hover/focus, display a rotating dual-arc orbit ring with a lively bob and scanning gaze (staggered phases) while `Working`, and switch to a wide-awake amber asking expression with a periodic head-tilt wiggle and amber halo while `Needs you`.
- **Reduced motion:** Every keyframe animation is wrapped in `@media (prefers-reduced-motion: no-preference)` so `prefers-reduced-motion: reduce` disables motion cleanly while preserving static state highlights.

## Component Guardrails & Explicit Refusals

- **[Multi-deployment navigation](docs/product.md#deployment-and-access) (design target).** Keep the single-deployment rail unchanged. In a combined list, distinguish ambiguous names with quiet home labels. Show an unavailable home in text, including on touch screens. Keep the destination visible before a consequential action. Avoid a permanent host picker above each list.

- **No decorative gradients, rainbow avatars, or colored button blocks:** Primary buttons, rails, and headers stay within the restrained untinted neutral surface palette (`--btn-primary-bg`, `--surface`, `--hover`). Bot avatars in [app/ui/src/components/BotAvatar.tsx](app/ui/src/components/BotAvatar.tsx) may use the fixed low-saturation ceramic/Morandi matte-pebble palette (plus warm amber for `Needs you`) so colleagues remain distinguishable at `18px`, but never introduce bright rainbow avatars, decorative UI gradients, or large saturated brand blocks.
- **No heavy card-in-card nesting:** Lists and task groups use `1px` hairlines (`--border`) instead of boxed drop-shadow cards.
- **No ad-hoc pixel spacing:** Use `--space-*` and layout tokens from `tokens.css`; never invent one-off margins or paddings that break shared axes.
- **No nested unaligned paddings:** Never pad a header differently from the rows beneath it; column headers and row cells must share the same grid tracks and edges.
- **No amber outside `Needs you`:** Do not use `--warn` or `--warn-bg` for normal running states, counts, or decorative badges.
- **No redundant chrome or lone ornaments:** Reject duplicated status labels/counters, zero/idle badges, and one-off icons on a single peer inside a text-only list.
- **Visible outside, hidden inside (No Inside/Outside Duplicates):** Any action already visible in a header or row (`Schedules N`, configured `Workspace` edit, `Stop`) must not repeat in an adjacent `⋯` menu or same-screen activity card; when a row or live status strip already represents the target, prefer making the object itself directly clickable and removing the adjacent proxy button rather than disabling row clicks and keeping a separate button.
- **No disabled split-submit buttons or unexplained duplicate menu actions:** Remove default-disabled secondary submit buttons (such as `Create and hand off` or multi-step checkbox `Add selected` menus) and merge unexplained paired actions (such as `Assign` / `Hand off`) into one clear action.

## Visual Readback & Verification

Automated DOM and unit assertions prove wiring, not visual craft. Before closing any UI or layout change (new view, Settings section, rail/board row, or control refactor):

1. **Visual readback on realistic data:** Render the changed surface with realistic mixed data (long and short names, resting `ready`/`idle` alongside active states, multi-host labels with counts) and inspect the rendered screenshot explicitly against **Occam's Razor**, **95% neutral / 5% micro-accent**, and **Rest state is silent** — checking for clipped labels/placeholders, misaligned right axes, oversized monospace runs, and stray color badges or full-width primary blocks.
2. **Deprecate companion controls in the same change:** When replacing or removing a UI pattern (such as removing a host switcher), grep for its state hooks and remove all companion buttons/pills across Settings, headers, and menus in the same edit.
3. **Lock every caught violation:** Whenever visual readback or user review catches a `DESIGN.md` regression, add a deterministic assertion in `app/ui/src/**/*.test.mjs` or `scripts/desktop-chat.mjs` so the same class of defect cannot return silently.
