// Desktop and remote web renderer entry point in the Outside UI layer.
// Renders Shell directly in Tauri desktop, or RemoteRoot when served over HTTP.
import { createRoot } from "react-dom/client";
import "./styles/tokens.css";
import "../app.css";
import "../format6.css";
import "../overlays.css";
import "./styles/task-peek.css";
import "./styles/bot-tabs.css";
import "./styles/motion.css";
import "./styles/home.css";
import { Shell } from "./Shell";
import { RemoteRoot } from "./components/PairGate";
import { transport } from "./ipc/transport";

const root = document.getElementById("root");
if (!root) throw new Error("Tearoom renderer host is missing");
createRoot(root).render(transport.capabilities.isRemote ? <RemoteRoot /> : <Shell />);
