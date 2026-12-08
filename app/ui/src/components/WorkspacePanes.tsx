// Responsive desktop pane layout in the Outside UI layer.
// Owns split widths, keyboard and drag separators, and narrow-window overlays.
import { useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import type { CSSProperties, KeyboardEvent, ReactNode, Ref } from "react";
import { Group, Panel, Separator, usePanelRef, type PanelImperativeHandle } from "react-resizable-panels";
import { TerminalDrawer, type TerminalDrawerHandle } from "./TerminalDrawer";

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
}

export function WorkspacePanes({ rail, notice, children, peek, taskId, drawerRef }: Props) {
  const width = useSyncExternalStore(subscribeWidth, () => window.innerWidth);
  const [terminalMode, setTerminalMode] = useState<"closed" | "split" | "full">("closed");
  const terminalOpen = terminalMode !== "closed";
  const splitTerminal = width > 980 && terminalMode === "split";
  const splitPeek = width > 980 && !terminalOpen && Boolean(taskId);
  const railPanel = usePanelRef();
  const peekPanel = usePanelRef();
  const terminalPanel = usePanelRef();
  const [initialRail] = useState(() => savedWidth(preferences.rail, 218));
  const [railWidth, setRailWidth] = useState(initialRail);
  const railPreference = useRef(initialRail);
  const railMax = Math.max(164, Math.min(320, Math.floor(width * 0.3)));
  const peekWidth = useRef(savedWidth(preferences.peek, Math.round(width * 0.37)));
  const terminalWidth = useRef(savedWidth(preferences.terminal, Math.min(520, Math.round(width * 0.44))));
  const peekMax = Math.max(350, Math.min(660, width - railWidth - 319));
  const terminalMax = Math.max(320, width - railWidth - 322);

  useLayoutEffect(() => {
    const frame = requestAnimationFrame(() => railPanel.current?.resize(Math.min(railMax, railPreference.current)));
    return () => cancelAnimationFrame(frame);
  }, [width, railMax, railPanel]);
  useLayoutEffect(() => {
    const frame = requestAnimationFrame(() => peekPanel.current?.resize(splitPeek ? peekWidth.current : 0));
    return () => cancelAnimationFrame(frame);
  }, [splitPeek, peekPanel]);
  useLayoutEffect(() => {
    const frame = requestAnimationFrame(() => terminalPanel.current?.resize(splitTerminal ? terminalWidth.current : 0));
    return () => cancelAnimationFrame(frame);
  }, [splitTerminal, terminalPanel]);

  return (
    <Group id="app" orientation="horizontal"
      className={`app desktop-face${terminalOpen ? " drawer-open" : ""}${terminalMode === "full" ? " drawer-full" : ""}`}
      onLayoutChanged={(_, meta) => {
        if (!meta.isUserInteraction) return;
        requestAnimationFrame(() => {
          railPreference.current = railPanel.current?.getSize().inPixels ?? railPreference.current;
          saveWidth(preferences.rail, railPreference.current);
        });
      }}>
      <Panel id="rail-pane" minSize={164} maxSize={railMax}
        defaultSize={initialRail} groupResizeBehavior="preserve-pixel-size" panelRef={railPanel}
        onResize={(size) => setRailWidth(Math.round(size.inPixels))}>
        <aside id="workspace-rail" className="rail" aria-label="Workspace navigation">{rail}</aside>
      </Panel>
      <Separator id="rail-resize" className="pane-resize" aria-label="Resize navigation" />
      <Panel id="workspace-pane" style={{ overflow: "visible" }}>
        <Group id="workspace-layout" orientation="horizontal"
          style={{ "--drawer-width": `${terminalWidth.current}px` } as CSSProperties}
          onLayoutChanged={(_, meta) => {
            if (!meta.isUserInteraction || !splitTerminal) return;
            terminalWidth.current = terminalPanel.current?.getSize().inPixels ?? terminalWidth.current;
            saveWidth(preferences.terminal, terminalWidth.current);
          }}>
          <Panel id="main-pane" minSize={splitTerminal ? 320 : 0} style={{ overflow: "hidden" }}>
            <main id="main" className="conversation">
              {notice}
              <Group id="work-area" orientation="horizontal" className="workspace-stage" style={{ height: "auto" }}
                onLayoutChanged={(_, meta) => {
                  if (!meta.isUserInteraction || !splitPeek) return;
                  peekWidth.current = peekPanel.current?.getSize().inPixels ?? peekWidth.current;
                  saveWidth(preferences.peek, peekWidth.current);
                }}>
                <Panel id="view-pane" minSize={splitPeek ? 317 : 0} style={{ overflow: "hidden" }}>
                  <section id="workspace-view" className="format-view" inert={Boolean(taskId && width <= 760)}>
                    {children}
                  </section>
                </Panel>
                {splitPeek && <Separator id="peek-resize" className="pane-resize" aria-label="Resize task detail"
                  onKeyDownCapture={(event) => resizeFromRight(event, peekPanel.current, 350, peekMax, (pixels) => {
                    peekWidth.current = pixels; saveWidth(preferences.peek, pixels);
                  })} />}
                <Panel id="peek-pane" minSize={splitPeek ? 350 : 0} maxSize={splitPeek ? peekMax : 0}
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
          {splitTerminal && <Separator id="drawer-resize" className="pane-resize" aria-label="Resize terminal"
            onKeyDownCapture={(event) => resizeFromRight(event, terminalPanel.current, 320, terminalMax, (pixels) => {
              terminalWidth.current = pixels; saveWidth(preferences.terminal, pixels);
            })} />}
          <Panel id="terminal-pane" minSize={splitTerminal ? 320 : 0} maxSize={splitTerminal ? terminalMax : 0}
            defaultSize={0} groupResizeBehavior="preserve-pixel-size" panelRef={terminalPanel} style={{ overflow: "visible" }}>
            <TerminalDrawer ref={drawerRef} onModeChange={setTerminalMode} />
          </Panel>
        </Group>
      </Panel>
    </Group>
  );
}
