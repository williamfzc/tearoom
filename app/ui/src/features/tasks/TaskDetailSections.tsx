// Task goal, latest progress, Activity, Workers, Files, and Links sections for the Side Peek.
// All section state and markup are owned by the React task feature.
import { useEffect, useMemo, useRef, useState } from "react";
import type { ReactNode } from "react";
import type { AttachmentRef, BotSummary, RecordDto, TaskDetail, TaskSummary, WorkerDto } from "../../ipc/types";
import { TaskWorkers } from "./ActiveWorkers";
import { TaskTimeline } from "./TaskTimeline";
import { TaskLinks } from "./TaskLinks";
import { extractLinks } from "./linkExtract";
import { AttachmentLinks } from "../../components/Attachments";
import type { PreviewTarget } from "../../components/MediaPreview";
import { Icon } from "../../components/Icon";
import { jumpToRecord } from "../../components/Reply";
import { RichText, type TaskLinkProps } from "../../components/RichText";

function RichValue({ label, value, className }: { label: string; value: string; className: string }) {
  const lines = value.trim().split("\n").filter((line) => line.trim());
  const expandable = lines.length > 2 || value.length > 180;
  return <><dt className="task-overview-label">{label}</dt><dd className={className}>
    {expandable ? <details className="task-overview-details">
      <summary className="task-overview-summary">
        <Icon name="chevron" size={13} className="disclosure-chevron task-overview-chevron" />
        <span className="task-overview-preview">{lines[0]}</span>
        <span className="task-overview-collapse-label">Hide goal</span>
      </summary>
      <RichText text={value} className="task-overview-full" />
    </details> : <RichText text={value} />}
  </dd></>;
}

export function TaskOverview({ task }: { task: TaskSummary | TaskDetail }) {
  if (!task.description) return null;
  return <dl className="task-overview">
    <RichValue label="Goal" value={task.description} className="task-description criteria-box" />
  </dl>;
}

type TaskTab = "activity" | "workers" | "files" | "links";
const TABS: TaskTab[] = ["activity", "workers", "files", "links"];
const tabByTask = new Map<string, TaskTab>();

export function TaskDetailSections({ hostKey = "local", task, loading, links, records, workers, bots, onReply, onOpenFile, onTerminal, mutate, renderFiles, pendingNotes = [] }: {
  hostKey?: string; task: TaskDetail | TaskSummary; loading?: boolean; links: TaskLinkProps; records: RecordDto[]; workers: WorkerDto[];
  bots: BotSummary[]; onReply: (record: RecordDto) => void;
  onOpenFile?: (target: PreviewTarget) => void;
  onTerminal?(workerId: string, label: string): void;
  mutate(operation: () => Promise<unknown>): Promise<boolean>;
  renderFiles: () => ReactNode;
  pendingNotes?: Array<{ key: string; text: string; attachments?: AttachmentRef[]; seq?: number }>;
}) {
  const taskKey = `${hostKey}:${task.id}`;
  const [selected, setSelected] = useState<TaskTab>(() => tabByTask.get(taskKey) || "activity");
  const activityRef = useRef<HTMLDivElement>(null);
  useEffect(() => { setSelected(tabByTask.get(taskKey) || "activity"); }, [taskKey]);
  const select = (value: TaskTab) => { tabByTask.set(taskKey, value); setSelected(value); };
  const extractedLinks = useMemo(() => extractLinks(task.description, records), [task.description, records]);
  const jumpToSeq = (seq: number) => {
    select("activity");
    window.requestAnimationFrame(() => jumpToRecord(activityRef.current, seq));
  };
  const fileCount = "files" in task ? task.files.filter(Boolean).length : 0;
  const activeWorkers = workers.filter((worker) => ["pending", "launching", "running"].includes(worker.state));
  const liveTone = activeWorkers.some((worker) => worker.state === "running") ? "working"
    : activeWorkers.length ? "waking" : "";
  const workersLabel = activeWorkers.length ? `Workers ${activeWorkers.length}/${workers.length}`
    : workers.length ? `Workers ${workers.length}` : "Workers";
  const tabs: Array<{ id: TaskTab; name: string; label: string; tone?: string }> = [
    { id: "activity", name: "task_activity", label: "Activity" },
    { id: "workers", name: "task_workers", label: workersLabel, tone: liveTone },
    { id: "files", name: "task_files", label: fileCount ? `Files ${fileCount}` : "Files" },
    { id: "links", name: "task_links", label: extractedLinks.length ? `Links ${extractedLinks.length}` : "Links" },
  ];
  return <section className="task-content">
    <div className="task-tabs" role="tablist" aria-label="Task details">
      {tabs.map((tab, index) => <button
        key={tab.id} className="task-tab" type="button" name={tab.name}
        id={`task-tab-${index}`} role="tab" aria-selected={selected === tab.id}
        aria-controls={`task-panel-${index}`} tabIndex={selected === tab.id ? 0 : -1}
        onClick={() => select(tab.id)} onKeyDown={(event) => {
          const nextIndex = event.key === "Home" ? 0 : event.key === "End" ? TABS.length - 1
            : event.key === "ArrowLeft" ? (index + TABS.length - 1) % TABS.length
              : event.key === "ArrowRight" ? (index + 1) % TABS.length : undefined;
          if (nextIndex === undefined) return;
          event.preventDefault(); select(TABS[nextIndex]!);
          document.getElementById(`task-tab-${nextIndex}`)?.focus();
        }}>{tab.label}{tab.tone && <span className={`live-dot is-${tab.tone} tab-live-dot`} aria-hidden="true" />}</button>)}</div>
    <div id="task-panel-0" ref={activityRef} className="task-tab-panel" role="tabpanel"
      aria-labelledby="task-tab-0" hidden={selected !== "activity"}>
      <TaskTimeline hostKey={hostKey} task={task} loading={loading} links={links} records={records} bots={bots} onReply={onReply} onOpenFile={onOpenFile} />
      {pendingNotes.map((item) => <article className="timeline-item timeline-message is-owner is-pending" key={item.key} aria-live="polite"><span className="timeline-rail"><span className="timeline-avatar">Y</span></span><div className="timeline-content"><div className="timeline-head"><span className="timeline-author">You</span><span>{item.seq == null ? "Sending…" : "Sent · refreshing…"}</span></div>{item.text && <RichText text={item.text} {...links} className="timeline-body" />}{item.attachments?.length ? <AttachmentLinks scope="task" id={task.id} refs={item.attachments} onOpenFile={onOpenFile} /> : null}</div></article>)}
    </div>
    <div id="task-panel-1" className="task-tab-panel" role="tabpanel"
      aria-labelledby="task-tab-1" hidden={selected !== "workers"}>
      <TaskWorkers workers={workers || []} records={records} onTerminal={onTerminal} mutate={mutate} />
    </div>
    <div id="task-panel-2" className="task-tab-panel files-section" role="tabpanel"
      aria-labelledby="task-tab-2" hidden={selected !== "files"}>{renderFiles()}</div>
    <div id="task-panel-3" className="task-tab-panel links-section" role="tabpanel"
      aria-labelledby="task-tab-3" hidden={selected !== "links"}>
      <TaskLinks taskId={task.id} links={extractedLinks} bots={bots} onJumpToSeq={jumpToSeq} onOpenFile={onOpenFile} />
    </div>
  </section>;
}
