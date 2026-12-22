// Dedicated MCP Apps (SEP-1865) renderer entry point.
// Intentionally omits TerminalDrawer/xterm, PairGate, and bundled webfonts.
import { Component, type ErrorInfo, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import "./styles/tokens.css";
import "./styles/tokens-mcp.css";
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
import "./styles/mcp-shell.css";
import { McpShell } from "./McpShell";
import { ContextMenuProvider } from "./components/ContextMenu";
import { ConfirmProvider } from "./components/WorkspaceDialog";
import { initMcpTransport } from "./ipc/mcpTransport";

document.documentElement.dataset.runtime = "mcp";
void initMcpTransport().catch((error) => {
  console.error("Tearoom MCP handshake failed:", error);
});

class McpErrorBoundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  state: { error: Error | null } = { error: null };
  static getDerivedStateFromError(error: Error) { return { error }; }
  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("Tearoom MCP renderer crashed:", error, info.componentStack);
  }
  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div id="boot-error" className="gate" role="alert">
        <div className="gate-card">
          <h1>Tearoom hit a rendering error</h1>
          <p className="field-error">{this.state.error.message || String(this.state.error)}</p>
          <div className="modal-actions">
            <button type="button" className="primary" onClick={() => this.setState({ error: null })}>Retry</button>
          </div>
        </div>
      </div>
    );
  }
}

const root = document.getElementById("root");
if (!root) throw new Error("Tearoom MCP root element is missing");
createRoot(root).render(
  <McpErrorBoundary>
    <ConfirmProvider>
      <ContextMenuProvider>
        <McpShell />
      </ContextMenuProvider>
    </ConfirmProvider>
  </McpErrorBoundary>,
);
