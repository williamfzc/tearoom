// Desktop and remote web renderer entry point in the Outside UI layer.
// Renders Shell directly in Tauri desktop, or RemoteRoot when served over HTTP.
import { Component, type ErrorInfo, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import "./styles/tokens-font.css";
import "./styles/tokens.css";
import "../app.css";
import "../format6.css";
import "./styles/rail.css";
import "./styles/settings.css";
import "../overlays.css";
import "./styles/task-peek.css";
import "./styles/bot-tabs.css";
import "./styles/ask-dock.css";
import "./styles/multi-host.css";
import "./styles/motion.css";
import { Shell } from "./Shell";
import { ContextMenuProvider } from "./components/ContextMenu";
import { ConfirmProvider } from "./components/WorkspaceDialog";
import { RemoteRoot } from "./components/PairGate";
import { transport } from "./ipc/transport";

if (!transport.capabilities.isRemote && /Mac/i.test(navigator.platform || navigator.userAgent)) {
  document.documentElement.dataset.platform = "macos-desktop";
}

class AppErrorBoundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  state: { error: Error | null } = { error: null };
  static getDerivedStateFromError(error: Error) { return { error }; }
  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("Tearoom renderer crashed:", error, info.componentStack);
  }
  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div id="boot-error" className="gate" role="alert">
        <div className="gate-card">
          <h1>Tearoom hit a rendering error</h1>
          <p className="field-error">{this.state.error.message || String(this.state.error)}</p>
          <div className="modal-actions">
            <button type="button" className="primary" onClick={() => window.location.reload()}>Reload</button>
          </div>
        </div>
      </div>
    );
  }
}

const root = document.getElementById("root");
if (!root) throw new Error("Tearoom renderer host is missing");
createRoot(root).render(
  <AppErrorBoundary>
    <ConfirmProvider>
      <ContextMenuProvider>
        {transport.capabilities.isRemote ? <RemoteRoot /> : <Shell />}
      </ContextMenuProvider>
    </ConfirmProvider>
  </AppErrorBoundary>,
);
