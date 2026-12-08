// The Task inspector's overview and switchable activity and file panels.
import { fileName, renderPreviewTrigger } from "./media-preview.js";
import { renderTaskTimeline } from "./task-timeline.js";
import { transport } from "./transport.js";
import { element, renderRichText } from "./ui.js";

const tabsByTask = new Map();

export function renderTaskOverview(task, records) {
  const overview = element("dl", "task-overview");
  const add = (label, value, className) => {
    const body = element("dd", className);
    const lines = value.trim().split("\n").filter((line) => line.trim());
    if (lines.length > 2 || value.length > 180) {
      const details = element("details", "task-overview-details");
      const summary = element("summary", null, lines[0]);
      const full = element("div", "task-overview-full");
      renderRichText(full, value);
      details.append(summary, full);
      body.append(details);
    } else {
      renderRichText(body, value);
    }
    overview.append(element("dt", "task-overview-label", label), body);
  };
  if (task.description) add("Goal", task.description, "task-description criteria-box");
  const report = records.findLast(({ author, content }) => {
    if (typeof content?.text !== "string" || !content.text.trim() || content.ask) return false;
    return ["task_status", "worker_report", "worker_done"].includes(content.type)
      || (!content.type && author !== "owner" && author !== "tearoom");
  });
  const progress = report?.content.text || task.statusNote || task.status_note;
  if (progress) add("Progress", progress, "task-progress");
  return overview;
}

export function renderTaskContent(task, records, workers, bots, onTerminal, mutate, onError, onReply) {
  const content = element("div", "task-content");
  const bar = element("div", "task-tabs");
  bar.setAttribute("role", "tablist");
  bar.setAttribute("aria-label", "Task details");
  const activities = element("div", "task-tab-panel");
  activities.append(renderTaskTimeline(task, records, workers, bots, onTerminal, mutate, onReply));
  const files = element("div", "task-tab-panel files-section");
  const entries = (task.files || []).filter(fileName);
  if (entries.length) {
    const open = element("button", "secondary", "Open folder");
    open.type = "button";
    open.addEventListener("click", () => transport.taskFilesOpen({ task: task.id }).catch(onError));
    files.append(open, ...entries.map((file) => renderPreviewTrigger(task.id, file)));
  } else {
    files.append(element("p", "muted", "No files yet."));
  }

  const panels = [activities, files];
  const labels = ["Activity", entries.length ? `Files ${entries.length}` : "Files"];
  const buttons = labels.map((label, index) => {
    const tab = element("button", "task-tab", label);
    tab.type = "button";
    tab.name = index ? "task_files" : "task_activity";
    tab.id = `task-tab-${index}`;
    tab.setAttribute("role", "tab");
    panels[index].id = `task-panel-${index}`;
    panels[index].setAttribute("role", "tabpanel");
    panels[index].setAttribute("aria-labelledby", tab.id);
    tab.setAttribute("aria-controls", panels[index].id);
    tab.addEventListener("click", () => select(index));
    tab.addEventListener("keydown", (event) => {
      const next = { ArrowLeft: 1 - index, ArrowRight: 1 - index, Home: 0, End: 1 }[event.key];
      if (next === undefined) return;
      event.preventDefault();
      select(next);
      buttons[next].focus();
    });
    return tab;
  });
  function select(index) {
    tabsByTask.set(task.id, index);
    buttons.forEach((tab, i) => {
      tab.setAttribute("aria-selected", String(i === index));
      tab.tabIndex = i === index ? 0 : -1;
      panels[i].hidden = i !== index;
    });
  }
  select(tabsByTask.get(task.id) ?? 0);
  bar.append(...buttons);
  content.append(bar, ...panels);
  return content;
}
