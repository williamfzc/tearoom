// Desktop and remote web renderer entry point in the Outside UI layer.
// Renders Shell directly in Tauri desktop, or RemoteRoot when served over HTTP.
import { createRoot } from "react-dom/client";
import "./styles/tokens.css";
import "../app.css";
import "../format6.css";
import "./styles/settings.css";
import "../overlays.css";
import "./styles/task-peek.css";
import "./styles/bot-tabs.css";
import "./styles/motion.css";
import { Shell } from "./Shell";
import { ContextMenuProvider } from "./components/ContextMenu";
import { ConfirmProvider } from "./components/WorkspaceDialog";
import { RemoteRoot } from "./components/PairGate";
import { transport } from "./ipc/transport";

if (!transport.capabilities.isRemote && /Mac/i.test(navigator.platform || navigator.userAgent)) {
  document.documentElement.dataset.platform = "macos-desktop";
}

const root = document.getElementById("root");
if (!root) throw new Error("Tearoom renderer host is missing");
createRoot(root).render(
  <ConfirmProvider>
    <ContextMenuProvider>
      {transport.capabilities.isRemote ? <RemoteRoot /> : <Shell />}
    </ContextMenuProvider>
  </ConfirmProvider>,
);
