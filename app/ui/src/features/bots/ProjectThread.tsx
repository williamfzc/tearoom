/**
 * Direct Chat Record timeline and composer for a Bot Project.
 * This feature owns message presentation and Project-scoped mutations.
 */
import { useRef, useState } from "react";
import { botLiveState } from "../../state/liveState";
import { formatClockTime, formatFullTime, initials, needsYouLabel, taskStatusLabels } from "../../presentation";
import { idempotency, transport } from "../../ipc/transport";
import type { AttachmentRef, BotSession, BotSummary, ProjectDetail, RecordContent, RecordDto, TaskSummary } from "../../ipc/types";
import { Composer, type ComposerHandle } from "../../components/Composer";
import { AttachmentLinks } from "../../components/Attachments";
import { jumpToRecord, ReplyReference } from "../../components/Reply";
import { RichText } from "../../components/RichText";

export interface ProjectThreadProps {
  project: ProjectDetail; records: RecordDto[]; bots: BotSummary[]; tasks?: TaskSummary[];
  onTask?: (id: string) => void; onTerminal?: (project: string, bot: string, name: string) => void;
  onWakeTerminal?: (project: string, seq: number, occurrence: number) => void;
  onRefresh?: () => Promise<unknown> | unknown; onError?: (error: unknown | null) => void;
}
const expandedPlans = new Set<string>();

export function ProjectThread({ project, records, bots, tasks = [], onTask, onTerminal, onWakeTerminal, onRefresh, onError }: ProjectThreadProps) {
  const composer = useRef<ComposerHandle>(null); const members = project.bots.map((id) => bots.find((bot) => bot.id === id) || { id, name: id } as BotSummary);
  const names = new Map(members.map((bot) => [bot.id, bot.name])); const projectTasks = tasks.length ? tasks : project.tasks; const multiBot = members.length > 1;
  const act = async (operation: () => Promise<unknown>) => { onError?.(null); try { await operation(); await onRefresh?.(); } catch (error) { onError?.(error); } };
  const asks = new Map((project.openAsks || []).map((ask) => [ask.seq, ask])); const wakes = new Map((project.openWakes || []).map((wake) => [wake.seq, wake]));
  const recordMap = new Map(records.map((record) => [record.seq, record]));
  return <section className="thread-view">
    {(project.botSessions || []).filter((session) => session.attention).map((session) => <Attention key={session.bot} session={session} project={project.id} name={names.get(session.bot) || session.bot} onTerminal={onTerminal} act={act} />)}
    <div className="thread-records" data-thread-scroll="1">
      {!records.length && <div className="thread-empty"><span className="thread-empty-avatar">{members.length === 1 ? initials(members[0]!.name) : "T"}</span><h2 className="thread-empty-title">{members.length === 1 ? `@${members[0]!.name}` : "Your team"}</h2><p className="muted">Send a message to start.</p></div>}
      {!!asks.size && <section className="thread-questions" aria-label="Needs your answer">{records.filter((record) => asks.has(record.seq)).map((record) => <AskCard key={record.seq} record={record} ask={asks.get(record.seq)!} project={project.id} author={names.get(record.author) || record.author} composer={composer} act={act} />)}</section>}
      {records.filter((record) => !asks.has(record.seq)).map((record) => <Record key={record.seq} record={record} project={project} names={names} tasks={projectTasks} wakes={wakes} recordMap={recordMap} multiBot={multiBot} composer={composer} onTask={onTask} act={act} onWakeTerminal={onWakeTerminal} />)}
      {(project.botSessions || []).filter((session) => !session.attention).map((session) => <Activity key={session.bot} session={session} name={names.get(session.bot) || session.bot} project={project.id} onTerminal={onTerminal} />)}
    </div>
    <div className="composer-dock"><Composer ref={composer} scope="project" id={project.id} storageKey={`project:${project.id}`} name="project_message" formClass="project-composer" rowClass="composer-row" ariaLabel="Direct message" submitLabel="Send" placeholder={members[0] ? `Message @${members[0].name}…` : "Send a message…"} candidates={members} recipients={(mentioned, reply) => { const target = members.find((member) => member.id === reply?.author); if (target) return [target.id]; const explicit = members.filter((member) => mentioned.has(member.name)).map((member) => member.id); return explicit.length ? explicit : members[0] ? [members[0].id] : undefined; }} description={<span className="composer-hint">{members.length === 1 ? <>To <span className="composer-recipient">@{members[0]!.name}</span></> : "Type @ to address a Bot"}</span>} send={async ({ text, to, replyTo, attachments, key }, clear) => { await transport.projectSend({ project: project.id, text, to, quiet: !to, replyTo, attachments, idempotencyKey: key }); clear(); }} /></div>
  </section>;
}

function Record({ record, project, names, tasks, wakes, recordMap, multiBot, composer, onTask, act, onWakeTerminal }: any) {
  const content = typeof record.content === "string" ? {} : record.content as RecordContent & Record<string, any>; const body = typeof record.content === "string" ? record.content : content.text || "";
  if (content.type === "session_reset") return <div className="session-reset-divider" data-seq={record.seq} data-session-reset-bot={content.bot || ""} aria-label="New session" title={formatFullTime(record.at)}><span>{multiBot && content.bot ? `New session · ${names.get(content.bot) || content.bot}` : "New session"}</span></div>;
  const isPlan = /^##\s+Plan\b/.test(body.trimStart()); const owner = record.author === "owner"; const author = owner ? "You" : names.get(record.author) || record.author; const wake = wakes.get(record.seq);
  const reply = content.reply_to && recordMap.get(content.reply_to); const attach = content.attachments as AttachmentRef[] | undefined;
  const replyButton = (event: React.MouseEvent<HTMLButtonElement>) => { event.stopPropagation(); composer.current?.replyTo(record, author); };
  return <article className={`record-card${isPlan ? " record-plan" : ""}`} data-seq={record.seq}>
    <PlanRecord openKey={`${project.id}:${record.seq}`} enabled={isPlan} recordHead={<div className="record-head"><span className="record-meta">Plan</span><span className={`record-author${owner ? " is-owner" : ""}`}>{author}</span>{multiBot && content.mentions?.length ? <span className="record-route">{content.mentions.map((id: string) => `@${names.get(id) || id}`).join(" ")}</span> : null}{record.at && <time className="record-time" title={formatFullTime(record.at)}>{formatClockTime(record.at)}</time>}{content.reply_to && <ReplyReference target={reply} onJump={() => jumpToRecord(document.querySelector("[data-thread-scroll]"), content.reply_to)} />}</div>}>
      {!isPlan && <div className="record-head"><span className={`record-author${owner ? " is-owner" : ""}`}>{author}</span>{multiBot && content.mentions?.length ? <span className="record-route">{content.mentions.map((id: string) => `@${names.get(id) || id}`).join(" ")}</span> : null}{record.at && <time className="record-time" title={formatFullTime(record.at)}>{formatClockTime(record.at)}</time>}{content.reply_to && <ReplyReference target={reply} onJump={() => jumpToRecord(document.querySelector("[data-thread-scroll]"), content.reply_to)} />}</div>}
      {body && <RichText className="record-text" text={body} />}{attach && <AttachmentLinks scope="project" id={project.id} refs={attach} />}
    <TaskReferences tasks={tasks} body={body} onTask={onTask} />
    {!isPlan && !wake && body && <button type="button" className="record-reply-action" onClick={replyButton}>Reply</button>}
    {wake && <WakeCard project={project.id} wake={wake} act={act} onWakeTerminal={onWakeTerminal} />}
    {content.ask && typeof content.ask === "object" && Array.isArray(content.mentions) && content.mentions.includes("owner") && !owner && <p className="record-meta">Answered</p>}
    </PlanRecord>
  </article>;
}

function PlanRecord({ enabled, openKey, recordHead, children }: { enabled: boolean; openKey: string; recordHead: React.ReactNode; children: React.ReactNode }) {
  const [open, setOpen] = useState(expandedPlans.has(openKey));
  if (!enabled) return <>{children}</>;
  return <details open={open} onToggle={(event) => { const next = event.currentTarget.open; setOpen(next); if (next) expandedPlans.add(openKey); else expandedPlans.delete(openKey); }}><summary>{recordHead}</summary>{children}</details>;
}

function AskCard({ record, ask, project, author, composer, act }: any) {
  const reply = () => composer.current?.replyTo(record, author);
  return <div className="ask-card" data-seq={record.seq}><strong className="ask-head"><span aria-hidden="true">!</span>Needs your answer</strong><RichText className="record-text ask-question" text={ask.text || (typeof record.content === "string" ? record.content : record.content.text) || ""} />{(ask.options as string[]).length > 0 && <div className="ask-options">{(ask.options as string[]).map((option) => <button key={option} type="button" className="ask-option" onClick={() => void act(() => transport.projectSend({ project, text: option, to: [ask.author], replyTo: record.seq, idempotencyKey: idempotency("ask-reply") }))}>{option}</button>)}</div>}<button type="button" className="primary" onClick={reply}>{ask.options.length ? "Write a reply" : "Reply"}</button></div>;
}

function TaskReferences({ tasks, body, onTask }: { tasks: TaskSummary[]; body: string; onTask?: (id: string) => void }) {
  const nums = new Set<string>();
  for (const match of body.matchAll(/(?:^|[\s([{"'，。；：、])#(\d+)\b/g)) {
    const before = body.slice(Math.max(0, match.index - 12), match.index + 1).trimEnd();
    if (/(?:^|\b)(?:PR|pr|commit|step|line)$/i.test(before)) continue;
    nums.add(match[1]!);
  } const found = tasks.filter((task) => nums.has(String(task.number))); return found.length ? <div className="record-tasks">{found.map((task) => { const reason = task.needsYou[0]?.reason; const sub = reason ? needsYouLabel(reason) : task.workers.active ? `${task.workers.active} running` : task.statusNote || taskStatusLabels[task.status] || task.status; return <button key={task.id} type="button" className={`task-card${reason ? " needs-you" : ""}`} data-task-id={task.id} onClick={() => onTask?.(task.id)}><span className="task-card-icon"><span className={`status-dot ${reason ? "needs-you" : task.status.replace("_", "-")}`} /></span><span className="task-card-body"><span className="task-card-num">#{task.number}</span><span className="task-card-title">{task.title}</span><span className="task-card-sub">{sub}</span></span><span className="task-card-chevron" aria-hidden="true">›</span></button>; })}</div> : null; }
function Attention({ session, project, name, onTerminal, act }: { session: BotSession; project: string; name: string; onTerminal?: ProjectThreadProps["onTerminal"]; act(fn: () => Promise<unknown>): Promise<void> }) {
  const terminal = <button type="button" className={session.live ? "primary" : "secondary"} onClick={() => onTerminal?.(project, session.bot, name)}>Open terminal</button>;
  const restart = <button type="button" className="secondary" onClick={() => { if (window.confirm(`Replace @${name}’s session? It starts again when there is unread work.`)) void act(() => transport.projectRestart({ project, bot: session.bot, confirm: true })); }}>Fresh restart</button>;
  const retry = <button type="button" className={session.live ? "secondary" : "primary"} onClick={() => void act(() => transport.resetKnock({ project, bot: session.bot }))}>Retry delivery</button>;
  return <div className="attention-banner"><strong>Runtime attention · @{name}</strong><p>{session.attention}</p>
    {session.live ? <>{terminal}{restart}{retry}</> : <>{retry}{terminal}{restart}</>}</div>;
}
function Activity({ session, name, project, onTerminal }: { session: BotSession; name: string; project: string; onTerminal?: ProjectThreadProps["onTerminal"] }) { const live = botLiveState({ status: session.status, activity: undefined, unread: session.unread }, session); return live.live ? <div className={`live-activity-card thread-working is-${live.tone}`}><div className="live-activity-main"><span className="live-activity-label">{live.tone === "needs" ? `@${name} is waiting for input` : live.tone === "working" ? `@${name} is working` : `Waking @${name}…`}</span>{live.detail && <span className="live-activity-detail">{live.detail}</span>}</div><button type="button" className="thread-working-term" onClick={() => onTerminal?.(project, session.bot, name)}>Open terminal</button></div> : null; }
function WakeCard({ project, wake, act, onWakeTerminal }: any) { const schedule = wake.schedule; const secs = schedule?.seconds; const when = !schedule ? "Scheduled" : schedule.kind === "at" ? new Date(schedule.at).toLocaleString() : schedule.kind === "now" ? "Now" : `${schedule.kind} ${secs && secs % 60 === 0 ? `${secs / 60}m` : `${secs}s`}`; return <div className="wake-card"><span className="wake-label">Wake · {when}{wake.dormant ? " · Dormant" : ""}</span>{wake.running?.name && <button type="button" className="terminal-trigger" aria-label="Open Wake terminal" onClick={() => onWakeTerminal?.(project, wake.seq, wake.running.occurrence)}>&gt;_</button>}<button type="button" className="secondary" aria-label={`Cancel Wake e${wake.seq}`} onClick={() => void act(() => transport.wakeCancel({ project, wakeSeq: wake.seq, idempotencyKey: idempotency("wake-cancel") }))}>Cancel</button></div>; }
