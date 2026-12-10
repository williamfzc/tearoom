/**
 * Creation forms for Bots, Projects, and Tasks in the desktop Outside layer.
 * The shell owns modal focus and navigation after creation.
 */
import { useEffect, useState, type FormEvent } from "react";
import { transport } from "../ipc/transport";
import type { AgentDto, BotSummary, TaskSummary, WorkspaceSnapshot } from "../ipc/types";
import { BotForm } from "./bots/BotForm";
import { Icon } from "../components/Icon";
import { Select } from "../components/Select";

export type CreateKind = "project" | "bot" | "task";

export interface CreateModalProps {
  kind: CreateKind;
  snapshot: WorkspaceSnapshot;
  projectId?: string;
  onCancel: () => void;
  onBot: (created: Pick<BotSummary, "id">) => Promise<void>;
  onProject: (id: string) => Promise<void> | undefined;
  onTask: (owner: string, created: Pick<TaskSummary, "id">) => Promise<void>;
}

export function CreateModal(props: CreateModalProps) {
  if (props.kind === "bot") return <BotCreate {...props} />;
  if (props.kind === "project") return <ProjectCreate {...props} />;
  return <TaskCreate {...props} />;
}

function BotCreate({ onCancel, onBot }: CreateModalProps) {
  const [agents, setAgents] = useState<AgentDto[]>([]);
  const [loaded, setLoaded] = useState(false);
  useEffect(() => { let active = true; void transport.agents().then((result) => { if (active) setAgents(result?.agents || []); }).catch(() => { if (active) setAgents([]); }).finally(() => { if (active) setLoaded(true); }); return () => { active = false; }; }, []);
  if (!loaded) return <div className="panel-box onboarding-card">
    <div className="modal-head"><h2>Create a Bot</h2><button type="button" className="icon-button" aria-label="Close" onClick={onCancel}><Icon name="close" size={15} /></button></div>
    <p className="inline-loading" role="status"><Icon name="spinner" size={14} className="spin-icon" />Finding local Agents…</p>
  </div>;
  return <div className="panel-box onboarding-card">
    <div className="modal-head"><h2>Create a Bot</h2><button type="button" className="icon-button" aria-label="Close" onClick={onCancel}><Icon name="close" size={15} /></button></div>
    <BotForm mode="create" agents={agents} submitLabel="Create Bot" onCancel={onCancel} onSubmit={async ({ name, command, soul }) => { const created = await transport.botCreate({ name, command, soul: soul || null }); await onBot(created); }} />
  </div>;
}

function ProjectCreate({ onCancel, onProject }: CreateModalProps) {
  const [title, setTitle] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault(); const clean = title.trim();
    if (!clean) { setError("Project title is required."); return; }
    setBusy(true); setError("");
    try { const project = await transport.projectCreate({ title: clean }); await onProject(project.id); }
    catch (reason) { setError(String(reason instanceof Error ? reason.message : reason)); }
    finally { setBusy(false); }
  }
  return <form className="modal-form" id="project-composer" onSubmit={submit}>
    <div className="modal-head"><h2>New Project</h2><button type="button" className="icon-button" aria-label="Close" onClick={onCancel}><Icon name="close" size={15} /></button></div>
    <input autoFocus className="text-input" name="title" required placeholder="Project title" aria-label="Project title" value={title} onChange={(event) => setTitle(event.target.value)} />
    {error && <p className="error" role="status">{error}</p>}
    <div className="inline-form"><button className="primary" disabled={busy}>Create Project</button><button type="button" className="secondary" onClick={onCancel}>Cancel</button></div>
  </form>;
}

function TaskCreate({ snapshot, projectId, onCancel, onTask }: CreateModalProps) {
  const [owner, setOwner] = useState(projectId || snapshot.projects[0]?.id || "");
  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [workspace, setWorkspace] = useState("");
  const [assigned, setAssigned] = useState<string[]>([]);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const handoff = assigned.length !== 1;
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault(); const submitter = (event.nativeEvent as SubmitEvent).submitter;
    setBusy(true); setError("");
    try {
      const created = await transport.taskCreate({ project: owner, title: title.trim(), description: description.trim(), workspace: workspace.trim() || undefined, assignBots: assigned.length ? assigned : undefined, handoff: submitter instanceof HTMLButtonElement && submitter.dataset.handoff === "true" || undefined });
      await onTask(owner, created);
    } catch (reason) { setError(String(reason instanceof Error ? reason.message : reason)); }
    finally { setBusy(false); }
  }
  const toggle = (id: string) => setAssigned((current) => current.includes(id) ? current.filter((item) => item !== id) : [...current, id]);
  return <form className="modal-form" id="task-composer" onSubmit={submit}>
    <div className="modal-head"><h2>New Task</h2><button type="button" className="icon-button" aria-label="Close" onClick={onCancel}><Icon name="close" size={15} /></button></div>
    <Select autoFocus={!projectId} className="text-input" name="project" aria-label="Project" value={owner} onChange={setOwner}
      options={snapshot.projects.map((project) => ({ value: project.id, label: project.title }))} />
    <input autoFocus={Boolean(projectId)} className="text-input" name="title" required placeholder="Task title" aria-label="Task title" value={title} onChange={(event) => setTitle(event.target.value)} />
    <textarea className="text-area" name="description" placeholder="Completion criteria (optional)" aria-label="Completion criteria" value={description} onChange={(event) => setDescription(event.target.value)} />
    <input className="text-input" name="workspace" placeholder="Workspace directory (optional — defaults to tasks/<id>)" aria-label="Workspace directory" value={workspace} onChange={(event) => setWorkspace(event.target.value)} />
    {snapshot.bots.length > 0 && <fieldset className="member-strip"><legend className="field-label">Assignees (optional)</legend>{snapshot.bots.map((bot) => <label key={bot.id} className="member-pill"><input type="checkbox" name="assign" value={bot.id} checked={assigned.includes(bot.id)} onChange={() => toggle(bot.id)} />@{bot.name}</label>)}</fieldset>}
    {error && <p className="error" role="status">{error}</p>}
    <div className="inline-form"><button className="primary" disabled={busy}>Create Task</button><button className="secondary" data-handoff="true" disabled={busy || handoff} hidden={!snapshot.bots.length}>Create and hand off</button><button type="button" className="secondary" onClick={onCancel}>Cancel</button></div>
  </form>;
}
