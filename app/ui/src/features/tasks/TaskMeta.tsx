// Task status and Bot assignment controls in the Side Peek.
// Each mutation routes through the parent refresh and error policy.
import { useRef, useState } from "react";
import * as DropdownMenu from "@radix-ui/react-dropdown-menu";
import type { TaskDetail, TaskSummary, BotSummary } from "../../ipc/types";
import { taskStatusLabels } from "../../presentation";
import { Icon, type IconName } from "../../components/Icon";
import { Select } from "../../components/Select";

const isClosed = (status: string) => status === "delivered" || status === "canceled";
const statusIcons: Record<string, IconName> = {
  todo: "todo",
  in_progress: "progress",
  waiting: "waiting",
  delivered: "done",
  canceled: "canceled",
  reopened: "reset",
};
const prompts: Record<string, [string, string]> = {
  waiting: ["Mark as waiting", "Why is this Task waiting?"],
  delivered: ["Mark delivered", "What was delivered?"],
  canceled: ["Cancel Task", "Why cancel this Task?"],
  reopened: ["Reopen Task", "Why reopen this Task?"],
  in_progress: ["Reopen Task", "Why reopen this Task?"],
};

export function TaskMeta({ task, bots, status, assign, unassign, addTag, removeTag, workspace, editingWorkspace, onEditingWorkspaceChange, openWorkspace }: {
  task: TaskSummary | TaskDetail; bots: BotSummary[];
  status(set: string, reason: string): Promise<boolean>;
  assign(botId: string): Promise<boolean>;
  unassign(botId: string): Promise<boolean>;
  addTag?(tag: string): Promise<boolean>;
  removeTag?(tag: string): Promise<boolean>;
  workspace?(path: string): Promise<boolean>;
  editingWorkspace?: boolean;
  onEditingWorkspaceChange?(open: boolean): void;
  openWorkspace?: () => void;
}) {
  return <div className="task-meta-strip">
    <TaskStatus task={task} save={status} />
    <TaskAssignees task={task} bots={bots} assign={assign} unassign={unassign} />
    <TaskTags task={task} addTag={addTag} removeTag={removeTag} />
    <TaskWorkspace task={task} save={workspace} editing={editingWorkspace} onEditingChange={onEditingWorkspaceChange} onOpen={openWorkspace} />
  </div>;
}

function TaskStatus({ task, save }: { task: TaskSummary | TaskDetail; save(set: string, reason: string): Promise<boolean> }) {
  const [pending, setPending] = useState("");
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const select = useRef<HTMLButtonElement>(null);
  const choices = Object.entries(taskStatusLabels).filter(([value]) => value !== "reopened" || isClosed(task.status));
  const close = () => { setPending(""); select.current?.focus(); };
  const submit = async (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy || !reason.trim()) return;
    setBusy(true);
    if (await save(pending, reason.trim())) setPending("");
    setBusy(false);
  };
  return <>
    <label className="meta-label" htmlFor={`task-status-${task.id}`}>Status</label>
    <Select ref={select} name="status" id={`task-status-${task.id}`} className="status-select" aria-label="Status" value={task.status}
      options={choices.map(([value, label]) => ({ value, label, icon: statusIcons[value] }))}
      onChange={(next) => {
        if (next === task.status) return;
        if (["waiting", "delivered", "canceled", "reopened"].includes(next) || (next === "in_progress" && isClosed(task.status))) { setPending(next); setReason(""); return; }
        void save(next, "");
      }} />
    {pending && <form className="task-status-form" onKeyDown={(event) => {
      if (event.key !== "Escape") return;
      event.preventDefault(); close();
    }} onSubmit={(event) => void submit(event)}>
      <p className="task-status-prompt">{prompts[pending]?.[1] || "Reason for changing status"}</p>
      {["delivered", "canceled"].includes(pending) && <p className="muted" id="task-status-impact">Closing this Task stops any active Workers.
        {waitingWake(task) != null ? ` Linked Wake e${waitingWake(task)} will also be canceled.` : " Any linked waiting Wake is also canceled."}</p>}
      <input autoFocus className="text-input" name="status_reason" aria-label={prompts[pending]?.[1]}
        aria-describedby={["delivered", "canceled"].includes(pending) ? "task-status-impact" : undefined} readOnly={busy}
        value={reason} onChange={(event) => setReason(event.target.value)} required />
      <div className="inline-form modal-actions">
        <button className="secondary" type="button" disabled={busy} onClick={close}>{pending === "canceled" ? "Keep status" : "Cancel"}</button>
        <button className="primary" type="submit" disabled={busy || !reason.trim()}>{prompts[pending]?.[0] || "Save status"}</button>
      </div>
    </form>}
  </>;
}

function waitingWake(task: TaskSummary | TaskDetail) {
  return "waiting_wake_seq" in task ? task.waiting_wake_seq : undefined;
}

function TaskAssignees({ task, bots, assign, unassign }: {
  task: TaskSummary | TaskDetail; bots: BotSummary[];
  assign(botId: string): Promise<boolean>; unassign(botId: string): Promise<boolean>;
}) {
  const candidates = bots.filter((bot) => !task.assignees.includes(bot.id));
  return <>
    <span className="meta-label">Assigned</span>
    <div className="assignee-strip">
      {task.assignees.map((id) => { const name = bots.find((bot) => bot.id === id)?.name || id; return <span className="assignee-pill" key={id}>
        <span>@{name}</span><button className="assignee-remove" aria-label={`Unassign @${name}`} type="button" onClick={() => void unassign(id)}><Icon name="close" size={11} /></button>
      </span>; })}
      <DropdownMenu.Root modal={false}>
        <DropdownMenu.Trigger asChild>
          <button type="button" className="assignee-add" title="Assign Bot" aria-label="Assign Bot">+ Assign</button>
        </DropdownMenu.Trigger>
        <DropdownMenu.Portal>
          <DropdownMenu.Content className="menu-panel floating-menu assignee-menu" align="start" sideOffset={4}>
            {candidates.length ? candidates.map((bot) => (
              <DropdownMenu.Item key={bot.id} className="menu-item" onSelect={() => void assign(bot.id)}>@{bot.name}</DropdownMenu.Item>
            )) : <span className="helper-text" style={{ padding: "var(--space-1) var(--space-2)" }}>No Bots available</span>}
          </DropdownMenu.Content>
        </DropdownMenu.Portal>
      </DropdownMenu.Root>
    </div>
  </>;
}

function TaskTags({ task, addTag, removeTag }: {
  task: TaskSummary | TaskDetail;
  addTag?(tag: string): Promise<boolean>;
  removeTag?(tag: string): Promise<boolean>;
}) {
  const [adding, setAdding] = useState(false);
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const tags = task.tags || [];
  if (!tags.length && !addTag) return null;
  const submit = async () => {
    const clean = draft.trim().replace(/^#+/, "").trim();
    if (!clean || tags.includes(clean)) { setAdding(false); setDraft(""); return; }
    if (!addTag || busy) return;
    setBusy(true);
    if (await addTag(clean)) { setAdding(false); setDraft(""); }
    setBusy(false);
  };
  const remove = async (tag: string) => {
    if (!removeTag || busy) return;
    setBusy(true);
    await removeTag(tag);
    setBusy(false);
  };
  return <>
    <span className="meta-label">Tags</span>
    <div className="task-tags-strip">
      {tags.map((tag) => <span className="task-tag-pill" key={tag}>
        <span>#{tag}</span>
        {removeTag && <button type="button" className="task-tag-remove" aria-label={`Remove tag #${tag}`} disabled={busy}
          onClick={() => void remove(tag)}><Icon name="close" size={11} /></button>}
      </span>)}
      {addTag && (adding ? (
        <input autoFocus className="task-tag-input" aria-label="Add tag" placeholder="tag" value={draft} readOnly={busy}
          onChange={(event) => setDraft(event.currentTarget.value)}
          onBlur={() => { if (!busy && !draft.trim()) { setAdding(false); setDraft(""); } }}
          onKeyDown={(event) => {
            if (event.key === "Escape") { event.preventDefault(); setAdding(false); setDraft(""); return; }
            if (event.key === "Enter") { event.preventDefault(); void submit(); }
          }} />
      ) : (
        <button type="button" className="task-tag-add" aria-label="Add tag" disabled={busy}
          onClick={() => { setDraft(""); setAdding(true); }}>+ Tag</button>
      ))}
    </div>
  </>;
}

function compactWorkspacePath(full: string, isAuto: boolean): string {
  if (isAuto) {
    const marker = "/tasks/";
    const index = full.lastIndexOf(marker);
    if (index >= 0) return full.slice(index + 1);
  }
  const parts = full.split("/").filter(Boolean);
  if (parts.length <= 3) return full;
  return `…/${parts.slice(-2).join("/")}`;
}

function TaskWorkspace({ task, save, editing: controlledEditing, onEditingChange, onOpen }: {
  task: TaskSummary | TaskDetail;
  save?(path: string): Promise<boolean>;
  editing?: boolean;
  onEditingChange?(open: boolean): void;
  onOpen?: () => void;
}) {
  const [internalEditing, setInternalEditing] = useState(false);
  const [draft, setDraft] = useState(task.workspace ?? "");
  const [busy, setBusy] = useState(false);
  const editing = controlledEditing ?? internalEditing;
  const setEditing = (next: boolean) => {
    setInternalEditing(next);
    onEditingChange?.(next);
  };
  const custom = Boolean(task.workspace?.trim());
  if (!custom && !editing) return null;
  const fullPath = task.workspace?.trim() || task.workspaceDir || `tasks/${task.id}`;
  const label = compactWorkspacePath(fullPath, !custom);
  const startEdit = () => { setDraft(task.workspace ?? ""); setEditing(true); };
  const submit = async (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy) return;
    setBusy(true);
    if (await save?.(draft.trim())) setEditing(false);
    setBusy(false);
  };
  return <>
    <span className="meta-label">Workspace</span>
    {custom && save && !editing ? (
      <div className="task-workspace-strip">
        <button type="button" className="task-workspace-path is-clickable"
          title={onOpen ? `${fullPath} — click to open folder` : `${fullPath} — click to edit workspace`}
          aria-label={onOpen ? `Open Task workspace ${fullPath}` : `Edit Task workspace ${fullPath}`}
          onClick={onOpen ?? startEdit}>{label}</button>
        {task.workspaceBranch && <span className="task-workspace-badge is-branch" title={`Git branch: ${task.workspaceBranch}`}>{task.workspaceBranch}</span>}
        {onOpen && <div className="task-workspace-actions">
          <button type="button" className="task-workspace-btn" onClick={startEdit} aria-label="Edit Task workspace">Edit</button>
        </div>}
      </div>
    ) : (
      <span className="task-workspace-path muted" title={fullPath}>{label}</span>
    )}
    {save && editing && <form className="task-status-form task-workspace-form" onKeyDown={(event) => {
      if (event.key !== "Escape") return;
      event.preventDefault(); setEditing(false);
    }} onSubmit={(event) => void submit(event)}>
      <input autoFocus className="text-input" name="workspace" aria-label="Task workspace path"
        placeholder={`Auto: tasks/${task.id} (leave blank to reset)`} readOnly={busy}
        value={draft} onChange={(event) => setDraft(event.target.value)} />
      <div className="inline-form modal-actions">
        {custom && <button className="secondary modal-actions-start" type="button" disabled={busy} onClick={() => { setBusy(true); void save("").then((ok) => { if (ok) setEditing(false); }).finally(() => setBusy(false)); }}>Reset to auto</button>}
        <button className="secondary" type="button" disabled={busy} onClick={() => setEditing(false)}>Cancel</button>
        <button className="primary" type="submit" disabled={busy}>Save workspace</button>
      </div>
    </form>}
  </>;
}
