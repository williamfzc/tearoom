// Focused Task Side Peek in the Outside UI layer.
// Owns task status, assignment, decisions, activity, and the comment dock.
import { Fragment, useRef, useState } from "react";
import type { ReactNode } from "react";
import type { AttachmentRef, BotSession, BotSummary, ProjectStatus, ProjectWake, RecordDto, TaskDetail, TaskSummary, WorkerDto } from "../../ipc/types";
import { transport, idempotency } from "../../ipc/transport";
import { botLiveState } from "../../state/liveState";
import { copyText } from "../../presentation";
import { TaskDetailSections, TaskOverview } from "./TaskDetailSections";
import { TaskDecisions } from "./TaskDecisions";
import { TaskMeta } from "./TaskMeta";
import { TaskWaitStrip } from "./TaskWaitStrip";
import { ActiveWorkers } from "./ActiveWorkers";
import { Composer, type ComposerHandle } from "../../components/Composer";
import type { ReplyTarget } from "../../components/Reply";
import { MediaPreview, type PreviewTarget } from "../../components/MediaPreview";
import { Icon } from "../../components/Icon";
import * as DropdownMenu from "@radix-ui/react-dropdown-menu";

export interface TaskInspectorProps {
  task: TaskSummary | TaskDetail | null; projectId?: string; projectTitle?: string; bots: BotSummary[];
  tasks: TaskSummary[]; onTask(id: string): void; waitingWake?: ProjectWake | null;
  records: RecordDto[]; workers: WorkerDto[]; onClose(): void;
  activeFile?: string | null; onOpenFile?(target: PreviewTarget): void;
  onTerminal(workerId: string, label: string): void;
  onBotTerminal?(taskId: string, botId: string, label: string): void;
  onWakeTerminal?(project: string, seq: number, occurrence: number): void;
  onDelete(taskId: string): Promise<void>;
  onRefresh(): Promise<void>; onError(error: unknown | null): void;
  onCopyCli?(task: TaskSummary | TaskDetail): Promise<void>;
}

function TaskBotThreads({ task, sessions, bots, onBotTerminal, mutate }: {
  task: TaskSummary | TaskDetail; sessions: BotSession[]; bots: BotSummary[];
  onBotTerminal?(taskId: string, botId: string, label: string): void;
  mutate(operation: () => Promise<unknown>): Promise<boolean>;
}) {
  const visible = sessions.filter((s) => s.live || Boolean(s.attention) || s.unread > 0);
  if (!visible.length) return null;
  return <section className="task-bot-sessions" aria-label="Task Bot sessions">
    {visible.map((session) => {
      const name = bots.find((bot) => bot.id === session.bot)?.name || session.bot;
      const live = botLiveState({ status: session.status, activity: session.activity, unread: session.unread }, session);
      const needs = live.tone === "needs";
      const detail = live.detail ? `${live.label} · ${live.detail}` : live.label;
      return <div key={session.bot} className={`task-bot-row${needs ? " is-needs" : ""}`} data-task-bot={session.bot}>
        <span className={`live-dot is-${live.tone}`} aria-hidden="true" />
        <span className="task-bot-name">@{name}</span>
        <span className="task-bot-status" title={detail}>{detail}</span>
        <div className="task-bot-actions">
          {onBotTerminal && <button type="button" className={needs ? "secondary" : "terminal-trigger"}
            aria-label={`Open @${name} task terminal`} title={`Open @${name} task terminal`}
            onClick={() => onBotTerminal(task.id, session.bot, `@${name} · #${task.number}`)}>
            {needs ? "Open terminal" : ">_"}
          </button>}
          {needs && <button type="button" className="secondary"
            onClick={() => void mutate(() => transport.taskBotRestart({ task: task.id, bot: session.bot, confirm: true }))}>Restart</button>}
        </div>
      </div>;
    })}
  </section>;
}

export function TaskInspector(props: TaskInspectorProps): ReactNode {
  const { task, projectId, tasks, onTask, bots, waitingWake, records, workers, activeFile, onOpenFile, onClose, onTerminal, onBotTerminal, onWakeTerminal, onDelete, onRefresh, onError, projectTitle, onCopyCli } = props;
  const [editing, setEditing] = useState(false);
  const [addingWait, setAddingWait] = useState(false);
  const [typedNames, setTypedNames] = useState<Set<string>>(() => new Set());
  const composer = useRef<ComposerHandle>(null);
  const retryStatus = useRef<{ set: string; text: string; key: string } | null>(null);
  const mutate = async (operation: () => Promise<unknown>) => {
    onError(null);
    try { await operation(); await onRefresh(); return true; } catch (error) { onError(error); return false; }
  };
  if (!task) return null;
  const taskFiles = "files" in task ? task.files : [];
  const botSessions = "botSessions" in task && Array.isArray(task.botSessions) ? task.botSessions : [];
  const sessionBotIds = botSessions.length ? botSessions.map((s) => s.bot) : task.assignees;
  const botName = (id: string) => bots.find((bot) => bot.id === id)?.name || id;
  const onReply = (record: RecordDto) => composer.current?.replyTo(record, record.author === "owner" ? "You" : botName(record.author));
  const assigned = task.assignees;
  const recipients = (names: Set<string>, reply: ReplyTarget | null) => bots.filter((bot) => assigned.includes(bot.id)
    || names.has(bot.name) || bot.id === reply?.author).map((bot) => bot.id);
  const wakeRoute = recipients(typedNames, null).map((id) => `@${bots.find((bot) => bot.id === id)?.name || id}`);
  const wakeHint = wakeRoute.length ? `Wakes ${wakeRoute.join(", ")}` : (bots.length ? "Type @ to wake a Bot" : "");
  const taskStatus = async (set: string, text: string) => {
    if (retryStatus.current?.set !== set || retryStatus.current.text !== text) retryStatus.current = { set, text, key: idempotency("task-status") };
    const saved = await mutate(() => transport.taskStatus({ task: task.id, set: set as ProjectStatus, text, idempotencyKey: retryStatus.current!.key }));
    if (saved) { retryStatus.current = null; if (set !== "in_progress") setAddingWait(false); }
    return saved;
  };
  const assign = (botId: string, handoff = false) => mutate(() => transport.taskUpdate({ task: task.id, assignBots: [botId], handoff: handoff || undefined }));
  const files = <div className="task-files-content">{taskFiles.length ? <>{transport.capabilities.openFiles && <button className="secondary" type="button" onClick={() => transport.taskFilesOpen({ task: task.id }).catch(onError)}>Open folder</button>}{taskFiles.map((file) => <MediaPreview key={file} taskId={task.id} file={file} activeFile={activeFile} onOpenFile={onOpenFile} />)}</> : <p className="muted">No files yet.</p>}</div>;
  return <div className="peek-panel"><div className="peek-scroll">
    <header className="peek-bar" data-tauri-drag-region="deep"><div className="peek-bar-left">{projectTitle && <span className="peek-project">{projectTitle}</span>}<span className="f6-number">#{task.number || ""}</span></div>
      <div className="head-actions"><DropdownMenu.Root><DropdownMenu.Trigger className="icon-button" aria-label="Task menu" title="Task menu"><Icon name="more" /></DropdownMenu.Trigger><DropdownMenu.Portal><DropdownMenu.Content className="menu-panel floating-menu" align="end" sideOffset={4}>
        <DropdownMenu.Item className="menu-item" onSelect={() => void (onCopyCli ? onCopyCli(task) : copyText(task.joinRecipe)).catch(onError)}>Copy CLI link</DropdownMenu.Item>
        <DropdownMenu.Item className="menu-item" onSelect={() => setEditing((value) => !value)}>Edit title &amp; criteria</DropdownMenu.Item>
        {task.status === "in_progress" && !waitingWake && projectId && <DropdownMenu.Item className="menu-item" onSelect={() => setAddingWait((value) => !value)}>Add wait…</DropdownMenu.Item>}
        {sessionBotIds.map((id) => {
          const name = botName(id);
          const suffix = sessionBotIds.length > 1 ? ` (@${name})` : "";
          return <Fragment key={id}>
            {onBotTerminal && <DropdownMenu.Item className="menu-item" onSelect={() => onBotTerminal(task.id, id, `@${name} · #${task.number}`)}>Open Bot terminal{suffix}</DropdownMenu.Item>}
            <DropdownMenu.Item className="menu-item" onSelect={() => void mutate(() => transport.taskBotNewSession({ task: task.id, bot: id, confirm: true }))}>New task session{suffix}</DropdownMenu.Item>
            <DropdownMenu.Item className="menu-item" onSelect={() => void mutate(() => transport.taskBotRestart({ task: task.id, bot: id, confirm: true }))}>Restart task session{suffix}</DropdownMenu.Item>
          </Fragment>;
        })}
        <DropdownMenu.Item className="menu-item danger" onSelect={async () => { if (window.confirm(`Delete Task #${task.number} “${task.title}”?`)) { await transport.taskDelete({ task: task.id, confirm: true }); await onDelete(task.id); } }}>Delete Task</DropdownMenu.Item>
      </DropdownMenu.Content></DropdownMenu.Portal></DropdownMenu.Root><button className="icon-button" aria-label="Close Task" type="button" onClick={onClose}>×</button></div>
    </header>
    <div className="peek-hero"><h1 className="peek-title" id="peek-title">{task.title}</h1>{editing && <form className="worker-form task-edit-form" onSubmit={async (event) => { event.preventDefault(); const form = event.currentTarget; const data = new FormData(form); if (await mutate(() => transport.taskUpdate({ task: task.id, title: String(data.get("title")).trim(), description: String(data.get("description")) }))) setEditing(false); }}>
      <input className="text-input" name="title" aria-label="Task title" defaultValue={task.title} required /><textarea className="text-input" name="description" aria-label="Completion criteria" defaultValue={task.description} /><div className="inline-form"><button className="primary">Save</button><button className="secondary" type="button" onClick={() => setEditing(false)}>Cancel</button></div></form>}</div>
    <TaskMeta task={task} bots={bots} status={taskStatus} assign={assign} unassign={(id) => mutate(() => transport.taskUpdate({ task: task.id, unassignBots: [id] }))} />
    <TaskBotThreads task={task} sessions={botSessions} bots={bots} onBotTerminal={onBotTerminal} mutate={mutate} />
    <TaskWaitStrip task={task} projectId={projectId} waitingWake={waitingWake} bots={bots} adding={addingWait && task.status === "in_progress"}
      onCancelAdd={() => setAddingWait(false)} onWakeTerminal={onWakeTerminal} onRefresh={onRefresh} onError={onError} />
    <ActiveWorkers task={task} workers={workers} onTerminal={onTerminal} mutate={mutate} />
    <TaskDecisions task={task} bots={bots} mutate={mutate} />
    <TaskOverview task={task} records={records} />
    <TaskDetailSections task={task} links={{ tasks, onTask }} records={records} workers={workers} bots={bots} onReply={onReply} onOpenFile={onOpenFile} onTerminal={onTerminal} mutate={mutate} renderFiles={() => files} />
  </div><div className="task-composer-dock"><Composer ref={composer} scope="task" id={task.id} storageKey={`task:${task.id}`} name="task_comment" formClass="task-comment-form" rowClass="task-comment-row" ariaLabel="Task comment" submitLabel="Send comment" placeholder="Write a comment…" candidates={bots} recipients={recipients}
    description={<span className="task-comment-hint" id={`task-comment-hint-${task.id}`}>{wakeHint}</span>}
    onChange={({ names }) => setTypedNames(names)}
    send={async ({ text, to, replyTo, attachments, key }, clear) => { await mutate(async () => { await transport.taskNote({ task: task.id, text, to: to?.length ? to : undefined, replyTo, attachments: attachments as AttachmentRef[], idempotencyKey: key }); clear(); }); }} /></div></div>;
}
