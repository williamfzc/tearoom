// Desktop renderer entry point in the Outside UI layer.
// Mounts the persistent shell before starting the existing workspace flows.
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import "./styles/tokens.css";
import "../app.css";
import "../format6.css";
import "../overlays.css";
import { Shell } from "./Shell";

const root = document.getElementById("root");
if (!root) throw new Error("Tearoom renderer host is missing");
flushSync(() => createRoot(root).render(<Shell />));

async function startWorkspace() {
  await import("../workspace-resize.js");
  await import("./workspace");
}

void startWorkspace().catch((error: unknown) => {
  const gate = document.getElementById("boot-error");
  const message = document.getElementById("boot-error-text");
  if (message) message.textContent = error instanceof Error ? error.message : String(error);
  if (gate) gate.hidden = false;
});
