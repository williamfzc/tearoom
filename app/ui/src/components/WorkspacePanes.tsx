// Responsive desktop pane layout in the Outside UI layer.
// Owns left-rail split width and right-hand overlay sheets that never squeeze the main canvas.
import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import type { KeyboardEvent, PointerEvent, ReactNode, Ref } from "react";
import { Group, Panel, Separator, usePanelRef } from "react-resizable-panels";
import { Icon } from "./Icon";
import { TerminalDrawer, type TerminalDrawerHandle } from "./TerminalDrawer";

const COMPACT_BREAKPOINT = 768;
const MOBILE_RAIL_BREAKPOINT = 768;
const RAIL_MIN = 180;
const RAIL_DEFAULT = 240;
const RAIL_MAX = 320;
const RAIL_MAX_RATIO = 0.3;
const PEEK_MIN = 360;
const PEEK_MAX = 720;
const TERMINAL_MIN = 320;
const SEPARATOR_PX = 1;
const KEY_STEP = 24;

const preferences = {
  rail: "tearoom.workspace-rail.width",
  peek: "tearoom.side-peek.width",
  terminal: "tearoom.drawerWidth",
};

function savedWidth(key: string, fallback: number) {
  try {
    const width = parseFloat(localStorage.getItem(key) || "");
    if (Number.isFinite(width) && width > 0) return width;
  } catch { /* A disabled preference store does not affect resizing. */ }
  return fallback;
}

function saveWidth(key: string, pixels: number | undefined) {
  if (!pixels) return;
  try { localStorage.setItem(key, String(Math.round(pixels))); } catch { /* Preference only. */ }
}

function clamp(value: number, min: number, max: number) {
  return Math.max(min, Math.min(max, Math.round(value)));
}

function subscribeWidth(listener: () => void) {
  window.addEventListener("resize", listener);
  return () => window.removeEventListener("resize", listener);
}

interface ResizeHandleProps {
  id: string;
  label: string;
  width: number;
  min: number;
  max: number;
  onResize: (next: number) => void;
}

function SheetResizeHandle({ id, label, width, min, max, onResize }: ResizeHandleProps) {
  const [dragging, setDragging] = useState(false);
  const drag = useRef<{ pointerId: number; startX: number; startWidth: number } | null>(null);

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { pointerId: event.pointerId, startX: event.clientX, startWidth: width };
    setDragging(true);
  };

  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const state = drag.current;
    if (!state || state.pointerId !== event.pointerId) return;
    onResize(clamp(state.startWidth + (state.startX - event.clientX), min, max));
  };

  const endDrag = (event: PointerEvent<HTMLDivElement>) => {
    const state = drag.current;
    if (!state || state.pointerId !== event.pointerId) return;
    drag.current = null;
    setDragging(false);
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    let next: number | null = null;
    if (event.key === "ArrowLeft") next = width + KEY_STEP;
    else if (event.key === "ArrowRight") next = width - KEY_STEP;
    else if (event.key === "Home") next = min;
    else if (event.key === "End") next = max;
    if (next === null) return;
    event.preventDefault();
    onResize(clamp(next, min, max));
  };

  return (
    <div id={id} className="pane-resize sheet-resize" role="separator"
      aria-orientation="vertical" aria-label={label}
      aria-valuemin={min} aria-valuemax={max} aria-valuenow={width}
      tabIndex={0} data-separator={dragging ? "active" : undefined}
      onPointerDown={onPointerDown} onPointerMove={onPointerMove}
      onPointerUp={endDrag} onPointerCancel={endDrag} onKeyDown={onKeyDown} />
  );
}

interface Props {
  rail: ReactNode;
  railCollapsed?: boolean;
  onExpandRail?: () => void;
  hasNeeds?: boolean;
  notice: ReactNode;
  children: ReactNode;
  peek: ReactNode;
  taskId: string | null;
  drawerRef: Ref<TerminalDrawerHandle>;
  sidePreview?: ReactNode;
  sidePreviewOpen?: boolean;
  sidePreviewFull?: boolean;
}

export function WorkspacePanes({
  rail, railCollapsed = false, onExpandRail, hasNeeds = false, notice, children, peek, taskId, drawerRef, sidePreview, sidePreviewOpen, sidePreviewFull,
}: Props) {
  const width = useSyncExternalStore(subscribeWidth, () => window.innerWidth);
  const [terminalMode, setTerminalMode] = useState<"closed" | "split" | "full">("closed");
  const [mobileNavOpen, setMobileNavOpen] = useState(false);
  const terminalOpen = terminalMode !== "closed";
  const sideOpen = terminalOpen || Boolean(sidePreviewOpen);
  const sideFull = terminalMode === "full" || Boolean(sidePreviewFull);
  const compact = width <= COMPACT_BREAKPOINT;
  const mobileRail = width <= MOBILE_RAIL_BREAKPOINT;

  useEffect(() => { if (!mobileRail) setMobileNavOpen(false); }, [mobileRail]);
  useEffect(() => {
    if (!mobileNavOpen) return;
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (event.key === "Escape") { event.stopPropagation(); setMobileNavOpen(false); }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [mobileNavOpen]);

  const railPanel = usePanelRef();
  const [initialRail] = useState(() => savedWidth(preferences.rail, RAIL_DEFAULT));
  const [railWidth, setRailWidth] = useState(initialRail);
  const railPreference = useRef(initialRail);
  const railMax = Math.max(RAIL_MIN, Math.min(RAIL_MAX, Math.floor(width * RAIL_MAX_RATIO)));

  useLayoutEffect(() => {
    const frame = requestAnimationFrame(() => railPanel.current?.resize(Math.min(railMax, railPreference.current)));
    return () => cancelAnimationFrame(frame);
  }, [width, railMax, railPanel]);

  const [peekPref, setPeekPref] = useState(() => savedWidth(preferences.peek, Math.min(540, Math.round(width * 0.44))));
  const [terminalPref, setTerminalPref] = useState(() => savedWidth(preferences.terminal, Math.min(620, Math.round(width * 0.50))));

  const stageWidth = Math.max(320, width - railWidth - SEPARATOR_PX);
  const peekMax = Math.max(PEEK_MIN, Math.min(PEEK_MAX, stageWidth > 440 ? stageWidth - 80 : stageWidth));
  const terminalMax = Math.max(TERMINAL_MIN, stageWidth > 640 ? stageWidth - 320 : stageWidth > 440 ? stageWidth - 80 : stageWidth);
  const clampedPeek = clamp(peekPref, PEEK_MIN, peekMax);
  const clampedTerminal = clamp(terminalPref, TERMINAL_MIN, terminalMax);

  const desktopCollapsed = !mobileRail && railCollapsed;

  return (
    <Group id="app" orientation="horizontal"
      className={`app desktop-face${mobileRail ? " is-mobile-rail" : ""}${mobileNavOpen ? " is-nav-open" : ""}${desktopCollapsed ? " is-rail-collapsed" : ""}${sideOpen ? " drawer-open" : ""}${sideFull ? " drawer-full" : ""}`}
      onLayoutChanged={(_, meta) => {
        if (!meta.isUserInteraction) return;
        requestAnimationFrame(() => {
          const next = railPanel.current?.getSize().inPixels;
          if (next) {
            railPreference.current = next;
            saveWidth(preferences.rail, next);
          }
        });
      }}>
      {mobileRail && mobileNavOpen && (
        <div className="rail-backdrop" aria-hidden="true" onClick={() => setMobileNavOpen(false)} />
      )}
      <Panel id="rail-pane" minSize={RAIL_MIN} maxSize={railMax}
        defaultSize={Math.min(railMax, initialRail)} groupResizeBehavior="preserve-pixel-size" panelRef={railPanel}
        onResize={(size) => setRailWidth(Math.round(size.inPixels))}>
        <aside id="workspace-rail" className="rail" aria-label="Workspace navigation"
          onClick={(event) => {
            if (mobileRail && (event.target as Element).closest(".rail-item, .rail-add, .rail-task-item, .rail-task-more")) setMobileNavOpen(false);
          }}>{rail}</aside>
      </Panel>
      <Separator id="rail-resize" className="pane-resize" aria-label="Resize navigation" />
      <Panel id="workspace-pane" style={{ overflow: "hidden" }}>
        <main id="main" className="conversation">
          {mobileRail && !taskId && !sideOpen && <header className="mobile-nav-bar">
            <button id="mobile-nav-toggle" type="button" className="icon-button mobile-nav-toggle"
              aria-label="Open navigation" aria-expanded={mobileNavOpen} aria-controls="workspace-rail"
              onClick={() => setMobileNavOpen((open) => !open)}><Icon name="menu" size={18} /></button>
            <span>Tearoom</span>
          </header>}
          {desktopCollapsed && onExpandRail && (
            <button id="rail-expand-btn" type="button" className="icon-button rail-expand-btn"
              aria-label="Expand sidebar" title="Expand sidebar (⌘\)" onClick={onExpandRail}>
              <Icon name="sidebar" size={16} />
              {hasNeeds && <span className="live-dot is-needs rail-expand-dot" aria-hidden="true" />}
            </button>
          )}
          {notice}
          <div id="work-area" className="workspace-stage">
            <section id="workspace-view" className="format-view" inert={Boolean(((taskId || sideOpen) && compact) || (mobileRail && mobileNavOpen))}>
              {children}
            </section>
            <aside id="side-peek" className="side-peek peek-overlay"
              role="dialog" aria-labelledby="peek-title" data-task-id={taskId ?? undefined} hidden={!taskId}
              style={compact ? undefined : { width: `${clampedPeek}px` }}>
              {Boolean(taskId) && !sideOpen && !compact && (
                <SheetResizeHandle id="peek-resize" label="Resize task detail"
                  width={clampedPeek} min={PEEK_MIN} max={peekMax}
                  onResize={(next) => { setPeekPref(next); saveWidth(preferences.peek, next); }} />
              )}
              {peek}
            </aside>
            <div id="terminal-pane" className={`side-drawer-layer${sideFull ? " is-full" : ""}`}
              hidden={!sideOpen}
              style={compact || sideFull ? undefined : { width: `${clampedTerminal}px` }}>
              {sideOpen && !sideFull && !compact && (
                <SheetResizeHandle id="drawer-resize" label="Resize terminal"
                  width={clampedTerminal} min={TERMINAL_MIN} max={terminalMax}
                  onResize={(next) => { setTerminalPref(next); saveWidth(preferences.terminal, next); }} />
              )}
              <TerminalDrawer ref={drawerRef} onModeChange={setTerminalMode} />
              {sidePreview}
            </div>
          </div>
        </main>
      </Panel>
    </Group>
  );
}
