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
  const [description, setDescription] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault(); const clean = title.trim();
    if (!clean) { setError("Project title is required."); return; }
    setBusy(true); setError("");
    try {
      const cleanDescription = description.trim();
      const project = await transport.projectCreate(
        cleanDescription ? { title: clean, description: cleanDescription } : { title: clean },
      );
      await onProject(project.id);
    }
    catch (reason) { setError(String(reason instanceof Error ? reason.message : reason)); }
    finally { setBusy(false); }
  }
  return <form className="modal-form" id="project-composer" onSubmit={submit}>
    <div className="modal-head"><h2>New Project</h2><button type="button" className="icon-button" aria-label="Close" onClick={onCancel}><Icon name="close" size={15} /></button></div>
    <input autoFocus className="text-input" name="title" required placeholder="Project title" aria-label="Project title" value={title} onChange={(event) => setTitle(event.target.value)} />
    <textarea className="text-area" name="description" rows={2} placeholder="Description (optional — helps Bots route tasks)" aria-label="Project description" value={description} onChange={(event) => setDescription(event.target.value)} />
    {error && <p className="error" role="status">{error}</p>}
    <div className="inline-form modal-actions">
      <button type="button" className="secondary" onClick={onCancel}>Cancel</button>
      <button className="primary" disabled={busy}>Create Project</button>
    </div>
  </form>;
}

function TaskCreate({ snapshot, projectId, onCancel, onTask }: CreateModalProps) {
  const [owner, setOwner] = useState(projectId || snapshot.projects[0]?.id || "");
  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setBusy(true); setError("");
    try {
      const created = await transport.taskCreate({ project: owner, title: title.trim(), description: description.trim() });
      await onTask(owner, created);
    } catch (reason) { setError(String(reason instanceof Error ? reason.message : reason)); }
    finally { setBusy(false); }
  }
  return <form className="modal-form" id="task-composer" onSubmit={submit}>
    <div className="modal-head"><h2>New Task</h2><button type="button" className="icon-button" aria-label="Close" onClick={onCancel}><Icon name="close" size={15} /></button></div>
    <Select autoFocus={!projectId} className="text-input" name="project" aria-label="Project" value={owner} onChange={setOwner}
      options={snapshot.projects.map((project) => ({ value: project.id, label: project.title }))} />
    <input autoFocus={Boolean(projectId)} className="text-input" name="title" required placeholder="Task title" aria-label="Task title" value={title} onChange={(event) => setTitle(event.target.value)} />
    <textarea className="text-area" name="description" placeholder="Completion criteria (optional)" aria-label="Completion criteria" value={description} onChange={(event) => setDescription(event.target.value)} />
    {error && <p className="error" role="status">{error}</p>}
    <div className="inline-form modal-actions">
      <button type="button" className="secondary" onClick={onCancel}>Cancel</button>
      <button className="primary" disabled={busy}>Create Task</button>
    </div>
  </form>;
}
