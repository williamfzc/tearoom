// Desktop renderer entry point in the Outside UI layer.
// Mounts the single React workspace and its local styles.
import { createRoot } from "react-dom/client";
import "./styles/tokens.css";
import "../app.css";
import "../format6.css";
import "../overlays.css";
import "./styles/task-peek.css";
import { Shell } from "./Shell";

const root = document.getElementById("root");
if (!root) throw new Error("Tearoom renderer host is missing");
createRoot(root).render(<Shell />);
