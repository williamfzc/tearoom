/**
 * Direct Chat Record timeline and composer for a Bot Project.
 * This feature owns message presentation and Project-scoped mutations.
 */
import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { botLiveState, deliveryHint } from "../../state/liveState";
import { formatClockTime, formatFullTime, wakeScheduleLabel } from "../../presentation";
import { idempotency, transport } from "../../ipc/transport";
import type { AttachmentRef, BotSession, BotSummary, OpenAsk, ProjectDetail, QueuedMessageDto, RecordContent, RecordDto, TaskSummary } from "../../ipc/types";
import { Composer, type ComposerHandle, type ComposerSlashCommand } from "../../components/Composer";
import { ComposerQueueTray, steerQueuedMessages, useQueueDeliveryFeedback } from "../../components/ComposerQueueTray";
import { AttachmentLinks } from "../../components/Attachments";
import { copyText, useContextMenu } from "../../components/ContextMenu";
import { askReplyTarget, resolveActiveAskIndex, resolveAskOutcome } from "../../components/askState";
import { Icon } from "../../components/Icon";
import { BotAvatar } from "../../components/BotAvatar";
import { useConfirm } from "../../components/WorkspaceDialog";
import { normalizeActivityTrail } from "../../components/LiveActivityStream";
import type { PreviewTarget } from "../../components/MediaPreview";
import { jumpToRecord, ReplyReference, replyTarget } from "../../components/Reply";
import { RichText } from "../../components/RichText";
import { ThreadMinimap } from "../../components/ThreadMinimap";
import { ThreadAskDock } from "./ThreadAskDock";
import { nextStickState } from "./stickToBottom";
import { pendingDisplayText, reconcilePendingMessages, reconcilePendingQueue, useSendMode, type PendingMessage, type PendingQueueEntry } from "../../state/sendMode";

const EMPTY_QUEUE: QueuedMessageDto[] = [];
const EMPTY_ASKS: OpenAsk[] = [];

export interface ProjectThreadProps {
  hostKey?: string; project: ProjectDetail; loading?: boolean; records: RecordDto[]; bots: BotSummary[]; tasks?: TaskSummary[];
  onTask?: (id: string) => void; onOpenFile?: (target: PreviewTarget) => void; onTerminal?: (project: string, bot: string, name: string) => void;
  onWakeTerminal?: (project: string, seq: number, occurrence: number) => void;
  onRefresh?: () => Promise<unknown> | unknown; onError?: (error: unknown | null) => void;
  stopAction?: { onStop: () => void; pending: boolean };
  slashCommands?: ComposerSlashCommand[]; onSlashCommand?: (text: string) => Promise<boolean>;
}

export type ThreadTimelineItem =
  | { kind: "ask"; record: RecordDto; ask: OpenAsk }
  | { kind: "record"; record: RecordDto };

function isSessionReset(record: RecordDto): boolean {
  return typeof record.content !== "string" && record.content.type === "session_reset";
}

export function buildThreadTimeline(records: RecordDto[], openAsks?: OpenAsk[]): ThreadTimelineItem[] {
  const asks = new Map((openAsks || []).map((ask) => [ask.seq, ask]));
  const collapsed: RecordDto[] = [];
  for (const record of records) {
    if (isSessionReset(record)) {
      if (!collapsed.length) continue;
      if (isSessionReset(collapsed.at(-1)!)) {
        collapsed[collapsed.length - 1] = record;
        continue;
      }
    }
    collapsed.push(record);
  }
  return collapsed.map((record) => {
    const ask = asks.get(record.seq);
    return ask ? { kind: "ask", record, ask } : { kind: "record", record };
  });
}

export function buildMinimapTurns(timeline: ThreadTimelineItem[], names: Map<string, string>) {
  return timeline.flatMap((entry) => {
    const { record } = entry;
    if (isSessionReset(record)) return [];
    const raw = entry.kind === "ask"
      ? (entry.ask.text || (typeof record.content === "string" ? record.content : record.content.text) || entry.ask.questions?.[0]?.question || "")
      : (typeof record.content === "string" ? record.content : record.content.text);
    if (!raw?.trim()) return [];
    return [{ seq: record.seq, title: record.author === "owner" ? "You" : names.get(record.author) || record.author, preview: raw.trim().slice(0, 240), time: formatClockTime(record.at) }];
  });
}

export function ProjectThread({ hostKey = "local", project, loading, records, bots, tasks = [], onTask, onOpenFile, onTerminal, onWakeTerminal, onRefresh, onError, stopAction, slashCommands, onSlashCommand }: ProjectThreadProps) {
  const composer = useRef<ComposerHandle>(null); const threadScrollRef = useRef<HTMLDivElement>(null);
  const flushingQueue = useRef(false);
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
  const [pending, setPending] = useState<Array<PendingMessage & { at: string }>>([]);
  const [pendingQueue, setPendingQueue] = useState<PendingQueueEntry[]>([]);
  const [askSelection, setAskSelection] = useState<{ seq: number | null; index: number }>({ seq: null, index: 0 });
  const [askDockExpanded, setAskDockExpanded] = useState(true);
  const { feedback: queueFeedback, report: reportQueueFeedback, clear: clearQueueFeedback } = useQueueDeliveryFeedback();
  const openAsks = project.openAsks ?? EMPTY_ASKS;
  const queuedMessages = project.queuedMessages ?? EMPTY_QUEUE;
  useEffect(() => { setPendingQueue((items) => { const remaining = reconcilePendingQueue(items, queuedMessages, records); return remaining.length === items.length ? items : remaining; }); }, [queuedMessages, records]);
  const members = project.bots.map((id) => bots.find((bot) => bot.id === id) || { id, name: id } as BotSummary);
  const names = useMemo(() => new Map(members.map((bot) => [bot.id, bot.name])), [project.bots, bots]); const projectTasks = tasks.length ? tasks : project.tasks; const multiBot = members.length > 1;
  const act = useCallback(async (operation: () => Promise<unknown>) => { onError?.(null); try { await operation(); await onRefresh?.(); return true; } catch (error) { onError?.(error); return false; } }, [onError, onRefresh]);
  const refreshLater = () => { void Promise.resolve().then(() => onRefresh?.()).catch((error) => onError?.(error)); };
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
  useLayoutEffect(() => { stick.current = true; anchored.current = false; lastScrollTop.current = 0; setAskSelection({ seq: null, index: 0 }); setAskDockExpanded(true); }, [project.id]);
  const activeAskIndex = resolveActiveAskIndex(openAsks, askSelection.seq, askSelection.index);
  const activeAsk = activeAskIndex >= 0 ? openAsks[activeAskIndex]! : null;
  const selectAsk = useCallback((seq: number) => {
    const idx = openAsks.findIndex((ask) => ask.seq === seq);
    setAskSelection({ seq, index: idx >= 0 ? idx : 0 });
  }, [openAsks]);
  const focusAsk = useCallback((seq: number) => { selectAsk(seq); setAskDockExpanded(true); }, [selectAsk]);
  useLayoutEffect(() => {
    if (!anchored.current) {
      if (!records.length && !pending.length) return;
      anchored.current = true;
    } else if (!stick.current) return;
    pin();
  }, [project.id, records, pending.length]);
  const wakes = useMemo(() => new Map((project.openWakes || []).map((wake) => [wake.seq, wake])), [project.openWakes]);
  const recordMap = useMemo(() => new Map(records.map((record) => [record.seq, record])), [records]);
  const defaultAskReply = useMemo(() => activeAsk ? askReplyTarget(activeAsk, names, recordMap.get(activeAsk.seq)) : null, [activeAsk, names, recordMap]);
  useEffect(() => { setPending((items) => { const remaining = reconcilePendingMessages(items, records); return remaining.length === items.length ? items : remaining; }); }, [records]);
  const timeline = buildThreadTimeline(records, project.openAsks);
  const visiblePending = useMemo(() => reconcilePendingMessages(pending, records), [pending, records]);
  const turns = buildMinimapTurns(timeline, names);
  const links = useMemo(() => ({ tasks: projectTasks, onTask }), [projectTasks, onTask]);
  const activeSessions = (project.botSessions || []).filter((session) => !session.attention && botLiveState(session).live);
  const workingBotIds = new Set((project.botSessions || []).filter((session) => botLiveState(session).tone === "working").map((session) => session.bot));
  const optimisticQueue = useMemo(() => reconcilePendingQueue(pendingQueue, queuedMessages, records).map((entry) => entry.item), [pendingQueue, queuedMessages, records]);
  const pendingQueueIds = new Set(optimisticQueue.map((item) => item.id));
  const soleSession = members.length === 1 ? (project.botSessions || []).find((session) => session.bot === members[0]!.id) : undefined;
  const workingBot = Boolean(soleSession && botLiveState(soleSession).tone === "working");
  const sendMode = useSendMode();
  const hint = members.length === 1 ? deliveryHint([{ name: members[0]!.name, working: workingBot }], "chat", sendMode) : "Type @ to address a Bot";
  const editQueued = async (item: QueuedMessageDto, nextText?: string) => {
    if (nextText !== undefined) return act(() => transport.queueUpdate({ scopeType: "project", id: item.id, text: nextText }));
    const ok = await act(() => transport.queueCancel({ scopeType: "project", id: item.id }));
    if (ok) {
      const replyRec = item.content.reply_to ? recordMap.get(item.content.reply_to) : undefined;
      const reply = replyRec ? replyTarget(replyRec, replyRec.author === "owner" ? "You" : names.get(replyRec.author) || replyRec.author) : null;
      composer.current?.loadDraft({ text: item.content.text || "", reply, attachments: item.content.attachments });
    }
    return ok;
  };
  const sendQueuedNow = async () => {
    if (flushingQueue.current || !queuedMessages.length) return;
    flushingQueue.current = true; onError?.(null); clearQueueFeedback();
    try { reportQueueFeedback(await steerQueuedMessages(queuedMessages, (item) => transport.queueSendNow({ scopeType: "project", id: item.id }), () => transport.queueSteerAll({ scopeType: "project", scopeId: project.id }))); }
    catch (error) { onError?.(error); }
    finally { flushingQueue.current = false; await onRefresh?.(); }
  };
  const interruptQueued = (id?: string) => { clearQueueFeedback(); return act(async () => { const r = await transport.queueInterruptAndSend({ scopeType: "project", scopeId: project.id, id }); reportQueueFeedback(r); return r; }); };
  const hasWorkingBot = workingBotIds.size > 0;
  return <section className="thread-view">
    {(project.botSessions || []).filter((session) => session.attention).map((session) => <Attention key={session.bot} session={session} project={project.id} name={names.get(session.bot) || session.bot} onTerminal={onTerminal} act={act} />)}
    <div className="thread-timeline">
      <div ref={threadScrollRef} className="thread-records" data-thread-scroll="1">
        <ThreadRecords timeline={timeline} visiblePending={visiblePending} loading={loading} project={project} members={members} names={names} links={links} wakes={wakes} recordMap={recordMap} multiBot={multiBot} composer={composer} onOpenFile={onOpenFile} act={act} onWakeTerminal={onWakeTerminal} onFocusAsk={focusAsk} isEntering={(seq: number) => initialMaxSeq.current != null && seq > initialMaxSeq.current.seq && !optimisticSeqs.current.seqs.has(seq)} />
      </div>
      <ThreadMinimap items={turns} scrollRef={threadScrollRef} />
    </div>
    <div className="composer-dock">
      <ThreadAskDock project={project.id} openAsks={openAsks} recordMap={recordMap} names={names} links={links} act={act} activeSeq={activeAsk?.seq ?? null} onSelectSeq={selectAsk} expanded={askDockExpanded} onExpandedChange={setAskDockExpanded} onJump={(seq) => jumpToRecord(threadScrollRef.current, seq)} />
      <WorkingStrip sessions={activeSessions} names={names} projectId={project.id} onTerminal={onTerminal} />
      <ComposerQueueTray
        scope="project"
        scopeId={project.id}
        items={[...queuedMessages, ...optimisticQueue]}
        pendingIds={pendingQueueIds}
        hasComposerDraft={() => Boolean(composer.current?.hasDraft())}
        onSendNow={(item) => { clearQueueFeedback(); return act(async () => { const r = await transport.queueSendNow({ scopeType: "project", id: item.id }); reportQueueFeedback(r); return r; }); }}
        onSendAllNow={queuedMessages.length ? sendQueuedNow : undefined}
        onInterruptItem={hasWorkingBot ? (item) => interruptQueued(item.id) : undefined}
        onInterruptAndSend={hasWorkingBot && queuedMessages.length ? () => interruptQueued() : undefined}
        onEdit={editQueued}
        onCancel={(item) => act(() => transport.queueCancel({ scopeType: "project", id: item.id }))}
        onResume={() => act(() => transport.queueResume({ scopeType: "project", scopeId: project.id }))}
      />
      <Composer ref={composer} scope="project" id={project.id} storageKey={`${hostKey}:project:${project.id}`} name="project_message" formClass="project-composer" rowClass="composer-row" ariaLabel="Direct message" submitLabel="Send" placeholder={members[0] ? `Message @${members[0].name}…` : "Send a message…"} candidates={members} slashCommands={slashCommands} defaultAskReply={defaultAskReply} stopAction={multiBot ? undefined : stopAction} recipients={(mentioned, reply) => { const target = members.find((member) => member.id === reply?.author); if (target) return [target.id]; const explicit = members.filter((member) => mentioned.has(member.name)).map((member) => member.id); return explicit.length ? explicit : members[0] ? [members[0].id] : undefined; }} description={queueFeedback ? <span className="composer-hint composer-queue-feedback" role="status">{queueFeedback}</span> : <span className="composer-hint">{hint}</span>} onSteerQueue={queuedMessages.length ? sendQueuedNow : undefined} send={async ({ text, to, replyTo, attachments, key, followUp }, clear) => {
        if (!attachments.length && !replyTo && onSlashCommand) { onError?.(null); try { if (await onSlashCommand(text)) { clear(); return; } } catch (error) { onError?.(error); return; } }
        const targetBots = to?.length ? to : members[0] ? [members[0].id] : [];
        onError?.(null);
        if (!followUp && targetBots.some((id) => workingBotIds.has(id))) {
          const at = new Date().toISOString();
          const item: QueuedMessageDto = { id: key, scopeType: "project", scopeId: project.id, author: "owner", targetBots, content: { text, reply_to: replyTo, attachments }, position: queuedMessages.length, paused: false, created: at, updated: at };
          setPendingQueue((current) => [...current, { item, confirmed: false, baselineSeq: records.at(-1)?.seq ?? 0, baselineQueueIds: queuedMessages.map((entry) => entry.id) }]);
          try {
            const result = await transport.queueEnqueue({ scopeType: "project", scopeId: project.id, text, to, replyTo, attachments });
            setPendingQueue((current) => current.map((entry) => entry.item.id === key ? { ...entry, item: result, confirmed: true } : entry));
            clear(); void Promise.resolve().then(() => onRefresh?.()).catch((error) => onError?.(error)).then(() => transport.projectDetail({ project: project.id })).then((detail) => { if (!detail.queuedMessages?.some((item) => item.id === result.id)) setPendingQueue((items) => items.filter((entry) => entry.item.id !== result.id)); }).catch((error) => onError?.(error));
          } catch (error) { setPendingQueue((current) => current.filter((entry) => entry.item.id !== key)); onError?.(error); }
          return;
        }
        stick.current = true; const baselineSeq = records.at(-1)?.seq ?? 0; setPending((current) => [...current, { key, text, attachments, attachmentCount: attachments.length, replyTo, at: new Date().toISOString(), baselineSeq }]);
        try { const result = await transport.projectSend({ project: project.id, text, to, quiet: !to, replyTo, attachments, followUp, idempotencyKey: key }); const settledSeq = result && typeof result === "object" && "seq" in result && typeof (result as { seq?: unknown }).seq === "number" ? (result as { seq: number }).seq : undefined; if (settledSeq != null) { optimisticSeqs.current.seqs.add(settledSeq); setPending((current) => current.map((item) => item.key === key ? { ...item, settledSeq } : item)); } clear(); refreshLater(); } catch (error) { setPending((current) => current.filter((item) => item.key !== key)); onError?.(error); }
      }} />
    </div>
  </section>;
}

export function ThreadRecords({ timeline, visiblePending = [], loading, project, members, names, links, wakes = new Map(), recordMap = new Map(), multiBot = false, composer, onOpenFile, act, onWakeTerminal, onFocusAsk, isEntering }: any) {
  return <>
    {!timeline.length && !visiblePending.length && !(project.openAsks?.length) && (loading
      ? <div className="loading-skeleton" aria-label="Loading conversation" role="status"><div className="skeleton-line is-short" /><div className="skeleton-line is-long" /><div className="skeleton-line is-med" /></div>
      : <div className="thread-empty">{members.length === 1 ? <BotAvatar name={members[0]!.name} size={44} className="thread-empty-avatar is-bot" /> : <span className="thread-empty-avatar">T</span>}<h2 className="thread-empty-title">{members.length === 1 ? `@${members[0]!.name}` : "Your team"}</h2><p className="muted">Send a message to start.</p></div>)}
    {timeline.map((entry: ThreadTimelineItem) => <Record key={entry.record.seq} record={entry.record} openAsk={entry.kind === "ask" ? entry.ask : undefined} onFocusAsk={onFocusAsk} entering={Boolean(isEntering?.(entry.record.seq))} project={project.id} names={names} links={links} wakes={wakes} recordMap={recordMap} askOutcome={resolveAskOutcome(entry.record.seq, Array.from(recordMap.values()))} multiBot={multiBot} composer={composer} onOpenFile={onOpenFile} act={act} onWakeTerminal={onWakeTerminal} />)}
    {visiblePending.map((item: PendingMessage) => { const body = pendingDisplayText(item); return <article key={item.key} className="record-card is-owner is-pending"><div className="record-head"><span className="record-author is-owner">You</span><span className="record-sending inline-loading is-compact"><Icon name="spinner" size={11} className="spin-icon" />Sending…</span></div>{body && <RichText className="record-text" text={body} {...links} />}{item.attachments?.length ? <AttachmentLinks scope="project" id={project.id} refs={item.attachments} onOpenFile={onOpenFile} /> : null}</article>; })}
  </>;
}

const Record = memo(function Record({ record, openAsk, onFocusAsk, entering, project, names, links, wakes, recordMap, askOutcome, multiBot, composer, onOpenFile, act, onWakeTerminal }: any) {
  const openMenu = useContextMenu();
  const content = typeof record.content === "string" ? {} : record.content as RecordContent & Record<string, any>;
  const body = (typeof record.content === "string" ? record.content : content.text || "") || openAsk?.text || openAsk?.questions?.[0]?.question || "";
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
    {attach && <AttachmentLinks scope="project" id={project} refs={attach} onOpenFile={onOpenFile} />}
    {!owner && !wake && body && <button type="button" className="record-reply-action" aria-label="Reply" title="Reply" onClick={replyButton}><Icon name="reply" size={14} /></button>}
    {wake && <WakeCard project={project} wake={wake} act={act} onWakeTerminal={onWakeTerminal} />}
    {openAsk ? <p className="record-meta"><button type="button" className="record-ask-link" onClick={() => onFocusAsk?.(openAsk.seq)}><span className="live-dot is-needs" aria-hidden="true" />Needs your answer</button></p>
      : content.ask && typeof content.ask === "object" && Array.isArray(content.mentions) && content.mentions.includes("owner") && !owner && askOutcome && <p className="record-meta">{askOutcome === "skipped" ? "Skipped" : "Answered"}</p>}
  </article>;
});

function Attention({ session, project, name, onTerminal, act }: { session: BotSession; project: string; name: string; onTerminal?: ProjectThreadProps["onTerminal"]; act(fn: () => Promise<unknown>): Promise<boolean> }) {
  const confirm = useConfirm();
  const terminal = onTerminal && <button type="button" data-drawer-trigger className={session.live ? "primary" : "secondary"} onClick={() => onTerminal?.(project, session.bot, name)}>Open terminal</button>;
  const restart = <button type="button" className="secondary" onClick={async () => {
    if (await confirm({ title: `Restart @${name}’s session?`, message: "It will start again automatically when there is unread work.", confirmLabel: "Fresh restart", danger: true })) {
      void act(() => transport.projectRestart({ project, bot: session.bot, confirm: true }));
    }
  }}>Fresh restart</button>;
  const retry = <button type="button" className={session.live ? "secondary" : "primary"} onClick={() => void act(() => transport.resetKnock({ project, bot: session.bot }))}>Retry delivery</button>;
  return <div className="attention-banner"><strong>Runtime attention · @{name}</strong><p>{session.attention}</p>
    <div className="inline-form">{session.live ? <>{terminal}{restart}{retry}</> : <>{retry}{terminal}{restart}</>}</div></div>;
}
export function WorkingStrip({ sessions, names, projectId, onTerminal }: { sessions: BotSession[]; names: Map<string, string>; projectId: string; onTerminal?: ProjectThreadProps["onTerminal"] }) {
  if (!sessions.length) return null;
  return <div className="working-strips" aria-live="polite">{sessions.map((session) => {
    const name = names.get(session.bot) || session.bot;
    const live = botLiveState({ status: session.status, activity: undefined, unread: session.unread }, session);
    const latest = normalizeActivityTrail(session.activityTrail, live.detail, 1).at(-1) ?? "";
    const inner = <>
      {live.tone === "needs" ? <span className="live-dot is-needs" aria-hidden="true" /> : <Icon name="spinner" size={13} className="spin-icon" />}
      <span className="working-strip-label">{live.tone === "needs" ? `@${name} is waiting for input` : `@${name} is working`}</span>
      {latest && <span className="working-strip-detail" title={latest}>· {latest}</span>}
    </>;
    return onTerminal
      ? <button type="button" data-drawer-trigger key={session.bot} className={`working-strip is-clickable is-${live.tone}`} aria-label={`Open @${name} terminal`} title={`Open @${name} terminal`} onClick={() => onTerminal(projectId, session.bot, name)}>{inner}<Icon name="terminal" size={13} className="direct-cue" /></button>
      : <div key={session.bot} className={`working-strip is-${live.tone}`}>{inner}</div>;
  })}</div>;
}
export function WakeCard({ project, wake, act, onWakeTerminal }: any) {
  const when = wake.schedule ? wakeScheduleLabel(wake.schedule) : "Scheduled";
  const label = `Wake · ${when}${wake.dormant ? " · Dormant" : ""}`;
  return <div className="wake-card">
    {wake.running?.name && onWakeTerminal
      ? <button type="button" data-drawer-trigger className="wake-label is-clickable" aria-label={`Open Wake e${wake.seq} terminal`} title={`Open Wake e${wake.seq} terminal`} onClick={() => onWakeTerminal(project, wake.seq, wake.running.occurrence)}><span className="live-dot is-working" aria-hidden="true" /><span className="wake-label-text">{label}</span><Icon name="terminal" size={13} className="direct-cue" /></button>
      : <span className="wake-label">{label}</span>}
    <button type="button" className="secondary" aria-label={`Cancel Wake e${wake.seq}`} onClick={() => void act(() => transport.wakeCancel({ project, wakeSeq: wake.seq, idempotencyKey: idempotency("wake-cancel") }))}>Cancel</button>
  </div>;
}
