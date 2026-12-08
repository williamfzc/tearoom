// Workspace-level error notice with a shortcut to runtime recovery.
import { element } from "./ui.js";

export function bindWorkspaceNotice(onOpenRecovery) {
  return function showWorkspaceNotice(message, { recovery = false } = {}) {
    const notice = document.getElementById("workspace-notice");
    notice.replaceChildren();
    notice.textContent = "";
    notice.hidden = !message;
    if (!message) return;
    notice.append(document.createTextNode(message));
    if (recovery) {
      const action = element("button", "workspace-notice-action", "Runtime & recovery");
      action.type = "button";
      action.dataset.action = "open-runtime-recovery";
      action.addEventListener("click", onOpenRecovery);
      notice.append(action);
    }
  };
}
