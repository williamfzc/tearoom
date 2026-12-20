// Focused Task Side Peek in the Outside UI layer.
// Owns task status, assignment, decisions, activity, and the comment dock.
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import type { AttachmentRef, BotSession, BotSummary, ProjectStatus, ProjectWake, QueuedMessageDto, RecordDto, TaskDetail, TaskSummary, WorkerDto } from "../../ipc/types";
import { transport, idempotency } from "../../ipc/transport";
import { botLiveState, deliveryHint } from "../../state/liveState";
import { pendingDisplayText, reconcilePendingMessages, reconcilePendingQueue, useSendMode, type PendingMessage, type PendingQueueEntry } from "../../state/sendMode";
import { TaskDetailSections, TaskOverview } from "./TaskDetailSections";
import { TaskDecisions } from "./TaskDecisions";
import { TaskMeta } from "./TaskMeta";
import { TaskWaitStrip } from "./TaskWaitStrip";
import { ActiveWorkers } from "./ActiveWorkers";
import { askReplyTarget, resolveActiveOpenAsk } from "../../components/askState";
import { Composer, type ComposerHandle } from "../../components/Composer";
import { ComposerQueueTray, steerQueuedMessages, useQueueDeliveryFeedback } from "../../components/ComposerQueueTray";
import { replyTarget, type ReplyTarget } from "../../components/Reply";
import { MediaPreview, type PreviewTarget } from "../../components/MediaPreview";
import { Icon } from "../../components/Icon";
import { useConfirm } from "../../components/WorkspaceDialog";
import * as DropdownMenu from "@radix-ui/react-dropdown-menu";

export interface TaskInspectorProps {
  hostKey?: string; hostLabel?: string;
  task: TaskSummary | TaskDetail | null; loading?: boolean; projectId?: string; projectTitle?: string; bots: BotSummary[];
  tasks: TaskSummary[]; onTask(id: string): void; waitingWake?: ProjectWake | null;
  records: RecordDto[]; workers: WorkerDto[]; onClose(): void;
  activeFile?: string | null; onOpenFile?(target: PreviewTarget): void;
  onTerminal?(workerId: string, label: string): void;
  onBotTerminal?(projectId: string, botId: string, label: string): void;
  onWakeTerminal?(project: string, seq: number, occurrence: number): void;
  onDelete(taskId: string): Promise<void>;
  onRefresh(): Promise<void>; onError(error: unknown | null): void;
}

export function TaskBotThreads({ sessions, bots, onBotTerminal }: {
  sessions: BotSession[]; bots: BotSummary[];
  onBotTerminal?(projectId: string, botId: string, label: string): void;
}) {
  const entries = sessions.flatMap((session) => {
    const live = botLiveState({ status: session.status, activity: session.activity, unread: session.unread }, session);
    return live.live || Boolean(session.queued) ? [{ session, live }] : [];
  });
  if (!entries.length) return null;
  return <section className="task-bot-sessions" aria-label="Assigned Bot sessions">
    {entries.map(({ session, live }) => {
      const botInfo = bots.find((bot) => bot.id === session.bot);
      const name = botInfo?.name || session.bot;
      const directProjectId = botInfo?.directProjectId;
      const needs = live.tone === "needs";
      const detail = live.detail ? `${live.label} · ${live.detail}` : live.label;
      const openTerminal = onBotTerminal && directProjectId
        ? () => onBotTerminal(directProjectId, session.bot, `@${name}`)
        : undefined;
      const indicator = live.tone === "working"
        ? <Icon name="spinner" size={13} className="spin-icon task-bot-spinner" />
        : <span className={`live-dot is-${live.tone}`} aria-hidden="true" />;
      const body = <>
        {indicator}
        <span className="task-bot-name">@{name}</span>
        <span className="task-bot-status" title={detail}>{detail}</span>
        {session.queued && <span className="task-bot-queued" title={`Delivered when @${name} is ready`}>Queued</span>}
      </>;
      return <div key={session.bot} className={`task-bot-row${needs ? " is-needs" : ""}`} data-task-bot={session.bot}>
        {!needs && openTerminal ? (
          <button type="button" data-drawer-trigger className="task-bot-trigger"
            aria-label={`Open @${name} terminal`} title={`Open @${name} terminal`}
            onClick={openTerminal}>{body}<Icon name="terminal" size={13} className="direct-cue" /></button>
        ) : (
          <div className="task-bot-trigger is-static">{body}</div>
        )}
        {needs && openTerminal && <div className="task-bot-actions">
          <button type="button" data-drawer-trigger className="secondary"
            aria-label={`Open @${name} terminal`} title={`Open @${name} terminal`}
            onClick={openTerminal}>Open terminal</button>
        </div>}
      </div>;
    })}
  </section>;
}

export function TaskHeading({ task, disabled, onSave }: {
  task: Pick<TaskSummary, "id" | "title">;
  disabled?: boolean;
  onSave(title: string): Promise<boolean>;
}) {
  const [editing, setEditing] = useState(false);
  const [title, setTitle] = useState(task.title);
  const input = useRef<HTMLInputElement>(null);
  const finished = useRef(false);
  useLayoutEffect(() => { if (editing) { input.current?.focus(); input.current?.select(); } }, [editing]);
  const start = () => { finished.current = false; setTitle(task.title); setEditing(true); };
  const finish = async (save: boolean) => {
    if (finished.current) return;
    finished.current = true;
    setEditing(false);
    if (!save) return;
    const next = title.trim();
    if (next && next !== task.title) await onSave(next);
  };
  if (editing && !disabled) {
    return <input ref={input} className="title-edit-input" value={title} aria-label="Task title"
      onChange={(event) => setTitle(event.currentTarget.value)}
      onBlur={() => void finish(true)}
      onKeyDown={(event) => {
        if (event.key === "Enter") { event.preventDefault(); void finish(true); }
        if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); void finish(false); }
      }} />;
  }
  return <h1 className="peek-title" id="peek-title">
    {disabled ? task.title : <button type="button" className="editable-title peek-title-trigger" title="Click to rename Task" onClick={start}>{task.title}</button>}
  </h1>;
}

const EMPTY_QUEUE: QueuedMessageDto[] = [];

export function TaskInspector(props: TaskInspectorProps): ReactNode {
  const { hostKey = "local", hostLabel, task, loading, projectId, tasks, onTask, bots, waitingWake, records, workers, activeFile, onOpenFile, onClose, onTerminal, onBotTerminal, onWakeTerminal, onDelete, onRefresh, onError, projectTitle } = props;
  const confirm = useConfirm();
  const [editing, setEditing] = useState(false);
  const [editingWorkspace, setEditingWorkspace] = useState(false);
  const [typedNames, setTypedNames] = useState<Set<string>>(() => new Set());
  const [pendingNotes, setPendingNotes] = useState<Array<PendingMessage & { task: string }>>([]);
  const [pendingQueue, setPendingQueue] = useState<PendingQueueEntry[]>([]);
  const sendMode = useSendMode();
  const { feedback: queueFeedback, report: reportQueueFeedback, clear: clearQueueFeedback } = useQueueDeliveryFeedback();
  const composer = useRef<ComposerHandle>(null);
  const flushingQueue = useRef(false);
  const retryStatus = useRef<{ set: string; text: string; key: string } | null>(null);
  const onReply = useCallback((record: RecordDto) => composer.current?.replyTo(record, record.author === "owner" ? "You" : bots.find((bot) => bot.id === record.author)?.name || record.author), [bots]);
  const queuedMessages = task && "queuedMessages" in task && Array.isArray(task.queuedMessages) ? task.queuedMessages : EMPTY_QUEUE;
  useEffect(() => {
    if (!task?.id) return;
    setPendingNotes((items) => {
      const other = items.filter((item) => item.task !== task.id);
      const current = items.filter((item) => item.task === task.id);
      const remaining = reconcilePendingMessages(current, records);
      return remaining.length === current.length ? items : [...other, ...remaining];
    });
    setPendingQueue((items) => {
      const other = items.filter((entry) => entry.item.scopeId !== task.id);
      const current = items.filter((entry) => entry.item.scopeId === task.id);
      const remaining = reconcilePendingQueue(current, queuedMessages, records);
      return remaining.length === current.length ? items : [...other, ...remaining];
    });
  }, [records, task?.id, queuedMessages]);
  const mutate = async (operation: () => Promise<unknown>) => {
    onError(null);
    try { await operation(); await onRefresh(); return true; } catch (error) { onError(error); return false; }
  };
  if (!task) return null;
  const taskFiles = "files" in task ? task.files : [];
  const botSessions = "botSessions" in task && Array.isArray(task.botSessions) ? task.botSessions : [];
  const optimisticQueue = reconcilePendingQueue(pendingQueue.filter((entry) => entry.item.scopeId === task.id), queuedMessages, records).map((entry) => entry.item);
  const recordMap = new Map(records.map((record) => [record.seq, record]));
  const botNames = new Map(bots.map((bot) => [bot.id, bot.name]));
  const botName = (id: string) => botNames.get(id) || id;
  const activeAsk = resolveActiveOpenAsk(task.openAsks, { defaultSide: "last" });
  const defaultAskReply = activeAsk ? askReplyTarget(activeAsk, botNames, recordMap.get(activeAsk.seq)) : null;
  const assigned = task.assignees;
  const recipients = (names: Set<string>, reply: ReplyTarget | null) => bots.filter((bot) => assigned.includes(bot.id)
    || names.has(bot.name) || bot.id === reply?.author).map((bot) => bot.id);
  const workingBotIds = new Set(botSessions.filter((session) => botLiveState(session).tone === "working").map((session) => session.bot));
  const wakeTargets = recipients(typedNames, defaultAskReply).map((id) => ({ name: botName(id), working: workingBotIds.has(id) }));
  const wakeHint = deliveryHint(wakeTargets, "comment", sendMode) || (bots.length ? "Type @ to wake a Bot" : "");
  const editQueued = async (item: QueuedMessageDto, nextText?: string) => {
    if (nextText !== undefined) return mutate(() => transport.queueUpdate({ scopeType: "task", id: item.id, text: nextText }));
    const ok = await mutate(() => transport.queueCancel({ scopeType: "task", id: item.id }));
    if (ok) {
      const replyRec = item.content.reply_to ? recordMap.get(item.content.reply_to) : undefined;
      const reply = replyRec ? replyTarget(replyRec, replyRec.author === "owner" ? "You" : botName(replyRec.author)) : null;
      composer.current?.loadDraft({ text: item.content.text || "", reply, attachments: item.content.attachments });
    }
    return ok;
  };
  const sendQueuedNow = async () => {
    if (flushingQueue.current || !queuedMessages.length) return;
    flushingQueue.current = true;
    onError(null);
    clearQueueFeedback();
    try {
      const receipt = await steerQueuedMessages(
        queuedMessages,
        (item) => transport.queueSendNow({ scopeType: "task", id: item.id }),
        () => transport.queueSteerAll({ scopeType: "task", scopeId: task.id }),
      );
      reportQueueFeedback(receipt);
    } catch (error) {
      onError(error);
    } finally {
      flushingQueue.current = false;
      await onRefresh();
    }
  };
  const interruptQueued = (id?: string) => { clearQueueFeedback(); return mutate(async () => { const r = await transport.queueInterruptAndSend({ scopeType: "task", scopeId: task.id, id }); reportQueueFeedback(r); return r; }); };
  const hasWorkingBot = workingBotIds.size > 0;
  const taskStatus = async (set: string, text: string) => {
    if (retryStatus.current?.set !== set || retryStatus.current.text !== text) retryStatus.current = { set, text, key: idempotency("task-status") };
    const saved = await mutate(() => transport.taskStatus({ task: task.id, set: set as ProjectStatus, text, idempotencyKey: retryStatus.current!.key }));
    if (saved) retryStatus.current = null;
    return saved;
  };
  const assign = (botId: string) => mutate(() => transport.taskUpdate({ task: task.id, assignBots: [botId] }));
  const files = <div className="task-files-content">{taskFiles.length ? <>{transport.capabilities.openFiles && <button className="secondary" type="button" onClick={() => transport.taskFilesOpen({ task: task.id }).catch(onError)}>Open folder</button>}{taskFiles.map((file) => <MediaPreview key={file} taskId={task.id} file={file} activeFile={activeFile} onOpenFile={onOpenFile} />)}</> : <p className="muted">No files yet.</p>}</div>;
  return <div className="peek-panel"><div className="peek-scroll">
    <header className="peek-bar" data-tauri-drag-region="deep"><div className="peek-bar-left"><button className="icon-button" aria-label="Close Task" type="button" onClick={onClose}><Icon name="close" size={15} /></button>{hostLabel && <span className="host-context-label">{hostLabel}</span>}{projectTitle && <span className="peek-project">{projectTitle}</span>}<span className="f6-number">#{task.number || ""}</span></div>
      <div className="head-actions"><DropdownMenu.Root modal={false}><DropdownMenu.Trigger className="icon-button" aria-label="Task menu" title="Task menu"><Icon name="more" /></DropdownMenu.Trigger><DropdownMenu.Portal><DropdownMenu.Content className="menu-panel floating-menu" align="end" sideOffset={4}>
        <DropdownMenu.Item className="menu-item" onSelect={() => setEditing((value) => !value)}>Edit title &amp; criteria</DropdownMenu.Item>
        {transport.capabilities.setTaskWorkspace !== false && !task.workspace?.trim() && <DropdownMenu.Item className="menu-item" onSelect={() => setEditingWorkspace(true)}>Set workspace…</DropdownMenu.Item>}
        <DropdownMenu.Separator className="menu-separator" />
        <DropdownMenu.Item className="menu-item danger" onSelect={async () => { const scope = hostLabel ? `On ${hostLabel}: ` : ""; if (await confirm({ title: `Delete Task #${task.number}?`, message: `${scope}“${task.title}” and its records will be permanently removed.`, confirmLabel: "Delete Task", danger: true })) { await transport.taskDelete({ task: task.id, confirm: true }); await onDelete(task.id); } }}>Delete Task</DropdownMenu.Item>
      </DropdownMenu.Content></DropdownMenu.Portal></DropdownMenu.Root></div>
    </header>
    <div className="peek-hero"><TaskHeading key={task.id} task={task} disabled={editing} onSave={(title) => mutate(() => transport.taskUpdate({ task: task.id, title }))} />{editing && <form className="worker-form task-edit-form" onKeyDown={(event) => { if (event.key !== "Escape") return; event.preventDefault(); event.stopPropagation(); setEditing(false); }} onSubmit={async (event) => { event.preventDefault(); const form = event.currentTarget; const data = new FormData(form); if (await mutate(() => transport.taskUpdate({ task: task.id, title: String(data.get("title")).trim(), description: String(data.get("description")) }))) setEditing(false); }}>
      <input autoFocus className="text-input" name="title" aria-label="Task title" defaultValue={task.title} required /><textarea className="text-input" name="description" aria-label="Completion criteria" defaultValue={task.description} /><div className="inline-form modal-actions"><button className="secondary" type="button" onClick={() => setEditing(false)}>Cancel</button><button className="primary">Save</button></div></form>}</div>
    <TaskMeta task={task} bots={bots} status={taskStatus} assign={assign}
      unassign={(id) => mutate(() => transport.taskUpdate({ task: task.id, unassignBots: [id] }))}
      addTag={(tag) => mutate(() => transport.taskUpdate({ task: task.id, addTags: [tag] }))}
      removeTag={(tag) => mutate(() => transport.taskUpdate({ task: task.id, removeTags: [tag] }))}
      workspace={transport.capabilities.setTaskWorkspace === false ? undefined : (path) => mutate(() => transport.taskUpdate({ task: task.id, workspace: path }))}
      editingWorkspace={editingWorkspace} onEditingWorkspaceChange={setEditingWorkspace}
      openWorkspace={transport.capabilities.openFiles ? () => { void transport.taskWorkspaceOpen({ task: task.id }).catch(onError); } : undefined} />
    <TaskOverview task={task} />
    <TaskDecisions task={task} bots={bots} links={{ tasks, onTask }} mutate={mutate} />
    <ActiveWorkers task={task} workers={workers} onTerminal={onTerminal} mutate={mutate} />
    <TaskWaitStrip projectId={projectId} waitingWake={waitingWake} bots={bots}
      onWakeTerminal={onWakeTerminal} onRefresh={onRefresh} onError={onError} />
    <TaskBotThreads sessions={botSessions} bots={bots} onBotTerminal={onBotTerminal} />
    <TaskDetailSections hostKey={hostKey} task={task} loading={loading} links={{ tasks, onTask }} records={records} workers={workers} bots={bots} onReply={onReply} onOpenFile={onOpenFile} onTerminal={onTerminal} mutate={mutate} renderFiles={() => files} pendingNotes={reconcilePendingMessages(pendingNotes.filter((item) => item.task === task.id), records).map((item) => ({ key: item.key, text: pendingDisplayText(item), attachments: item.attachments, seq: item.settledSeq }))} />
  </div><div className="task-composer-dock">
    <ComposerQueueTray
      scope="task"
      scopeId={task.id}
      items={[...queuedMessages, ...optimisticQueue]}
      pendingIds={new Set(optimisticQueue.map((item) => item.id))}
      hasComposerDraft={() => Boolean(composer.current?.hasDraft())}
      onSendNow={(item) => { clearQueueFeedback(); return mutate(async () => { const r = await transport.queueSendNow({ scopeType: "task", id: item.id }); reportQueueFeedback(r); return r; }); }}
      onSendAllNow={queuedMessages.length ? sendQueuedNow : undefined}
      onInterruptItem={hasWorkingBot ? (item) => interruptQueued(item.id) : undefined}
      onInterruptAndSend={hasWorkingBot && queuedMessages.length ? () => interruptQueued() : undefined}
      onEdit={editQueued}
      onCancel={(item) => mutate(() => transport.queueCancel({ scopeType: "task", id: item.id }))}
      onResume={() => mutate(() => transport.queueResume({ scopeType: "task", scopeId: task.id }))}
    />
    <Composer ref={composer} scope="task" id={task.id} storageKey={`${hostKey}:task:${task.id}`} name="task_comment" formClass="task-comment-form" rowClass="task-comment-row" ariaLabel="Task comment" submitLabel="Send comment" placeholder="Write a comment…" candidates={bots} defaultAskReply={defaultAskReply} recipients={recipients}
      description={queueFeedback ? <span className="task-comment-hint composer-queue-feedback" role="status">{queueFeedback}</span> : <span className="task-comment-hint" id={`task-comment-hint-${task.id}`}>{wakeHint}</span>}
      onChange={({ names }) => setTypedNames(names)}
      onSteerQueue={queuedMessages.length ? sendQueuedNow : undefined}
      send={async ({ text, to, replyTo, attachments, key, followUp }, clear) => {
        onError(null);
        const baselineSeq = records.at(-1)?.seq ?? 0;
        if (!followUp && Boolean(to?.some((id) => workingBotIds.has(id)))) {
          const now = new Date().toISOString();
          const optimistic: QueuedMessageDto = { id: key, scopeType: "task", scopeId: task.id, author: "owner", targetBots: to || [], content: { text, reply_to: replyTo, attachments: attachments as AttachmentRef[] }, position: queuedMessages.length, paused: false, created: now, updated: now };
          setPendingQueue((items) => [...items, { item: optimistic, confirmed: false, baselineSeq, baselineQueueIds: queuedMessages.map((entry) => entry.id) }]);
          try {
            const saved = await transport.queueEnqueue({ scopeType: "task", scopeId: task.id, text, to: to?.length ? to : undefined, replyTo, attachments: attachments as AttachmentRef[] });
            setPendingQueue((items) => items.map((entry) => entry.item.id === key ? { ...entry, item: saved, confirmed: true } : entry));
            clear(); void onRefresh().then(() => transport.taskDetail({ task: task.id })).then((detail) => {
              if (!detail.queuedMessages?.some((item) => item.id === saved.id)) setPendingQueue((items) => items.filter((entry) => entry.item.id !== saved.id));
            }).catch(onError);
          } catch (error) { setPendingQueue((items) => items.filter((entry) => entry.item.id !== key)); onError(error); throw error; }
          return;
        }
        setPendingNotes((items) => [...items, { task: task.id, key, text, attachments: attachments as AttachmentRef[], attachmentCount: attachments.length, replyTo, baselineSeq }]);
        try {
          const saved = await transport.taskNote({ task: task.id, text, to: to?.length ? to : undefined, replyTo, attachments: attachments as AttachmentRef[], followUp, idempotencyKey: key });
          if (saved && typeof saved === "object" && "seq" in saved && typeof saved.seq === "number") setPendingNotes((items) => items.map((item) => item.key === key ? { ...item, settledSeq: saved.seq as number } : item));
          clear(); void onRefresh().catch(onError);
        } catch (error) { setPendingNotes((items) => items.filter((item) => item.key !== key)); onError(error); throw error; }
      }} />
  </div></div>;
}
