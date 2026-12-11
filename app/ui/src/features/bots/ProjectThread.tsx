/**
 * Direct Chat Record timeline and composer for a Bot Project.
 * This feature owns message presentation and Project-scoped mutations.
 */
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { botLiveState, deliveryHint } from "../../state/liveState";
import { formatClockTime, formatFullTime, initials, wakeScheduleLabel } from "../../presentation";
import { idempotency, transport } from "../../ipc/transport";
import type { AttachmentRef, BotSession, BotSummary, ProjectDetail, RecordContent, RecordDto, TaskSummary } from "../../ipc/types";
import { Composer, type ComposerHandle } from "../../components/Composer";
import { AttachmentLinks } from "../../components/Attachments";
import { copyText, useContextMenu } from "../../components/ContextMenu";
import { DecisionCard } from "../../components/DecisionCard";
import { Icon } from "../../components/Icon";
import { useConfirm } from "../../components/WorkspaceDialog";
import { LiveActivityStream } from "../../components/LiveActivityStream";
import type { PreviewTarget } from "../../components/MediaPreview";
import { jumpToRecord, ReplyReference } from "../../components/Reply";
import { RichText } from "../../components/RichText";
import { ThreadMinimap } from "../../components/ThreadMinimap";
import { nextStickState } from "./stickToBottom";
import { useSendMode } from "../../state/sendMode";

export interface ProjectThreadProps {
  project: ProjectDetail; loading?: boolean; records: RecordDto[]; bots: BotSummary[]; tasks?: TaskSummary[];
  onTask?: (id: string) => void; onOpenFile?: (target: PreviewTarget) => void; onTerminal?: (project: string, bot: string, name: string) => void;
  onWakeTerminal?: (project: string, seq: number, occurrence: number) => void;
  onRefresh?: () => Promise<unknown> | unknown; onError?: (error: unknown | null) => void;
}

function isSessionReset(record: RecordDto): boolean {
  return typeof record.content !== "string" && record.content.type === "session_reset";
}

function collapseSessionResets(records: RecordDto[], hasAsks: boolean): RecordDto[] {
  const collapsed: RecordDto[] = [];
  for (const record of records) {
    if (isSessionReset(record)) {
      if (!collapsed.length && !hasAsks) continue;
      if (collapsed.length && isSessionReset(collapsed.at(-1)!)) {
        collapsed[collapsed.length - 1] = record;
        continue;
      }
    }
    collapsed.push(record);
  }
  return collapsed;
}

export function ProjectThread({ project, loading, records, bots, tasks = [], onTask, onOpenFile, onTerminal, onWakeTerminal, onRefresh, onError }: ProjectThreadProps) {
  const composer = useRef<ComposerHandle>(null); const threadScrollRef = useRef<HTMLDivElement>(null);
  const stick = useRef(true); const lastScrollTop = useRef(0); const anchored = useRef(false);
  // Baseline for the entry animation: the newest Record already present when the
  // thread first renders with data. Later Records animate; loaded history does not.
  const initialMaxSeq = useRef<{ project: string; seq: number } | null>(null);
  if (!initialMaxSeq.current || initialMaxSeq.current.project !== project.id) {
    if (!loading) initialMaxSeq.current = { project: project.id, seq: records.at(-1)?.seq ?? 0 };
  }
  const optimisticSeqs = useRef<{ project: string; seqs: Set<number> }>({ project: project.id, seqs: new Set() });
  if (optimisticSeqs.current.project !== project.id) {
    optimisticSeqs.current = { project: project.id, seqs: new Set() };
  }
  const [pending, setPending] = useState<Array<{ key: string; text: string; at: string; baselineSeq: number; settledSeq?: number }>>([]);
  const members = project.bots.map((id) => bots.find((bot) => bot.id === id) || { id, name: id } as BotSummary);
  const names = new Map(members.map((bot) => [bot.id, bot.name])); const projectTasks = tasks.length ? tasks : project.tasks; const multiBot = members.length > 1;
  const act = async (operation: () => Promise<unknown>) => { onError?.(null); try { await operation(); await onRefresh?.(); return true; } catch (error) { onError?.(error); return false; } };
  const pin = () => { const el = threadScrollRef.current; if (el) { el.scrollTop = el.scrollHeight; lastScrollTop.current = el.scrollTop; } };
  useEffect(() => {
    const el = threadScrollRef.current; if (!el) return;
    const onScroll = () => { stick.current = nextStickState(stick.current, lastScrollTop.current, el); lastScrollTop.current = el.scrollTop; };
    el.addEventListener("scroll", onScroll, { passive: true });
    return () => el.removeEventListener("scroll", onScroll);
  }, []);
  // Records and the working card grow after paint (text wrapping, activity
  // detail); re-pin when their height changes, but never while the user reads up.
  useEffect(() => {
    const el = threadScrollRef.current; if (!el) return;
    const resize = new ResizeObserver(() => { if (stick.current) pin(); });
    const sync = () => { resize.disconnect(); resize.observe(el); for (const child of Array.from(el.children)) resize.observe(child); };
    sync();
    const mutations = new MutationObserver((entries) => { sync(); if (stick.current && entries.some((entry) => entry.addedNodes.length)) pin(); });
    mutations.observe(el, { childList: true });
    return () => { resize.disconnect(); mutations.disconnect(); };
  }, []);
  useLayoutEffect(() => { stick.current = true; anchored.current = false; lastScrollTop.current = 0; }, [project.id]);
  useLayoutEffect(() => {
    if (!anchored.current) {
      if (!records.length && !pending.length) return;
      anchored.current = true;
    } else if (!stick.current) return;
    pin();
  }, [project.id, records, pending.length]);
  const asks = new Map((project.openAsks || []).map((ask) => [ask.seq, ask])); const wakes = new Map((project.openWakes || []).map((wake) => [wake.seq, wake]));
  const recordMap = new Map(records.map((record) => [record.seq, record]));
  const messages = collapseSessionResets(records.filter((record) => !asks.has(record.seq)), asks.size > 0);
  const visiblePending = pending.filter((item) => {
    if (item.settledSeq != null && recordMap.has(item.settledSeq)) return false;
    return !records.some((record) => {
      if (record.author !== "owner" || record.seq <= item.baselineSeq) return false;
      const body = typeof record.content === "string" ? record.content : (record.content.text || "");
      return body.trim() === item.text.trim();
    });
  });
  const turns = messages.flatMap((record) => {
    if (isSessionReset(record)) return [];
    const text = typeof record.content === "string" ? record.content : record.content.text;
    if (!text?.trim()) return [];
    const preview = text.trim().slice(0, 240);
    return [{ seq: record.seq, title: record.author === "owner" ? "You" : names.get(record.author) || record.author,
      preview, time: formatClockTime(record.at) }];
  });
  const links = { tasks: projectTasks, onTask };
  const soleSession = members.length === 1 ? (project.botSessions || []).find((session) => session.bot === members[0]!.id) : undefined;
  const workingBot = Boolean(soleSession && botLiveState(soleSession).tone === "working");
  const sendMode = useSendMode();
  const hint = members.length === 1 ? deliveryHint([{ name: members[0]!.name, working: workingBot }], "chat", sendMode) : "Type @ to address a Bot";
  return <section className="thread-view">
    {(project.botSessions || []).filter((session) => session.attention).map((session) => <Attention key={session.bot} session={session} project={project.id} name={names.get(session.bot) || session.bot} onTerminal={onTerminal} act={act} />)}
    <div className="thread-timeline">
      <div ref={threadScrollRef} className="thread-records" data-thread-scroll="1">
        {!messages.length && !visiblePending.length && !asks.size && (loading
          ? <div className="loading-skeleton" aria-label="Loading conversation" role="status"><div className="skeleton-line is-short" /><div className="skeleton-line is-long" /><div className="skeleton-line is-med" /></div>
          : <div className="thread-empty"><span className="thread-empty-avatar">{members.length === 1 ? initials(members[0]!.name) : "T"}</span><h2 className="thread-empty-title">{members.length === 1 ? `@${members[0]!.name}` : "Your team"}</h2><p className="muted">Send a message to start.</p></div>)}
        {!!asks.size && <section className="thread-questions" aria-label="Needs your answer">{records.filter((record) => asks.has(record.seq)).map((record) => <AskCard key={record.seq} record={record} ask={asks.get(record.seq)!} project={project.id} author={names.get(record.author) || record.author} act={act} links={links} />)}</section>}
        {messages.map((record) => <Record key={record.seq} record={record} entering={initialMaxSeq.current != null && record.seq > initialMaxSeq.current.seq && !optimisticSeqs.current.seqs.has(record.seq)} project={project} names={names} links={links} wakes={wakes} recordMap={recordMap} multiBot={multiBot} composer={composer} onOpenFile={onOpenFile} act={act} onWakeTerminal={onWakeTerminal} />)}
        {visiblePending.map((item) => <article key={item.key} className="record-card is-owner is-pending"><div className="record-head"><span className="record-author is-owner">You</span><span className="record-sending inline-loading is-compact"><Icon name="spinner" size={11} className="spin-icon" />Sending…</span></div><RichText className="record-text" text={item.text} {...links} /></article>)}
        {(project.botSessions || []).filter((session) => !session.attention).map((session) => <Activity key={session.bot} session={session} name={names.get(session.bot) || session.bot} project={project.id} onTerminal={onTerminal} />)}
      </div>
      <ThreadMinimap items={turns} scrollRef={threadScrollRef} />
    </div>
    <div className="composer-dock"><Composer ref={composer} scope="project" id={project.id} storageKey={`project:${project.id}`} name="project_message" formClass="project-composer" rowClass="composer-row" ariaLabel="Direct message" submitLabel="Send" placeholder={members[0] ? `Message @${members[0].name}…` : "Send a message…"} candidates={members} recipients={(mentioned, reply) => { const target = members.find((member) => member.id === reply?.author); if (target) return [target.id]; const explicit = members.filter((member) => mentioned.has(member.name)).map((member) => member.id); return explicit.length ? explicit : members[0] ? [members[0].id] : undefined; }} description={<span className="composer-hint">{hint}</span>} send={async ({ text, to, replyTo, attachments, key, followUp }, clear) => { stick.current = true; const baselineSeq = records.at(-1)?.seq ?? 0; setPending((current) => [...current, { key, text: text || "Attachment", at: new Date().toISOString(), baselineSeq }]); onError?.(null); try { const result = await transport.projectSend({ project: project.id, text, to, quiet: !to, replyTo, attachments, followUp, idempotencyKey: key }); const settledSeq = result && typeof result === "object" && "seq" in result && typeof (result as { seq?: unknown }).seq === "number" ? (result as { seq: number }).seq : undefined; if (settledSeq != null) { optimisticSeqs.current.seqs.add(settledSeq); setPending((current) => current.map((item) => item.key === key ? { ...item, settledSeq } : item)); } clear(); await onRefresh?.(); } catch (error) { onError?.(error); } finally { setPending((current) => current.filter((item) => item.key !== key)); } }} /></div>
  </section>;
}

function Record({ record, entering, project, names, links, wakes, recordMap, multiBot, composer, onOpenFile, act, onWakeTerminal }: any) {
  const openMenu = useContextMenu();
  const content = typeof record.content === "string" ? {} : record.content as RecordContent & Record<string, any>; const body = typeof record.content === "string" ? record.content : content.text || "";
  if (content.type === "session_reset") {
    const time = record.at ? formatClockTime(record.at) : "";
    const parts = ["New session", ...(multiBot && content.bot ? [names.get(content.bot) || content.bot] : []), ...(time ? [time] : [])];
    return <div className="session-reset-divider" data-seq={record.seq} data-session-reset-bot={content.bot || ""} aria-label="New session" title={formatFullTime(record.at)}><span>{parts.join(" · ")}</span></div>;
  }
  const owner = record.author === "owner"; const author = owner ? "You" : names.get(record.author) || record.author; const wake = wakes.get(record.seq);
  const reply = content.reply_to && recordMap.get(content.reply_to); const attach = content.attachments as AttachmentRef[] | undefined;
  const replyButton = (event: React.MouseEvent<HTMLButtonElement>) => { event.stopPropagation(); composer.current?.replyTo(record, author); };
  return <article className={`record-card${owner ? " is-owner" : ""}${entering ? " is-entering" : ""}`} data-seq={record.seq}
    onContextMenu={(event) => {
      const selected = window.getSelection()?.toString() ?? "";
      openMenu(event, [
        ...(selected.trim() ? [{ label: "Copy selection", action: () => copyText(selected) }] : []),
        ...(body ? [{ label: "Copy text", action: () => copyText(body) }] : []),
        ...(!owner && !wake && body ? [{ kind: "separator" as const }, { label: "Reply", action: () => composer.current?.replyTo(record, author) }] : []),
      ]);
    }}>
    <div className="record-head"><span className={`record-author${owner ? " is-owner" : ""}`}>{author}</span>{multiBot && content.mentions?.length ? <span className="record-route">{content.mentions.map((id: string) => `@${names.get(id) || id}`).join(" ")}</span> : null}{record.at && <time className="record-time" title={formatFullTime(record.at)}>{formatClockTime(record.at)}</time>}{content.reply_to && <ReplyReference target={reply} onJump={() => jumpToRecord(document.querySelector("[data-thread-scroll]"), content.reply_to)} />}</div>
    {body && <RichText className="record-text" text={body} {...links} />}
    {attach && <AttachmentLinks scope="project" id={project.id} refs={attach} onOpenFile={onOpenFile} />}
    {!owner && !wake && body && <button type="button" className="record-reply-action" aria-label="Reply" title="Reply" onClick={replyButton}><Icon name="reply" size={14} /></button>}
    {wake && <WakeCard project={project.id} wake={wake} act={act} onWakeTerminal={onWakeTerminal} />}
    {content.ask && typeof content.ask === "object" && Array.isArray(content.mentions) && content.mentions.includes("owner") && !owner && <p className="record-meta">Answered</p>}
  </article>;
}

function AskCard({ record, ask, project, author, act, links }: any) {
  const question = ask.text || (typeof record.content === "string" ? record.content : record.content.text) || "";
  return (
    <DecisionCard
      seq={record.seq}
      authorLabel={record.author === "owner" ? "You" : `@${author}`}
      question={question}
      options={Array.isArray(ask.options) ? ask.options : []}
      links={links}
      onSubmit={(text) => act(() => transport.projectSend({
        project,
        text,
        to: [ask.author],
        replyTo: record.seq,
        idempotencyKey: idempotency("ask-reply"),
      }))}
    />
  );
}

function Attention({ session, project, name, onTerminal, act }: { session: BotSession; project: string; name: string; onTerminal?: ProjectThreadProps["onTerminal"]; act(fn: () => Promise<unknown>): Promise<boolean> }) {
  const confirm = useConfirm();
  const terminal = <button type="button" className={session.live ? "primary" : "secondary"} onClick={() => onTerminal?.(project, session.bot, name)}>Open terminal</button>;
  const restart = <button type="button" className="secondary" onClick={async () => {
    if (await confirm({ title: `Restart @${name}’s session?`, message: "It will start again automatically when there is unread work.", confirmLabel: "Fresh restart", danger: true })) {
      void act(() => transport.projectRestart({ project, bot: session.bot, confirm: true }));
    }
  }}>Fresh restart</button>;
  const retry = <button type="button" className={session.live ? "secondary" : "primary"} onClick={() => void act(() => transport.resetKnock({ project, bot: session.bot }))}>Retry delivery</button>;
  return <div className="attention-banner"><strong>Runtime attention · @{name}</strong><p>{session.attention}</p>
    {session.live ? <>{terminal}{restart}{retry}</> : <>{retry}{terminal}{restart}</>}</div>;
}
function Activity({ session, name, project, onTerminal }: { session: BotSession; name: string; project: string; onTerminal?: ProjectThreadProps["onTerminal"] }) {
  const live = botLiveState({ status: session.status, activity: undefined, unread: session.unread }, session);
  const hasStream = Boolean(live.detail || session.activityTrail?.length);
  return live.live ? <div className={`live-activity-card thread-working is-${live.tone}`}>{live.tone === "needs" ? <span className="live-dot is-needs" aria-hidden="true" /> : <span className="working-dots" aria-hidden="true"><i /><i /><i /></span>}<div className="live-activity-main"><span className="live-activity-label">{live.tone === "needs" ? `@${name} is waiting for input` : `@${name} is working`}</span>{hasStream && <LiveActivityStream trail={session.activityTrail} detail={live.detail} />}{live.tone === "working" && session.queued && <span className="live-activity-detail">Queued · delivered when @{name} finishes</span>}</div>{live.tone === "needs" && <button type="button" className="thread-working-term" onClick={() => onTerminal?.(project, session.bot, name)}>Open terminal</button>}</div> : null;
}
function WakeCard({ project, wake, act, onWakeTerminal }: any) { const when = wake.schedule ? wakeScheduleLabel(wake.schedule) : "Scheduled"; return <div className="wake-card"><span className="wake-label">Wake · {when}{wake.dormant ? " · Dormant" : ""}</span>{wake.running?.name && <button type="button" className="terminal-trigger" aria-label="Open Wake terminal" onClick={() => onWakeTerminal?.(project, wake.seq, wake.running.occurrence)}><Icon name="terminal" size={14} /></button>}<button type="button" className="secondary" aria-label={`Cancel Wake e${wake.seq}`} onClick={() => void act(() => transport.wakeCancel({ project, wakeSeq: wake.seq, idempotencyKey: idempotency("wake-cancel") }))}>Cancel</button></div>; }
