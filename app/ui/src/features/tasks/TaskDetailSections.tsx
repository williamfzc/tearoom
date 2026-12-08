// React sections for the Task Side Peek in the Outside UI layer.
// The imperative adapter supplies timeline and preview DOM islands.
import { useLayoutEffect, useRef, useState } from "react";
import { mountLegacyView } from "../../mountLegacyView";
import type { RecordDto } from "../../ipc/types";

interface OverviewTask {
  id: string;
  description?: string | null;
  statusNote?: string | null;
  status_note?: string | null;
}
interface OverviewProps {
  task: OverviewTask;
  records: RecordDto[];
  renderRichText: (target: HTMLElement, value: string) => void;
}

function progressText(task: OverviewTask, records: RecordDto[]): string {
  const report = [...records].reverse().find(({ author, content }) => {
    if (!content || typeof content === "string" || typeof content.text !== "string"
      || !content.text.trim() || content.ask) return false;
    return ["task_status", "worker_report", "worker_done"].includes(String(content.type))
      || (!content.type && author !== "owner" && author !== "tearoom");
  });
  const content = report?.content;
  return (content && typeof content !== "string" ? content.text : undefined)
    || task.statusNote || task.status_note || "";
}

function RichValue({ label, value, className, renderRichText }: {
  label: string;
  value: string;
  className: string;
  renderRichText: OverviewProps["renderRichText"];
}) {
  const body = useRef<HTMLDivElement>(null);
  const lines = value.trim().split("\n").filter((line) => line.trim());
  const expandable = lines.length > 2 || value.length > 180;
  useLayoutEffect(() => {
    const target = expandable ? body.current?.querySelector(".task-overview-full") : body.current;
    if (target) renderRichText(target as HTMLElement, value);
  }, [expandable, renderRichText, value]);
  return <>
    <dt className="task-overview-label">{label}</dt>
    <dd className={className} ref={body}>
      {expandable
        ? <details className="task-overview-details">
          <summary>{lines[0]}</summary><div className="task-overview-full" />
        </details>
        : null}
    </dd>
  </>;
}

function Overview({ task, records, renderRichText }: OverviewProps) {
  const progress = progressText(task, records);
  return <>
    {task.description && <RichValue label="Goal" value={task.description}
      className="task-description criteria-box" renderRichText={renderRichText} />}
    {progress && <RichValue label="Progress" value={progress}
      className="task-progress" renderRichText={renderRichText} />}
  </>;
}

export function createTaskOverview(
  task: OverviewTask,
  records: RecordDto[],
  renderRichText: OverviewProps["renderRichText"],
): HTMLElement {
  const host = document.createElement("dl");
  host.className = "task-overview";
  mountLegacyView(host, <Overview task={task} records={records} renderRichText={renderRichText} />);
  return host;
}

interface SectionsProps {
  taskId: string;
  fileCount: number;
  activity: HTMLElement;
  files: HTMLElement;
}
const tabsByTask = new Map<string, number>();

function Sections({ taskId, fileCount, activity, files }: SectionsProps) {
  const [selected, setSelected] = useState(tabsByTask.get(taskId) ?? 0);
  const tabs = useRef<Array<HTMLButtonElement | null>>([]);
  const activityPanel = useRef<HTMLDivElement>(null);
  const filesPanel = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    activityPanel.current?.replaceChildren(activity);
    filesPanel.current?.replaceChildren(files);
  }, [activity, files]);
  const select = (index: number) => {
    tabsByTask.set(taskId, index);
    setSelected(index);
  };
  return <>
    <div className="task-tabs" role="tablist" aria-label="Task details">
      {["Activity", fileCount ? `Files ${fileCount}` : "Files"].map((label, index) => (
        <button key={label} ref={(node) => { tabs.current[index] = node; }}
          className="task-tab" type="button" name={index ? "task_files" : "task_activity"}
          id={`task-tab-${index}`} role="tab" aria-selected={selected === index}
          aria-controls={`task-panel-${index}`} tabIndex={selected === index ? 0 : -1}
          onClick={() => select(index)}
          onKeyDown={(event) => {
            const next = event.key === "Home" ? 0 : event.key === "End" ? 1
              : event.key === "ArrowLeft" || event.key === "ArrowRight" ? 1 - index : undefined;
            if (next === undefined) return;
            event.preventDefault();
            select(next);
            tabs.current[next]?.focus();
          }}>{label}</button>
      ))}
    </div>
    <div id="task-panel-0" className="task-tab-panel" role="tabpanel"
      aria-labelledby="task-tab-0" hidden={selected !== 0} ref={activityPanel} />
    <div id="task-panel-1" className="task-tab-panel files-section" role="tabpanel"
      aria-labelledby="task-tab-1" hidden={selected !== 1} ref={filesPanel} />
  </>;
}

export function createTaskSections(
  taskId: string,
  fileCount: number,
  activity: HTMLElement,
  files: HTMLElement,
): HTMLElement {
  const host = document.createElement("div");
  host.className = "task-content";
  mountLegacyView(host, <Sections taskId={taskId} fileCount={fileCount} activity={activity} files={files} />);
  return host;
}
