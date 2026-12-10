// Focused Task Side Peek in the Outside UI layer.
// Owns task status, assignment, decisions, activity, and the comment dock.
import { useRef, useState } from "react";
import type { ReactNode } from "react";
import type { AttachmentRef, BotSession, BotSummary, ProjectStatus, ProjectWake, RecordDto, TaskDetail, TaskSummary, WorkerDto } from "../../ipc/types";
import { transport, idempotency } from "../../ipc/transport";
import { botLiveState, deliveryHint } from "../../state/liveState";
import { useSendMode } from "../../state/sendMode";
import { TaskDetailSections, TaskOverview } from "./TaskDetailSections";
import { TaskDecisions } from "./TaskDecisions";
import { TaskMeta } from "./TaskMeta";
import { TaskWaitStrip } from "./TaskWaitStrip";
import { ActiveWorkers } from "./ActiveWorkers";
import { Composer, type ComposerHandle } from "../../components/Composer";
import type { ReplyTarget } from "../../components/Reply";
import { MediaPreview, type PreviewTarget } from "../../components/MediaPreview";
import { Icon } from "../../components/Icon";
import { useConfirm } from "../../components/WorkspaceDialog";
import * as DropdownMenu from "@radix-ui/react-dropdown-menu";

export interface TaskInspectorProps {
  task: TaskSummary | TaskDetail | null; loading?: boolean; projectId?: string; projectTitle?: string; bots: BotSummary[];
  tasks: TaskSummary[]; onTask(id: string): void; waitingWake?: ProjectWake | null;
  records: RecordDto[]; workers: WorkerDto[]; onClose(): void;
  activeFile?: string | null; onOpenFile?(target: PreviewTarget): void;
  onTerminal(workerId: string, label: string): void;
  onBotTerminal?(projectId: string, botId: string, label: string): void;
  onWakeTerminal?(project: string, seq: number, occurrence: number): void;
  onDelete(taskId: string): Promise<void>;
  onRefresh(): Promise<void>; onError(error: unknown | null): void;
}

function TaskBotThreads({ sessions, bots, onBotTerminal }: {
  sessions: BotSession[]; bots: BotSummary[];
  onBotTerminal?(projectId: string, botId: string, label: string): void;
}) {
  const visible = sessions.filter((s) => s.live || Boolean(s.attention) || s.unread > 0);
  if (!visible.length) return null;
  return <section className="task-bot-sessions" aria-label="Assigned Bot sessions">
    {visible.map((session) => {
      const botInfo = bots.find((bot) => bot.id === session.bot);
      const name = botInfo?.name || session.bot;
      const directProjectId = botInfo?.directProjectId;
      const live = botLiveState({ status: session.status, activity: session.activity, unread: session.unread }, session);
      const needs = live.tone === "needs";
      const detail = live.detail ? `${live.label} · ${live.detail}` : live.label;
      const openTerminal = onBotTerminal && directProjectId
        ? () => onBotTerminal(directProjectId, session.bot, `@${name}`)
        : undefined;
      return <div key={session.bot} className={`task-bot-row${needs ? " is-needs" : ""}`} data-task-bot={session.bot}>
        {openTerminal ? (
          <button type="button" className="task-bot-trigger" onClick={openTerminal}>
            <span className={`live-dot is-${live.tone}`} aria-hidden="true" />
            <span className="task-bot-name">@{name}</span>
            <span className="task-bot-status" title={detail}>{detail}</span>
            {session.queued && <span className="task-bot-queued" title={`Delivered when @${name} is ready`}>Queued</span>}
          </button>
        ) : (
          <div className="task-bot-trigger is-static">
            <span className={`live-dot is-${live.tone}`} aria-hidden="true" />
            <span className="task-bot-name">@{name}</span>
            <span className="task-bot-status" title={detail}>{detail}</span>
            {session.queued && <span className="task-bot-queued" title={`Delivered when @${name} is ready`}>Queued</span>}
          </div>
        )}
        <div className="task-bot-actions">
          {openTerminal && <button type="button" className={needs ? "secondary" : "terminal-trigger"}
            aria-label={`Open @${name} terminal`} title={`Open @${name} terminal`}
            onClick={openTerminal}>
            {needs ? "Open terminal" : <Icon name="terminal" size={14} />}
          </button>}
        </div>
      </div>;
    })}
  </section>;
}

export function TaskInspector(props: TaskInspectorProps): ReactNode {
  const { task, loading, projectId, tasks, onTask, bots, waitingWake, records, workers, activeFile, onOpenFile, onClose, onTerminal, onBotTerminal, onWakeTerminal, onDelete, onRefresh, onError, projectTitle } = props;
  const confirm = useConfirm();
  const [editing, setEditing] = useState(false);
  const [editingWorkspace, setEditingWorkspace] = useState(false);
  const [typedNames, setTypedNames] = useState<Set<string>>(() => new Set());
  const sendMode = useSendMode();
  const composer = useRef<ComposerHandle>(null);
  const retryStatus = useRef<{ set: string; text: string; key: string } | null>(null);
  const mutate = async (operation: () => Promise<unknown>) => {
    onError(null);
    try { await operation(); await onRefresh(); return true; } catch (error) { onError(error); return false; }
  };
  if (!task) return null;
  const taskFiles = "files" in task ? task.files : [];
  const botSessions = "botSessions" in task && Array.isArray(task.botSessions) ? task.botSessions : [];
  const botName = (id: string) => bots.find((bot) => bot.id === id)?.name || id;
  const onReply = (record: RecordDto) => composer.current?.replyTo(record, record.author === "owner" ? "You" : botName(record.author));
  const assigned = task.assignees;
  const recipients = (names: Set<string>, reply: ReplyTarget | null) => bots.filter((bot) => assigned.includes(bot.id)
    || names.has(bot.name) || bot.id === reply?.author).map((bot) => bot.id);
  const workingBotIds = new Set(botSessions.filter((session) => botLiveState(session).tone === "working").map((session) => session.bot));
  const wakeTargets = recipients(typedNames, null).map((id) => ({ name: botName(id), working: workingBotIds.has(id) }));
  const wakeHint = deliveryHint(wakeTargets, "comment", sendMode) || (bots.length ? "Type @ to wake a Bot" : "");
  const taskStatus = async (set: string, text: string) => {
    if (retryStatus.current?.set !== set || retryStatus.current.text !== text) retryStatus.current = { set, text, key: idempotency("task-status") };
    const saved = await mutate(() => transport.taskStatus({ task: task.id, set: set as ProjectStatus, text, idempotencyKey: retryStatus.current!.key }));
    if (saved) retryStatus.current = null;
    return saved;
  };
  const assign = (botId: string, handoff = false) => mutate(() => transport.taskUpdate({ task: task.id, assignBots: [botId], handoff: handoff || undefined }));
  const files = <div className="task-files-content">{taskFiles.length ? <>{transport.capabilities.openFiles && <button className="secondary" type="button" onClick={() => transport.taskFilesOpen({ task: task.id }).catch(onError)}>Open folder</button>}{taskFiles.map((file) => <MediaPreview key={file} taskId={task.id} file={file} activeFile={activeFile} onOpenFile={onOpenFile} />)}</> : <p className="muted">No files yet.</p>}</div>;
  return <div className="peek-panel"><div className="peek-scroll">
    <header className="peek-bar" data-tauri-drag-region="deep"><div className="peek-bar-left">{projectTitle && <span className="peek-project">{projectTitle}</span>}<span className="f6-number">#{task.number || ""}</span></div>
      <div className="head-actions"><DropdownMenu.Root><DropdownMenu.Trigger className="icon-button" aria-label="Task menu" title="Task menu"><Icon name="more" /></DropdownMenu.Trigger><DropdownMenu.Portal><DropdownMenu.Content className="menu-panel floating-menu" align="end" sideOffset={4}>
        <DropdownMenu.Item className="menu-item" onSelect={() => setEditing((value) => !value)}>Edit title &amp; criteria</DropdownMenu.Item>
        <DropdownMenu.Item className="menu-item" onSelect={() => setEditingWorkspace(true)}>{task.workspace?.trim() ? "Edit workspace" : "Set workspace…"}</DropdownMenu.Item>
        <DropdownMenu.Separator className="menu-separator" />
        <DropdownMenu.Item className="menu-item danger" onSelect={async () => { if (await confirm({ title: `Delete Task #${task.number}?`, message: `“${task.title}” and its records will be permanently removed.`, confirmLabel: "Delete Task", danger: true })) { await transport.taskDelete({ task: task.id, confirm: true }); await onDelete(task.id); } }}>Delete Task</DropdownMenu.Item>
      </DropdownMenu.Content></DropdownMenu.Portal></DropdownMenu.Root><button className="icon-button" aria-label="Close Task" type="button" onClick={onClose}><Icon name="close" size={15} /></button></div>
    </header>
    <div className="peek-hero"><h1 className="peek-title" id="peek-title">{task.title}</h1>{editing && <form className="worker-form task-edit-form" onSubmit={async (event) => { event.preventDefault(); const form = event.currentTarget; const data = new FormData(form); if (await mutate(() => transport.taskUpdate({ task: task.id, title: String(data.get("title")).trim(), description: String(data.get("description")) }))) setEditing(false); }}>
      <input className="text-input" name="title" aria-label="Task title" defaultValue={task.title} required /><textarea className="text-input" name="description" aria-label="Completion criteria" defaultValue={task.description} /><div className="inline-form"><button className="primary">Save</button><button className="secondary" type="button" onClick={() => setEditing(false)}>Cancel</button></div></form>}</div>
    <TaskMeta task={task} bots={bots} status={taskStatus} assign={assign}
      unassign={(id) => mutate(() => transport.taskUpdate({ task: task.id, unassignBots: [id] }))}
      workspace={(path) => mutate(() => transport.taskUpdate({ task: task.id, workspace: path }))}
      editingWorkspace={editingWorkspace} onEditingWorkspaceChange={setEditingWorkspace}
      openWorkspace={transport.capabilities.openFiles ? () => { void transport.taskWorkspaceOpen({ task: task.id }).catch(onError); } : undefined} />
    <TaskBotThreads sessions={botSessions} bots={bots} onBotTerminal={onBotTerminal} />
    <TaskWaitStrip projectId={projectId} waitingWake={waitingWake} bots={bots}
      onWakeTerminal={onWakeTerminal} onRefresh={onRefresh} onError={onError} />
    <ActiveWorkers task={task} workers={workers} onTerminal={onTerminal} mutate={mutate} />
    <TaskDecisions task={task} bots={bots} links={{ tasks, onTask }} mutate={mutate} />
    <TaskOverview task={task} />
    <TaskDetailSections task={task} loading={loading} links={{ tasks, onTask }} records={records} workers={workers} bots={bots} onReply={onReply} onOpenFile={onOpenFile} onTerminal={onTerminal} mutate={mutate} renderFiles={() => files} />
  </div><div className="task-composer-dock"><Composer ref={composer} scope="task" id={task.id} storageKey={`task:${task.id}`} name="task_comment" formClass="task-comment-form" rowClass="task-comment-row" ariaLabel="Task comment" submitLabel="Send comment" placeholder="Write a comment…" candidates={bots} recipients={recipients}
    description={<span className="task-comment-hint" id={`task-comment-hint-${task.id}`}>{wakeHint}</span>}
    onChange={({ names }) => setTypedNames(names)}
    send={async ({ text, to, replyTo, attachments, key, followUp }, clear) => { await mutate(async () => { await transport.taskNote({ task: task.id, text, to: to?.length ? to : undefined, replyTo, attachments: attachments as AttachmentRef[], followUp, idempotencyKey: key }); clear(); }); }} /></div></div>;
}
