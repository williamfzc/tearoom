// Imperative boundary for the Project Board hosted by the desktop coordinator.
// React owns its header and Task Board; wake controls remain a focused DOM island.
import { createElement } from "react";
import { liveDot, liveElapsed, statePill } from "./live-state.js";
import { renderProjectWakes } from "./project-wakes.js";
import { transport } from "./src/ipc/transport.ts";
import { copyText, element, formatFullTime, formatRelativeTime, icon, needsYouLabel, taskStatusLabels } from "./ui.js";
import { ProjectWorkspace } from "./src/features/projects/ProjectWorkspace.tsx";
import { mountLegacyView } from "./src/mountLegacyView.ts";

export function renderProjectWorkspace(project, options) {
  const { bots = [], tasks = project?.tasks || [], activeTaskId = null, onTask, onCreateTask, onRefresh, onDelete, onError, onCopyCli } = options;
  const host = element("div", "f6-canvas project-workspace");
  if (!project?.id) return host;

  const mount = document.createElement("div");
  host.append(mount);
  mountLegacyView(mount, createElement(ProjectWorkspace, {
    project, bots, tasks, activeTaskId, onTask, onCreateTask, onRefresh, onDelete, onError, onCopyCli,
    helpers: { transport, copyText, icon, liveDot, liveElapsed, statePill, formatFullTime,
      formatRelativeTime, needsYouLabel, taskStatusLabels },
  }));
  const wakes = renderProjectWakes(project, { bots, onRefresh, onError });
  if (wakes) host.append(wakes);
  return host;
}
