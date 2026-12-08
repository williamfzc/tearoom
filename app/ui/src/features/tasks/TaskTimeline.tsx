// Task Record activity stream for the Side Peek.
// Records stay authoritative: this view groups events and collapses long messages.
import { useState } from "react";
import type { ReactNode } from "react";
import type { AttachmentRef, BotSummary, RecordDto, TaskDetail, TaskSummary, WorkerDto } from "../../ipc/types";
import { agentDisplayName, formatClockTime, formatDayLabel, formatDuration, formatFullTime, initials, taskStatusLabels } from "../../presentation";
import { AttachmentLinks } from "../../components/Attachments";
import { jumpToRecord, ReplyReference } from "../../components/Reply";
import { RichText } from "../../components/RichText";

type Content = Record<string, unknown>;
const contentOf = (record: RecordDto): Content => typeof record.content === "string" ? {} : record.content;
const textOf = (record: RecordDto): string => typeof record.content === "string" ? record.content
  : typeof record.content.text === "string" ? record.content.text
    : typeof record.content.note === "string" ? record.content.note : "";
const kindOf = (record: RecordDto) => typeof record.content === "string" ? "" : record.content.type || "";
const firstLine = (value: string) => value.split("\n").map((line) => line.trim()).find(Boolean) || "";
const botName = (bots: BotSummary[], id: string) => bots.find((bot) => bot.id === id)?.name || id;
const actor = (bots: BotSummary[], id: string) => id === "owner" ? "You" : id === "tearoom" ? "System" : id.startsWith("w-") ? id : `@${botName(bots, id)}`;
const expanded = new Set<string>();

function Stamp({ at }: { at: string }) {
  return <time className="timeline-time" title={formatFullTime(at)}>{formatClockTime(at)}</time>;
}

function Woke({ bots, ids, label = "Woke" }: { bots: BotSummary[]; ids?: unknown; label?: string }) {
  if (!Array.isArray(ids) || !ids.length) return null;
  return <span className="timeline-woke">→ {label} {ids.map((id) => `@${botName(bots, String(id))}`).join(", ")}</span>;
}

function CompactEvent({ record, dot = "", text, extras = [] }: { record: RecordDto; dot?: string; text: string; extras?: ReactNode[] }) {
  return <div className={`timeline-event${dot ? ` ${dot}` : ""}`} data-seq={record.seq}>
    <span className={`timeline-dot ${dot}`.trim()} /><span className="timeline-event-text">{text}</span>
    {extras}<Stamp at={record.at} />
  </div>;
}

function TimelineText({ record, text, label }: { record: RecordDto; text: string; label: string }) {
  const key = `${record.scope}:${record.seq}`;
  const [open, setOpen] = useState(expanded.has(key));
  if (text.length <= 300 && text.split("\n").length <= 5) return <RichText text={text} className="timeline-body" />;
  return <div className="timeline-body"><p className="timeline-excerpt">{firstLine(text)}</p>
    <details className="timeline-message-details" open={open} onToggle={(event) => {
      const next = event.currentTarget.open; setOpen(next);
      if (next) expanded.add(key); else expanded.delete(key);
    }}><summary>{label}</summary><div className="timeline-message-full"><RichText text={text} /></div></details></div>;
}

function TaskUpdated({ record, content, bots }: { record: RecordDto; content: Content; bots: BotSummary[] }) {
  const handoff = Array.isArray(content.handoff) ? content.handoff.map(String) : [];
  const parts: string[] = [];
  const title = content.title as { to?: string } | undefined;
  if (title?.to) parts.push(`renamed to “${title.to}”`);
  if (content.description_changed) parts.push("updated criteria");
  const assigned = (Array.isArray(content.assigned) ? content.assigned.map(String) : []).filter((id) => !handoff.includes(id));
  if (assigned.length) parts.push(`assigned ${assigned.map((id) => `@${botName(bots, id)}`).join(", ")}`);
  if (Array.isArray(content.unassigned) && content.unassigned.length) parts.push(`unassigned ${content.unassigned.map((id) => `@${botName(bots, String(id))}`).join(", ")}`);
  if (Array.isArray(content.tags_added) && content.tags_added.length) parts.push(`+${content.tags_added.join(" +")}`);
  if (Array.isArray(content.tags_removed) && content.tags_removed.length) parts.push(`-${content.tags_removed.join(" -")}`);
  if (handoff.length) parts.push(`handed off to ${handoff.map((id) => `@${botName(bots, id)}`).join(", ")}`);
  return <CompactEvent record={record} text={`${actor(bots, record.author)} ${parts.join(" · ") || "updated Task"}`}
    extras={[<Woke key="woke" bots={bots} ids={content.woke} label="Handoff queued for" />]} />;
}

function TaskStatus({ record, content, bots }: { record: RecordDto; content: Content; bots: BotSummary[] }) {
  const from = content.from ? `${taskStatusLabels[String(content.from)] || content.from} → ` : "";
  const to = taskStatusLabels[String(content.to)] || String(content.to || "updated");
  const reason = content.text ? ` · ${content.text}` : "";
  const prefix = content.wake_seq ? `Wake e${content.wake_seq}${content.wake_occurrence ? `#${content.wake_occurrence}` : ""}` : actor(bots, record.author);
  const extras: ReactNode[] = [<Woke key="woke" bots={bots} ids={content.woke} />];
  if (Array.isArray(content.stopped_workers) && content.stopped_workers.length) extras.push(<span key="stopped" className="timeline-meta-chip">Stopped {content.stopped_workers.length} worker</span>);
  if (content.canceled_wake) extras.push(<span key="canceled" className="timeline-meta-chip">Canceled Wake e{String(content.canceled_wake)}</span>);
  return <CompactEvent record={record} dot={content.to === "delivered" ? "is-ok" : ""} text={`${prefix} moved ${from}${to}${reason}`} extras={extras} />;
}

function WorkerSpawn({ record, content, bots, worker }: { record: RecordDto; content: Content; bots: BotSummary[]; worker?: WorkerDto }) {
  const agent = agentDisplayName(content.command as string[]) || agentDisplayName(worker?.command) || "worker";
  const by = content.wake_seq ? `Wake e${content.wake_seq}${content.wake_occurrence ? `#${content.wake_occurrence}` : ""}` : actor(bots, record.author);
  return <article className="timeline-item is-worker" data-seq={record.seq}>
    <div className="timeline-head"><span className="timeline-author">{by} spawned {agent}</span>
      <span className="timeline-reply">{String(content.worker_id || "")}</span>
      {content.notify && content.notify !== "always" ? <span className="timeline-quiet">notify: {String(content.notify)}</span> : null}<Stamp at={record.at} /></div>
    {typeof content.prompt === "string" && content.prompt && <details className="timeline-prompt"><summary>{firstLine(content.prompt) || "View prompt"}</summary>
      <RichText text={content.prompt} className="timeline-body" /></details>}
  </article>;
}

function WorkerDone({ record, content, bots, worker }: { record: RecordDto; content: Content; bots: BotSummary[]; worker?: WorkerDto }) {
  const agent = agentDisplayName(content.command as string[]) || agentDisplayName(worker?.command) || "worker";
  const ending = String(content.ending || content.state || "settled");
  const outcome = { done: "completed", failed: "failed", empty: "empty", canceled: "canceled", lost: "lost", unconfirmed: "unconfirmed" }[ending] || ending;
  const duration = typeof content.duration_ms === "number" ? formatDuration(0, content.duration_ms)
    : typeof worker?.startedMs === "number" && typeof worker.finishedMs === "number" ? formatDuration(worker.startedMs, worker.finishedMs) : "";
  const tail = String(content.diagnostic_tail || worker?.diagnosticTail || worker?.diagnosticTail || "");
  const lastLine = tail.split("\n").map((line) => line.trim()).filter(Boolean).at(-1) || "";
  const reason = String(content.error || lastLine).replace(/\s+/g, " ").slice(0, 180);
  const text = typeof content.text === "string" ? content.text : "";
  const verdict = text.trim().match(/^(pass|fail|approved|rejected)(?=\s*[:—-]|\s*$)/i)?.[1]?.toUpperCase();
  const exit = content.exit_code ?? worker?.exitCode;
  const signal = content.signal ?? worker?.signal;
  const diagnostics = [exit != null && `exit_code: ${String(exit)}`, signal && `signal: ${String(signal)}`, tail].filter(Boolean);
  return <article className={`timeline-item is-worker is-ending-${ending}`} data-seq={record.seq}>
    <div className="timeline-head"><span className={`timeline-run-summary is-${ending}`}>{`${agent} run ${outcome}${duration ? ` · ${duration}` : ""}${ending !== "done" && reason ? ` — ${reason}` : ""}`}</span>
      {verdict && <span className={`timeline-verdict is-${verdict.toLowerCase()}`}>{verdict}</span>}
      <Woke bots={bots} ids={content.woke} />{!content.woke && content.notify_suppressed ? <span className="timeline-quiet">Quiet ({String(content.notify_suppressed)})</span> : null}
      <Stamp at={record.at} /></div>
    {text && <TimelineText record={record} text={text} label="Show full report" />}
    {diagnostics.length > 0 && <details className="diagnostic timeline-diagnostics"><summary>Diagnostics</summary><pre>{diagnostics.join("\n")}</pre></details>}
  </article>;
}

function Message({ record, bots, workers, taskId, recordsById, onReply }: { record: RecordDto; bots: BotSummary[]; workers: WorkerDto[]; taskId: string; recordsById: Map<number, RecordDto>; onReply(record: RecordDto): void }) {
  const content = contentOf(record);
  const kind = kindOf(record);
  const owner = record.author === "owner";
  const who = kind === "worker_report" ? `Report · ${agentDisplayName(workers.find((item) => item.id === String(content.worker_id))?.command) || "worker"} (${String(content.worker_id || record.author)})` : actor(bots, record.author);
  const mentions = Array.isArray(content.mentions) ? content.mentions.map(String) : [];
  const text = textOf(record);
  return <article className={`timeline-item ${kind === "worker_report" ? "is-worker" : "timeline-message"}${owner ? " is-owner" : ""}`} data-seq={record.seq}>
    <div className="timeline-head">{kind !== "worker_report" && <span className="timeline-avatar" aria-hidden="true">{initials(who.replace(/^@/, ""))}</span>}
      <span className="timeline-author">{who}</span>
      {mentions.length > 0 && <span className="timeline-route">{mentions.map((id) => `@${botName(bots, id)}`).join(" ")}</span>}
      {content.reply_to ? <ReplyReference target={recordsById.get(Number(content.reply_to))} onJump={() => jumpToRecord(document.querySelector<HTMLElement>(".peek-scroll"), Number(content.reply_to))} /> : null}
      {kind !== "worker_report" && text && <button className="timeline-reply-action" type="button" onClick={() => onReply(record)}>Reply</button>}
      <Woke bots={bots} ids={content.woke} /><Stamp at={record.at} /></div>
    {text && <TimelineText record={record} text={text} label="Show details" />}
    {Array.isArray(content.attachments) && content.attachments.length > 0 && <AttachmentLinks scope="task" id={taskId} refs={content.attachments as AttachmentRef[]} />}
  </article>;
}

function EventRecord({ record, bots, workers, taskId, recordsById, onReply }: { record: RecordDto; bots: BotSummary[]; workers: WorkerDto[]; taskId: string; recordsById: Map<number, RecordDto>; onReply(record: RecordDto): void }) {
  const content = contentOf(record);
  const kind = kindOf(record);
  const worker = workers.find((item) => item.id === String(content.worker_id || ""));
  if (kind === "task_created") {
    const assigned = Array.isArray(content.assignees) ? content.assignees.map((id) => `@${botName(bots, String(id))}`) : [];
    return <CompactEvent record={record} text={`${actor(bots, record.author)} created Task${assigned.length ? ` · assigned ${assigned.join(", ")}` : ""}`}
      extras={[<Woke key="woke" bots={bots} ids={content.woke} label="Handoff queued for" />]} />;
  }
  if (kind === "task_updated") return <TaskUpdated record={record} content={content} bots={bots} />;
  if (kind === "task_status") return <TaskStatus record={record} content={content} bots={bots} />;
  if (kind === "worker_policy_denied") return <CompactEvent record={record} dot="is-warn" text={`Worker blocked by policy: ${String(content.reason || content.requested || "not allowed")}`} />;
  if (kind === "worker_spawn") return <WorkerSpawn record={record} content={content} bots={bots} worker={worker} />;
  if (kind === "worker_started") {
    const agent = agentDisplayName(content.command as string[]) || agentDisplayName(worker?.command) || "worker";
    const wait = typeof content.queue_wait_ms === "number" && content.queue_wait_ms >= 1000 ? ` after ${formatDuration(0, content.queue_wait_ms)} queued` : "";
    return <CompactEvent record={record} dot="is-running" text={`${agent} (${String(content.worker_id || "worker")}) started${wait}`} />;
  }
  if (kind === "worker_stop_requested") {
    const agent = agentDisplayName(content.command as string[]) || agentDisplayName(worker?.command) || "worker";
    return <CompactEvent record={record} dot="is-warn" text={`${actor(bots, record.author)} stopped ${agent} (${String(content.worker_id || "worker")})${content.reason ? ` · ${String(content.reason)}` : ""}`} />;
  }
  if (kind === "worker_done") return <WorkerDone record={record} content={content} bots={bots} worker={worker} />;
  return <Message record={record} bots={bots} workers={workers} taskId={taskId} recordsById={recordsById} onReply={onReply} />;
}

export function TaskTimeline({ task, records, workers, bots, onReply }: {
  task: TaskSummary | TaskDetail; records: RecordDto[]; workers: WorkerDto[]; bots: BotSummary[];
  onReply: (record: RecordDto) => void;
}) {
  const open = new Set(task.openAsks.map((ask) => ask.seq));
  const activity = records.filter((record) => !open.has(record.seq));
  if (!activity.length) return <section className="timeline-section"><p className="muted timeline-empty">No activity yet.</p></section>;
  const recordsById = new Map(records.map((record) => [record.seq, record]));
  const resultBySeq = new Map(records.filter((record) => kindOf(record) === "worker_done" && contentOf(record).result_seq && contentOf(record).text)
    .map((record) => [Number(contentOf(record).result_seq), textOf(record)]));
  const visible = activity.filter((record) => !(kindOf(record) === "worker_report" && resultBySeq.get(record.seq) === textOf(record)));
  let day = "";
  return <section className="timeline-section"><div className="timeline-list">{visible.map((record) => {
    const label = formatDayLabel(record.at);
    const showDay = label && label !== day;
    day = label || day;
    return <div key={`${record.scope}:${record.seq}`}>{showDay && <div className="timeline-day">{label}</div>}
      <EventRecord record={record} bots={bots} workers={workers} taskId={task.id} recordsById={recordsById} onReply={onReply} /></div>;
  })}</div></section>;
}
