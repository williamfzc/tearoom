// Workspace-wide desktop preferences and the active Store location.
import { appearancePreference, setAppearance } from "./appearance.js";
import { element } from "./ui.js";

export function renderWorkspaceSettings(path) {
  const page = element("section", "f6-canvas workspace-settings");
  const header = element("header", "f6-head");
  const heading = element("h1", "room-title", "Settings");
  heading.tabIndex = -1;
  header.append(heading);
  page.append(header);

  const appearance = element("label", "settings-row");
  const theme = Object.assign(element("select", "text-input"), { name: "appearance" });
  theme.append(new Option("System", "system"), new Option("Light", "light"), new Option("Dark", "dark"));
  theme.value = appearancePreference();
  const feedback = element("p", "helper-text settings-feedback");
  feedback.setAttribute("role", "status");
  theme.addEventListener("change", () => {
    feedback.textContent = setAppearance(theme.value) ? "" : "Appearance changed for this session.";
  });
  appearance.append(element("span", "settings-label", "Appearance"), theme);
  page.append(appearance, feedback);

  const workspace = element("div", "settings-row settings-workspace");
  const location = Object.assign(element("input", "text-input mono"), {
    id: "workspace-path", name: "workspace_path", type: "text", value: path, readOnly: true,
  });
  const label = Object.assign(element("label", "settings-label", "Workspace location"), { htmlFor: location.id });
  const copy = Object.assign(element("button", "secondary", "Copy path"), { type: "button" });
  const copyFeedback = element("p", "helper-text settings-feedback");
  copyFeedback.setAttribute("role", "status");
  copy.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(location.value);
      copyFeedback.textContent = "Path copied.";
    } catch {
      location.focus();
      location.select();
      copyFeedback.textContent = "Path selected. Copy it with your keyboard.";
    }
  });
  const controls = element("div", "settings-path");
  controls.append(location, copy);
  workspace.append(label, controls, copyFeedback);
  page.append(workspace);
  return page;
}
