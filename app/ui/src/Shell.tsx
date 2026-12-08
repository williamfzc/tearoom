// Desktop shell in the Outside UI layer.
// Owns the persistent navigation, workspace, overlay, and terminal hosts.
import { createRef } from "react";
import { TerminalDrawer, type TerminalDrawerHandle } from "./components/TerminalDrawer";

export const drawer = createRef<TerminalDrawerHandle>();

export function Shell() {
  return (
    <>
      <div id="boot-error" className="gate" hidden>
        <div className="gate-card">
          <h1>Tearoom could not start</h1>
          <p id="boot-error-text" className="error" role="alert"></p>
        </div>
      </div>

      <div id="app" className="app desktop-face" hidden>
        <aside id="workspace-rail" className="rail" aria-label="Workspace navigation" />
        <div id="rail-resize" className="pane-resize" role="separator" tabIndex={0} aria-orientation="vertical" aria-label="Resize navigation" aria-controls="workspace-rail"></div>

        <main id="main" className="conversation">
          <p id="workspace-notice" className="error workspace-notice" role="alert" hidden></p>
          <div className="workspace-stage">
            <section id="workspace-view" className="format-view" hidden></section>
            <div id="peek-resize" className="pane-resize" role="separator" tabIndex={0} aria-orientation="vertical" aria-label="Resize task detail" aria-controls="side-peek"></div>
            <aside id="side-peek" className="side-peek" role="dialog" aria-labelledby="peek-title" hidden></aside>
          </div>
        </main>

        <TerminalDrawer ref={drawer} />
      </div>

      <div id="modal-host" className="modal-host" role="dialog" aria-modal="true" tabIndex={-1} hidden></div>
    </>
  );
}
