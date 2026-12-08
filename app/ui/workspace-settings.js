// Synchronous bridge from the legacy workspace route into the React Settings surface.
// The coordinator keeps this HTMLElement API until route ownership moves into React.
import { createElement } from "react";
import { WorkspaceSettings } from "./src/features/settings/WorkspaceSettings.tsx";
import { mountLegacyView } from "./src/mountLegacyView.ts";

export function renderWorkspaceSettings(path, options = {}) {
  const page = document.createElement("section");
  page.className = "f6-canvas workspace-settings";
  mountLegacyView(page, createElement(WorkspaceSettings, { path, ...options }));
  return page;
}
