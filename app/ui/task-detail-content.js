// Imperative boundary for Task detail sections still hosted by the Side Peek.
// Timeline and file previews stay as focused DOM islands; React owns section UI.
import { createTaskOverview, createTaskSections } from "./src/features/tasks/TaskDetailSections.tsx";
import { fileName, renderPreviewTrigger } from "./media-preview.js";
import { renderTaskTimeline } from "./task-timeline.js";
import { transport } from "./src/ipc/transport.ts";
import { element, renderRichText } from "./ui.js";

export function renderTaskOverview(task, records) {
  return createTaskOverview(task, records, renderRichText);
}

export function renderTaskContent(task, records, workers, bots, onError, onReply) {
  const activity = renderTaskTimeline(task, records, workers, bots, onReply);
  const files = element("div", "task-files-content");
  const entries = (task.files || []).filter(fileName);
  if (entries.length) {
    const open = element("button", "secondary", "Open folder");
    open.type = "button";
    open.addEventListener("click", () => transport.taskFilesOpen({ task: task.id }).catch(onError));
    files.append(open, ...entries.map((file) => renderPreviewTrigger(task.id, file)));
  } else {
    files.append(element("p", "muted", "No files yet."));
  }
  return createTaskSections(task.id, entries.length, activity, files);
}
