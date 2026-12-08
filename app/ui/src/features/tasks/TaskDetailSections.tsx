// Task goal, latest progress, Activity, and Files sections for the Side Peek.
// All section state and markup are owned by the React task feature.
import { useEffect, useState } from "react";
import type { ReactNode } from "react";
import type { RecordDto, TaskDetail, TaskSummary } from "../../ipc/types";
import { TaskTimeline } from "./TaskTimeline";
import { RichText } from "../../components/RichText";

function progressText(task: TaskSummary | TaskDetail, records: RecordDto[]): string {
  const report = [...records].reverse().find(({ author, content }) => {
    if (!content || typeof content === "string" || typeof content.text !== "string"
      || !content.text.trim() || content.ask) return false;
    return ["task_status", "worker_report", "worker_done"].includes(String(content.type))
      || (!content.type && author !== "owner" && author !== "tearoom");
  });
  const content = report?.content;
  return (content && typeof content !== "string" ? content.text : undefined)
    || ("statusNote" in task ? task.statusNote : undefined)
    || ("status_note" in task ? task.status_note : undefined) || "";
}

function RichValue({ label, value, className }: { label: string; value: string; className: string }) {
  const lines = value.trim().split("\n").filter((line) => line.trim());
  const expandable = lines.length > 2 || value.length > 180;
  return <><dt className="task-overview-label">{label}</dt><dd className={className}>
    {expandable ? <details className="task-overview-details"><summary>{lines[0]}</summary><RichText text={value} className="task-overview-full" /></details> : <RichText text={value} />}
  </dd></>;
}

export function TaskOverview({ task, records }: { task: TaskSummary | TaskDetail; records: RecordDto[] }) {
  const progress = progressText(task, records);
  return <dl className="task-overview">
    {task.description && <RichValue label="Goal" value={task.description} className="task-description criteria-box" />}
    {progress && <RichValue label="Progress" value={progress} className="task-progress" />}
  </dl>;
}

const tabByTask = new Map<string, boolean>();

export function TaskDetailSections({ task, records, workers, bots, onReply, renderFiles }: {
  task: TaskDetail | TaskSummary; records: RecordDto[]; workers: TaskDetail["workers"];
  bots: import("../../ipc/types").BotSummary[]; onReply: (record: RecordDto) => void;
  renderFiles: () => ReactNode;
}) {
  const [selected, setSelected] = useState(() => tabByTask.get(task.id) || false);
  useEffect(() => { setSelected(tabByTask.get(task.id) || false); }, [task.id]);
  const select = (value: boolean) => { tabByTask.set(task.id, value); setSelected(value); };
  const fileCount = "files" in task ? task.files.filter(Boolean).length : 0;
  return <section className="task-content">
    <div className="task-tabs" role="tablist" aria-label="Task details">
      {["Activity", fileCount ? `Files ${fileCount}` : "Files"].map((label, index) => <button
        key={label} className="task-tab" type="button" name={index ? "task_files" : "task_activity"}
        id={`task-tab-${index}`} role="tab" aria-selected={selected === Boolean(index)}
        aria-controls={`task-panel-${index}`} tabIndex={selected === Boolean(index) ? 0 : -1}
        onClick={() => select(Boolean(index))} onKeyDown={(event) => {
          const next = event.key === "Home" ? false : event.key === "End" ? true
            : event.key === "ArrowLeft" || event.key === "ArrowRight" ? !Boolean(index) : undefined;
          if (next === undefined) return;
          event.preventDefault(); select(next);
          document.getElementById(`task-tab-${Number(next)}`)?.focus();
        }}>{label}</button>)}</div>
    <div id="task-panel-0" className="task-tab-panel" role="tabpanel"
      aria-labelledby="task-tab-0" hidden={selected}>
      <TaskTimeline task={task} records={records} workers={workers || []} bots={bots} onReply={onReply} />
    </div>
    <div id="task-panel-1" className="task-tab-panel files-section" role="tabpanel"
      aria-labelledby="task-tab-1" hidden={!selected}>{renderFiles()}</div>
  </section>;
}
