// Task Record activity stream for the Side Peek.
// Records stay authoritative: this view groups events and collapses long messages.
import { memo, useEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import type { AttachmentRef, BotSummary, RecordDto, TaskDetail, TaskSummary } from "../../ipc/types";
import { formatClockTime, formatDayLabel, formatFullTime, initials, taskStatusLabels } from "../../presentation";
import { AttachmentLinks } from "../../components/Attachments";
import { copyText, useContextMenu } from "../../components/ContextMenu";
import { resolveAskOutcome } from "../../components/askState";
import type { PreviewTarget } from "../../components/MediaPreview";
import { Icon } from "../../components/Icon";
import { BotAvatar } from "../../components/BotAvatar";
import { jumpToRecord, ReplyReference } from "../../components/Reply";
import { RichText, type TaskLinkProps } from "../../components/RichText";

type Content = Record<string, unknown>;
const contentOf = (record: RecordDto): Content => typeof record.content === "string" ? {} : record.content;
const textOf = (record: RecordDto): string => typeof record.content === "string" ? record.content
  : typeof record.content.text === "string" ? record.content.text
    : typeof record.content.note === "string" ? record.content.note : "";
const kindOf = (record: RecordDto) => typeof record.content === "string" ? "" : record.content.type || "";
const botName = (bots: BotSummary[], id: string) => bots.find((bot) => bot.id === id)?.name || id;
const actor = (bots: BotSummary[], id: string) => id === "owner" ? "You" : id === "tearoom" ? "System" : id.startsWith("w-") ? id : `@${botName(bots, id)}`;
const expanded = new Set<string>();
const seenSeqByTask = new Map<string, number>();

function Stamp({ seq, at }: { seq?: number; at: string }) {
  return <span className="timeline-stamp">
    {seq != null && <span className="timeline-seq">e{seq}</span>}
    {seq != null && <span aria-hidden="true">·</span>}
    <time className="timeline-time" title={formatFullTime(at)}>{formatClockTime(at)}</time>
  </span>;
}

function Woke({ bots, ids, label = "Woke" }: { bots: BotSummary[]; ids?: unknown; label?: string }) {
  if (!Array.isArray(ids) || !ids.length) return null;
  return <span className="timeline-woke">→ {label} {ids.map((id) => `@${botName(bots, String(id))}`).join(", ")}</span>;
}

function CompactEvent({ record, dot = "", text, extras = [], isNew = false }: { record: RecordDto; dot?: string; text: string; extras?: ReactNode[]; isNew?: boolean }) {
  return <div className={`timeline-event${dot ? ` ${dot}` : ""}${isNew ? " is-new" : ""}`} data-seq={record.seq}>
    <span className="timeline-rail"><span className={`timeline-dot ${dot}`.trim()} /></span>
    <div className="timeline-content">
      <div className="timeline-head"><span className="timeline-event-text">{text}</span>{extras}<Stamp seq={record.seq} at={record.at} /></div>
    </div>
  </div>;
}

const TimelineText = memo(function TimelineText({ record, text, label, links }: { record: RecordDto; text: string; label: string; links: TaskLinkProps }) {
  const key = `${record.scope_id}:${record.seq}`;
  const [open, setOpen] = useState(expanded.has(key));
  if (text.length <= 300 && text.split("\n").length <= 5) return <RichText text={text} {...links} className="timeline-body" />;
  return <div className="timeline-body">
    {!open && <div className="timeline-excerpt"><RichText text={text} {...links} /></div>}
    <details className="timeline-message-details" open={open} onToggle={(event) => {
      const next = event.currentTarget.open; setOpen(next);
      if (next) expanded.add(key); else expanded.delete(key);
    }}><summary>{label}</summary><div className="timeline-message-full"><RichText text={text} {...links} /></div></details></div>;
}, (a, b) => a.record === b.record && a.text === b.text && a.label === b.label && a.links.tasks === b.links.tasks && a.links.onTask === b.links.onTask);

function TaskUpdated({ record, content, bots, isNew }: { record: RecordDto; content: Content; bots: BotSummary[]; isNew?: boolean }) {
  const handoff = Array.isArray(content.handoff) ? content.handoff.map(String) : [];
  const parts: string[] = [];
  const title = content.title as { to?: string } | undefined;
  if (title?.to) parts.push(`renamed to “${title.to}”`);
  if (content.description_changed) parts.push("updated criteria");
  const ws = content.workspace as { to?: string | null } | undefined;
  if (ws) parts.push(ws.to ? `set workspace to ${ws.to}` : "reset workspace to auto");
  const assigned = (Array.isArray(content.assigned) ? content.assigned.map(String) : []).filter((id) => !handoff.includes(id));
  if (assigned.length) parts.push(`assigned ${assigned.map((id) => `@${botName(bots, id)}`).join(", ")}`);
  if (Array.isArray(content.unassigned) && content.unassigned.length) parts.push(`unassigned ${content.unassigned.map((id) => `@${botName(bots, String(id))}`).join(", ")}`);
  if (Array.isArray(content.tags_added) && content.tags_added.length) parts.push(`+${content.tags_added.join(" +")}`);
  if (Array.isArray(content.tags_removed) && content.tags_removed.length) parts.push(`-${content.tags_removed.join(" -")}`);
  if (handoff.length) parts.push(`handed off to ${handoff.map((id) => `@${botName(bots, id)}`).join(", ")}`);
  return <CompactEvent record={record} isNew={isNew} text={`${actor(bots, record.author)} ${parts.join(" · ") || "updated Task"}`}
    extras={[<Woke key="woke" bots={bots} ids={content.woke} label="Handoff queued for" />]} />;
}

function TaskStatus({ record, content, bots, isNew }: { record: RecordDto; content: Content; bots: BotSummary[]; isNew?: boolean }) {
  const from = content.from ? `${taskStatusLabels[String(content.from)] || content.from} → ` : "";
  const to = taskStatusLabels[String(content.to)] || String(content.to || "updated");
  const reason = content.text ? ` · ${content.text}` : "";
  const prefix = content.wake_seq ? `Wake e${content.wake_seq}${content.wake_occurrence ? `#${content.wake_occurrence}` : ""}` : actor(bots, record.author);
  const extras: ReactNode[] = [<Woke key="woke" bots={bots} ids={content.woke} />];
  if (Array.isArray(content.stopped_workers) && content.stopped_workers.length) extras.push(<span key="stopped" className="timeline-meta-chip">Stopped {content.stopped_workers.length} worker</span>);
  if (content.canceled_wake) extras.push(<span key="canceled" className="timeline-meta-chip">Canceled Wake e{String(content.canceled_wake)}</span>);
  return <CompactEvent record={record} isNew={isNew} dot={content.to === "delivered" ? "is-ok" : ""} text={`${prefix} moved ${from}${to}${reason}`} extras={extras} />;
}

const Message = memo(function Message({ record, bots, taskId, recordsById, onReply, onOpenFile, links, isNew }: { record: RecordDto; bots: BotSummary[]; taskId: string; links: TaskLinkProps; recordsById: Map<number, RecordDto>; onReply(record: RecordDto): void; onOpenFile?: (target: PreviewTarget) => void; isNew?: boolean }) {
  const openMenu = useContextMenu();
  const content = contentOf(record);
  const owner = record.author === "owner";
  const who = actor(bots, record.author);
  const mentions = Array.isArray(content.mentions) ? content.mentions.map(String) : [];
  const woke = Array.isArray(content.woke) ? content.woke.map(String) : [];
  const routed = mentions.length ? mentions : woke;
  const extraWoke = mentions.length ? woke.filter((id) => !mentions.includes(id)) : [];
  const text = textOf(record);
  const askOutcome = !owner && content.ask && typeof content.ask === "object" && mentions.includes("owner")
    ? resolveAskOutcome(record.seq, Array.from(recordsById.values()))
    : null;
  return <article className={`timeline-item timeline-message${owner ? " is-owner" : ""}${isNew ? " is-new" : ""}`} data-seq={record.seq}
    onContextMenu={(event) => {
      const selected = window.getSelection()?.toString() ?? "";
      openMenu(event, [
        ...(selected.trim() ? [{ label: "Copy selection", action: () => copyText(selected) }] : []),
        ...(text ? [{ label: "Copy text", action: () => copyText(text) }] : []),
        ...(!owner && text ? [{ kind: "separator" as const }, { label: "Reply", action: () => onReply(record) }] : []),
      ]);
    }}>
    <span className="timeline-rail">
      {owner
        ? <span className="timeline-avatar" aria-hidden="true">{initials(who.replace(/^@/, ""))}</span>
        : <BotAvatar name={who.replace(/^@/, "")} size={22} className="timeline-avatar is-bot" />}
    </span>
    <div className="timeline-content">
      <div className="timeline-head">
        <span className="timeline-author">{who}</span>
        {routed.length > 0 && <span className="timeline-route">→ {routed.map((id) => `@${botName(bots, id)}`).join(" ")}</span>}
        {content.reply_to ? <ReplyReference target={recordsById.get(Number(content.reply_to))} onJump={() => jumpToRecord(document.querySelector<HTMLElement>(".peek-scroll"), Number(content.reply_to))} /> : null}
        {!owner && text && <button className="timeline-reply-action" type="button" aria-label="Reply" title="Reply" onClick={() => onReply(record)}><Icon name="reply" size={14} /></button>}
        <Woke bots={bots} ids={extraWoke} /><Stamp seq={record.seq} at={record.at} /></div>
      {text && <TimelineText record={record} text={text} label="Show details" links={links} />}
      {Array.isArray(content.attachments) && content.attachments.length > 0 && <AttachmentLinks scope="task" id={taskId} refs={content.attachments as AttachmentRef[]} onOpenFile={onOpenFile} />}
      {askOutcome && <p className="record-meta">{askOutcome === "skipped" ? "Skipped" : "Answered"}</p>}
    </div>
  </article>;
}, (a, b) => a.record === b.record && a.bots === b.bots && a.taskId === b.taskId && a.onReply === b.onReply && a.onOpenFile === b.onOpenFile && a.isNew === b.isNew && a.links.tasks === b.links.tasks && a.links.onTask === b.links.onTask && a.recordsById.size === b.recordsById.size && a.recordsById.get(Number(contentOf(a.record).reply_to)) === b.recordsById.get(Number(contentOf(b.record).reply_to)));

function EventRecord({ record, bots, taskId, recordsById, onReply, onOpenFile, links, isNew }: { record: RecordDto; bots: BotSummary[]; taskId: string; links: TaskLinkProps; recordsById: Map<number, RecordDto>; onReply(record: RecordDto): void; onOpenFile?: (target: PreviewTarget) => void; isNew?: boolean }) {
  const content = contentOf(record);
  const kind = kindOf(record);
  if (kind === "task_created") {
    const assigned = Array.isArray(content.assignees) ? content.assignees.map((id) => `@${botName(bots, String(id))}`) : [];
    return <CompactEvent record={record} isNew={isNew} text={`${actor(bots, record.author)} created Task${assigned.length ? ` · assigned ${assigned.join(", ")}` : ""}`}
      extras={[<Woke key="woke" bots={bots} ids={content.woke} label="Handoff queued for" />]} />;
  }
  if (kind === "task_updated") return <TaskUpdated record={record} content={content} bots={bots} isNew={isNew} />;
  if (kind === "task_status") return <TaskStatus record={record} content={content} bots={bots} isNew={isNew} />;
  if (kind === "worker_policy_denied") return <CompactEvent record={record} isNew={isNew} dot="is-danger" text={`Worker blocked by policy: ${String(content.reason || content.requested || "not allowed")}`} />;
  if (kind === "session_reset") {
    const who = content.bot ? ` · @${botName(bots, String(content.bot))}` : "";
    return <div className="session-reset-divider" data-seq={record.seq} data-session-reset-bot={String(content.bot || "")} aria-label="New task session" title={formatFullTime(record.at)}><span>New task session{who}</span></div>;
  }
  return <Message record={record} bots={bots} taskId={taskId} recordsById={recordsById} links={links} onReply={onReply} onOpenFile={onOpenFile} isNew={isNew} />;
}

const WORKER_EVENT_TYPES = new Set(["worker_spawn", "worker_started", "worker_blocked", "worker_input", "worker_stop_requested", "worker_done", "worker_report"]);

function isSystemEvent(record: RecordDto): boolean {
  const content = contentOf(record);
  const kind = String(kindOf(record));
  if (kind === "task_updated") {
    return !(Array.isArray(content.handoff) && content.handoff.length > 0);
  }
  return kind === "task_created";
}

function systemEventLabel(record: RecordDto): string {
  const kind = String(kindOf(record));
  if (kind === "task_created") return "Task created";
  if (kind === "task_updated") return "Task updated";
  return "System event";
}

type TimelineEntry =
  | { type: "record"; record: RecordDto; dayLabel: string }
  | { type: "system"; records: RecordDto[]; dayLabel: string };

export function TaskTimeline({ hostKey = "local", task, loading, links, records, bots, onReply, onOpenFile }: {
  hostKey?: string; task: TaskSummary | TaskDetail; loading?: boolean; links: TaskLinkProps; records: RecordDto[]; bots: BotSummary[];
  onReply: (record: RecordDto) => void;
  onOpenFile?: (target: PreviewTarget) => void;
}) {
  const open = new Set(task.openAsks.map((ask) => ask.seq));
  const activity = records.filter((record) => !open.has(record.seq) && !WORKER_EVENT_TYPES.has(String(kindOf(record))));
  const maxSeq = activity.at(-1)?.seq ?? 0;
  const latestMaxSeqRef = useRef(maxSeq);
  latestMaxSeqRef.current = maxSeq;
  const taskKey = `${hostKey}:${task.id}`;
  const [baselineSeq, setBaselineSeq] = useState<number | null>(() => seenSeqByTask.get(taskKey) ?? null);
  useEffect(() => {
    setBaselineSeq(seenSeqByTask.get(taskKey) ?? null);
    return () => {
      seenSeqByTask.set(taskKey, Math.max(seenSeqByTask.get(taskKey) ?? 0, latestMaxSeqRef.current));
    };
  }, [taskKey]);
  if (!activity.length) return <section className="timeline-section">{loading
    ? <div className="loading-skeleton" aria-label="Loading activity" role="status"><div className="skeleton-line is-short" /><div className="skeleton-line is-long" /><div className="skeleton-line is-med" /></div>
    : <p className="muted timeline-empty">No activity yet.</p>}</section>;
  const firstNewSeq = baselineSeq == null ? null : activity.find((record) => record.seq > baselineSeq && record.author !== "owner")?.seq ?? null;
  const recordsById = new Map(records.map((record) => [record.seq, record]));
  const entries: TimelineEntry[] = [];
  let day = "";
  for (const record of activity) {
    const label = formatDayLabel(record.at);
    const showDay = label && label !== day;
    day = label || day;
    const prev = entries[entries.length - 1];
    if (isSystemEvent(record)) {
      if (prev?.type === "system" && !showDay) prev.records.push(record);
      else entries.push({ type: "system", records: [record], dayLabel: showDay ? label : "" });
    } else {
      entries.push({ type: "record", record, dayLabel: showDay ? label : "" });
    }
  }
  const entryContains = (entry: TimelineEntry, seq: number | null) => seq != null && (entry.type === "record"
    ? entry.record.seq === seq : entry.records.some((item) => item.seq === seq));
  return <section className="timeline-section"><div className="timeline-list">{entries.map((entry) => {
    const showNewDivider = entryContains(entry, firstNewSeq);
    const newDivider = showNewDivider ? <div className="timeline-new-divider" role="separator" aria-label="New activity"><span>New</span></div> : null;
    if (entry.type === "record") {
      const { record, dayLabel } = entry;
      return <div key={`${record.scope_id}:${record.seq}`}>{dayLabel && <div className="timeline-day">{dayLabel}</div>}{newDivider}
        <EventRecord record={record} bots={bots} taskId={task.id} recordsById={recordsById} links={links} onReply={onReply} onOpenFile={onOpenFile} isNew={firstNewSeq != null && record.seq >= firstNewSeq} /></div>;
    }
    const first = entry.records[0]!;
    const last = entry.records[entry.records.length - 1]!;
    const groupKey = `sys:${first.scope_id}:${first.seq}`;
    return <div key={groupKey}>{entry.dayLabel && <div className="timeline-day">{entry.dayLabel}</div>}{newDivider}
      <div className="timeline-system-group">
        <span className="timeline-rail"><span className="timeline-dot is-hollow" /></span>
        <div className="timeline-content">
          <details className="timeline-system-details" open={expanded.has(groupKey)} onToggle={(event) => {
            if (event.currentTarget.open) expanded.add(groupKey); else expanded.delete(groupKey);
          }}>
            <summary><Icon name="chevron" size={12} className="disclosure-chevron" /><span>{entry.records.length === 1 ? systemEventLabel(first) : `${entry.records.length} system events`}</span><Stamp at={last.at} /></summary>
            <div className="timeline-system-items">
              {entry.records.map((item) => <EventRecord key={`${item.scope_id}:${item.seq}`} record={item} bots={bots} taskId={task.id} recordsById={recordsById} links={links} onReply={onReply} onOpenFile={onOpenFile} isNew={firstNewSeq != null && item.seq >= firstNewSeq} />)}
            </div>
          </details>
        </div>
      </div>
    </div>;
  })}</div></section>;
}
