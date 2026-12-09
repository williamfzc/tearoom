// Responsive desktop pane layout in the Outside UI layer.
// Owns split widths, keyboard and drag separators, and narrow-window overlays.
import { useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import type { CSSProperties, KeyboardEvent, ReactNode, Ref } from "react";
import { Group, Panel, Separator, usePanelRef, type PanelImperativeHandle } from "react-resizable-panels";
import { TerminalDrawer, type TerminalDrawerHandle } from "./TerminalDrawer";

const SPLIT_BREAKPOINT = 980;
const RAIL_MIN = 164;
const RAIL_DEFAULT = 218;
const RAIL_MAX = 320;
const RAIL_MAX_RATIO = 0.3;
const PEEK_MIN = 350;
const PEEK_MAX = 560;
const PEEK_DEFAULT_RATIO = 0.34;
const TERMINAL_MIN = 320;
const TERMINAL_DEFAULT_MAX = 520;
const TERMINAL_DEFAULT_RATIO = 0.44;
const MAIN_MIN = 320;
const SEPARATOR_PX = 1;

const preferences = {
  rail: "tearoom.workspace-rail.width",
  peek: "tearoom.side-peek.width",
  terminal: "tearoom.drawerWidth",
};

function savedWidth(key: string, fallback: number) {
  try {
    const width = Number(localStorage.getItem(key));
    if (Number.isFinite(width) && width > 0) return width;
  } catch { /* A disabled preference store does not affect resizing. */ }
  return fallback;
}

function saveWidth(key: string, pixels: number | undefined) {
  if (!pixels) return;
  try { localStorage.setItem(key, String(Math.round(pixels))); } catch { /* Preference only. */ }
}

function subscribeWidth(listener: () => void) {
  window.addEventListener("resize", listener);
  return () => window.removeEventListener("resize", listener);
}

function resizeFromRight(
  event: KeyboardEvent, panel: PanelImperativeHandle | null, min: number, max: number, remember: (width: number) => void,
) {
  if (!panel || (event.key !== "Home" && event.key !== "End")) return;
  event.preventDefault();
  const width = event.key === "Home" ? min : max;
  panel.resize(width);
  remember(width);
}

interface Props {
  rail: ReactNode;
  notice: ReactNode;
  children: ReactNode;
  peek: ReactNode;
  taskId: string | null;
  drawerRef: Ref<TerminalDrawerHandle>;
  sidePreview?: ReactNode;
  sidePreviewOpen?: boolean;
  sidePreviewFull?: boolean;
}

export function WorkspacePanes({ rail, notice, children, peek, taskId, drawerRef, sidePreview, sidePreviewOpen, sidePreviewFull }: Props) {
  const width = useSyncExternalStore(subscribeWidth, () => window.innerWidth);
  const [terminalMode, setTerminalMode] = useState<"closed" | "split" | "full">("closed");
  const terminalOpen = terminalMode !== "closed";
  const sideOpen = terminalOpen || Boolean(sidePreviewOpen);
  const sideFull = terminalMode === "full" || Boolean(sidePreviewFull);
  const splitSide = width > SPLIT_BREAKPOINT && sideOpen && !sideFull;
  const splitPeek = width > SPLIT_BREAKPOINT && !sideOpen && Boolean(taskId);
  const railPanel = usePanelRef();
  const peekPanel = usePanelRef();
  const terminalPanel = usePanelRef();
  const [initialRail] = useState(() => savedWidth(preferences.rail, RAIL_DEFAULT));
  const [railWidth, setRailWidth] = useState(initialRail);
  const railPreference = useRef(initialRail);
  const railMax = Math.max(RAIL_MIN, Math.min(RAIL_MAX, Math.floor(width * RAIL_MAX_RATIO)));
  const peekWidth = useRef(savedWidth(preferences.peek, Math.round(width * PEEK_DEFAULT_RATIO)));
  const terminalWidth = useRef(savedWidth(preferences.terminal, Math.min(TERMINAL_DEFAULT_MAX, Math.round(width * TERMINAL_DEFAULT_RATIO))));
  const peekMax = Math.max(PEEK_MIN, Math.min(PEEK_MAX, width - railWidth - MAIN_MIN + SEPARATOR_PX));
  const terminalMax = Math.max(TERMINAL_MIN, width - railWidth - MAIN_MIN - 2 * SEPARATOR_PX);

  useLayoutEffect(() => {
    const frame = requestAnimationFrame(() => railPanel.current?.resize(Math.min(railMax, railPreference.current)));
    return () => cancelAnimationFrame(frame);
  }, [width, railMax, railPanel]);
  useLayoutEffect(() => {
    const frame = requestAnimationFrame(() => peekPanel.current?.resize(splitPeek ? peekWidth.current : 0));
    return () => cancelAnimationFrame(frame);
  }, [splitPeek, peekPanel]);
  useLayoutEffect(() => {
    const frame = requestAnimationFrame(() => terminalPanel.current?.resize(splitSide ? terminalWidth.current : 0));
    return () => cancelAnimationFrame(frame);
  }, [splitSide, terminalPanel]);

  return (
    <Group id="app" orientation="horizontal"
      className={`app desktop-face${sideOpen ? " drawer-open" : ""}${sideFull ? " drawer-full" : ""}`}
      onLayoutChanged={(_, meta) => {
        if (!meta.isUserInteraction) return;
        requestAnimationFrame(() => {
          railPreference.current = railPanel.current?.getSize().inPixels ?? railPreference.current;
          saveWidth(preferences.rail, railPreference.current);
        });
      }}>
      <Panel id="rail-pane" minSize={RAIL_MIN} maxSize={railMax}
        defaultSize={initialRail} groupResizeBehavior="preserve-pixel-size" panelRef={railPanel}
        onResize={(size) => setRailWidth(Math.round(size.inPixels))}>
        <aside id="workspace-rail" className="rail" aria-label="Workspace navigation">{rail}</aside>
      </Panel>
      <Separator id="rail-resize" className="pane-resize" aria-label="Resize navigation" />
      <Panel id="workspace-pane" style={{ overflow: "visible" }}>
        <Group id="workspace-layout" orientation="horizontal"
          style={{ "--drawer-width": `${terminalWidth.current}px` } as CSSProperties}
          onLayoutChanged={(_, meta) => {
            if (!meta.isUserInteraction || !splitSide) return;
            terminalWidth.current = terminalPanel.current?.getSize().inPixels ?? terminalWidth.current;
            saveWidth(preferences.terminal, terminalWidth.current);
          }}>
          <Panel id="main-pane" minSize={splitSide ? MAIN_MIN : 0} style={{ overflow: "hidden" }}>
            <main id="main" className="conversation">
              {notice}
              <Group id="work-area" orientation="horizontal" className="workspace-stage" style={{ height: "auto" }}
                onLayoutChanged={(_, meta) => {
                  if (!meta.isUserInteraction || !splitPeek) return;
                  peekWidth.current = peekPanel.current?.getSize().inPixels ?? peekWidth.current;
                  saveWidth(preferences.peek, peekWidth.current);
                }}>
                <Panel id="view-pane" minSize={splitPeek ? MAIN_MIN - 3 : 0} style={{ overflow: "hidden" }}>
                  <section id="workspace-view" className="format-view" inert={Boolean(taskId && width <= 760)}>
                    {children}
                  </section>
                </Panel>
                {splitPeek && <Separator id="peek-resize" className="pane-resize" aria-label="Resize task detail"
                  onKeyDownCapture={(event) => resizeFromRight(event, peekPanel.current, PEEK_MIN, peekMax, (pixels) => {
                    peekWidth.current = pixels; saveWidth(preferences.peek, pixels);
                  })} />}
                <Panel id="peek-pane" minSize={splitPeek ? PEEK_MIN : 0} maxSize={splitPeek ? peekMax : 0}
                  defaultSize={0} groupResizeBehavior="preserve-pixel-size" panelRef={peekPanel} style={{ overflow: "visible" }}>
                  <aside id="side-peek" className={`side-peek${splitPeek ? "" : " peek-overlay"}`}
                    role="dialog" aria-labelledby="peek-title" data-task-id={taskId ?? undefined} hidden={!taskId}
                    style={{ "--peek-preference": `${peekWidth.current}px` } as CSSProperties}>
                    {peek}
                  </aside>
                </Panel>
              </Group>
            </main>
          </Panel>
          {splitSide && <Separator id="drawer-resize" className="pane-resize" aria-label="Resize terminal"
            onKeyDownCapture={(event) => resizeFromRight(event, terminalPanel.current, TERMINAL_MIN, terminalMax, (pixels) => {
              terminalWidth.current = pixels; saveWidth(preferences.terminal, pixels);
            })} />}
          <Panel id="terminal-pane" minSize={splitSide ? TERMINAL_MIN : 0} maxSize={splitSide ? terminalMax : 0}
            defaultSize={0} groupResizeBehavior="preserve-pixel-size" panelRef={terminalPanel} style={{ overflow: "visible" }}>
            <TerminalDrawer ref={drawerRef} onModeChange={setTerminalMode} />
            {sidePreview}
          </Panel>
        </Group>
      </Panel>
    </Group>
  );
}
