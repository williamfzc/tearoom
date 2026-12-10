// Task status and Bot assignment controls in the Side Peek.
// Each mutation routes through the parent refresh and error policy.
import { Fragment, useRef, useState } from "react";
import type { TaskDetail, TaskSummary, BotSummary } from "../../ipc/types";
import { taskStatusLabels } from "../../presentation";
import { Icon } from "../../components/Icon";

const isClosed = (status: string) => status === "delivered" || status === "canceled";
const prompts: Record<string, [string, string]> = {
  waiting: ["Mark as waiting", "Why is this Task waiting?"],
  delivered: ["Mark delivered", "What was delivered?"],
  canceled: ["Cancel Task", "Why cancel this Task?"],
  reopened: ["Reopen Task", "Why reopen this Task?"],
  in_progress: ["Reopen Task", "Why reopen this Task?"],
};

export function TaskMeta({ task, bots, status, assign, unassign }: {
  task: TaskSummary | TaskDetail; bots: BotSummary[];
  status(set: string, reason: string): Promise<boolean>;
  assign(botId: string, handoff?: boolean): Promise<boolean>;
  unassign(botId: string): Promise<boolean>;
}) {
  return <div className="task-meta-strip"><TaskStatus task={task} save={status} /><TaskAssignees task={task} bots={bots} assign={assign} unassign={unassign} /></div>;
}

function TaskStatus({ task, save }: { task: TaskSummary | TaskDetail; save(set: string, reason: string): Promise<boolean> }) {
  const [pending, setPending] = useState("");
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const select = useRef<HTMLSelectElement>(null);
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
    <select ref={select} name="status" id={`task-status-${task.id}`} className="status-select" aria-label="Status" value={task.status}
      onChange={(event) => {
        const next = event.target.value;
        if (next === task.status) return;
        if (["waiting", "delivered", "canceled", "reopened"].includes(next) || (next === "in_progress" && isClosed(task.status))) { setPending(next); setReason(""); return; }
        void save(next, "");
      }}>
      {choices.map(([value, label]) => <option key={value} value={value}>{label}</option>)}
    </select>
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
      <div className="inline-form"><button className="primary" type="submit" disabled={busy || !reason.trim()}>{prompts[pending]?.[0] || "Save status"}</button>
        <button className="secondary" type="button" disabled={busy} onClick={close}>{pending === "canceled" ? "Keep status" : "Cancel"}</button></div>
    </form>}
  </>;
}

function waitingWake(task: TaskSummary | TaskDetail) {
  return "waiting_wake_seq" in task ? task.waiting_wake_seq : undefined;
}

function TaskAssignees({ task, bots, assign, unassign }: {
  task: TaskSummary | TaskDetail; bots: BotSummary[];
  assign(botId: string, handoff?: boolean): Promise<boolean>; unassign(botId: string): Promise<boolean>;
}) {
  const open = !isClosed(task.status);
  const picker = useRef<HTMLDetailsElement>(null);
  const choose = (bot: BotSummary, handoff: boolean) => {
    if (picker.current) picker.current.open = false;
    void assign(bot.id, handoff);
  };
  return <>
    <span className="meta-label">Assigned</span>
    <div className="assignee-strip">
      {task.assignees.map((id) => { const name = bots.find((bot) => bot.id === id)?.name || id; return <span className="assignee-pill" key={id}>
        <span>@{name}</span><button className="assignee-remove" aria-label={`Unassign @${name}`} type="button" onClick={() => void unassign(id)}><Icon name="close" size={11} /></button>
      </span>; })}
      <details className="assignee-picker" ref={picker}>
        <summary className="assignee-add" title="Assign Bot" aria-label="Assign Bot">+ Assign</summary>
        <div className="menu-panel assignee-menu">{bots.filter((bot) => open || !task.assignees.includes(bot.id)).map((bot) => <Fragment key={bot.id}>
          {!task.assignees.includes(bot.id) && <button className="menu-item" type="button" onClick={() => choose(bot, false)}>Assign @{bot.name}</button>}
          {open && <button className="menu-item" type="button" onClick={() => choose(bot, true)}>Hand off to @{bot.name}</button>}
        </Fragment>)}</div>
      </details>
    </div>
  </>;
}
