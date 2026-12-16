/**
 * Creation forms for Bots, Projects, and Tasks in the desktop Outside layer.
 * Asks for a target machine only when multi-host context leaves ownership ambiguous.
 */
import { useEffect, useState, type FormEvent } from "react";
import { LOCAL_HOST_KEY, LOCAL_HOST_LABEL, type HostKey } from "../ipc/hosts";
import { transport } from "../ipc/transport";
import type { AgentDto, BotSummary, TaskSummary, WorkspaceSnapshot } from "../ipc/types";
import { combineHosts, hostStatusLabel, resolveCreateDestination, type HostDirectoryEntry } from "../state/hostDirectory";
import type { Route } from "../state/useWorkspace";
import { BotForm } from "./bots/BotForm";
import { Icon } from "../components/Icon";
import { Select } from "../components/Select";

export type CreateKind = "project" | "bot" | "task";

export interface CreateModalProps {
  kind: CreateKind;
  snapshot?: WorkspaceSnapshot;
  hosts?: HostDirectoryEntry[];
  activeHostKey?: HostKey;
  routeKind?: Route["kind"];
  pinnedHostKey?: HostKey;
  projectId?: string;
  onCancel: () => void;
  onBot: (created: Pick<BotSummary, "id">, hostKey: HostKey) => Promise<void>;
  onProject: (id: string, hostKey: HostKey) => Promise<void> | undefined;
  onTask: (owner: string, created: Pick<TaskSummary, "id">, hostKey: HostKey) => Promise<void>;
}

function normalizedHosts(props: CreateModalProps): HostDirectoryEntry[] {
  if (props.hosts?.length) return props.hosts;
  return [{ key: LOCAL_HOST_KEY, kind: "local", label: LOCAL_HOST_LABEL, status: "online", snapshot: props.snapshot }];
}

function HostDestinationField({ value, candidates, unavailable, onChange }: {
  value: HostKey;
  candidates: HostDirectoryEntry[];
  unavailable: HostDirectoryEntry[];
  onChange: (next: HostKey) => void;
}) {
  const options = [
    ...(!value ? [{ value: "", label: "Choose machine…" }] : []),
    ...candidates.map((entry) => ({ value: entry.key, label: entry.label })),
  ];
  return (
    <div className="bot-field create-host-field">
      <label className="field-label" htmlFor="create-host-select">Machine</label>
      <Select id="create-host-select" className="text-input" name="host" aria-label="Machine"
        value={value} options={options} onChange={onChange} />
      {unavailable.length > 0 && (
        <span className="helper-text">
          Unavailable: {unavailable.map((entry) => `${entry.label} (${hostStatusLabel(entry.status)})`).join(", ")}
        </span>
      )}
    </div>
  );
}

export function CreateModal(props: CreateModalProps) {
  if (props.kind === "bot") return <BotCreate {...props} />;
  if (props.kind === "project") return <ProjectCreate {...props} />;
  return <TaskCreate {...props} />;
}

function BotCreate(props: CreateModalProps) {
  const { onCancel, onBot, activeHostKey = LOCAL_HOST_KEY, routeKind = "empty", pinnedHostKey } = props;
  const entries = normalizedHosts(props);
  const destination = resolveCreateDestination({ kind: "bot", entries, activeHostKey, routeKind, pinnedHostKey });
  const [targetHost, setTargetHost] = useState<HostKey>(destination.hostKey || "");
  const [agents, setAgents] = useState<AgentDto[]>([]);
  const [loadedHost, setLoadedHost] = useState<HostKey | null>(null);

  useEffect(() => {
    if (!targetHost) { setAgents([]); setLoadedHost(null); return; }
    let active = true;
    setLoadedHost(null);
    void transport.forHost(targetHost).agents()
      .then((result) => { if (active) setAgents(result?.agents || []); })
      .catch(() => { if (active) setAgents([]); })
      .finally(() => { if (active) setLoadedHost(targetHost); });
    return () => { active = false; };
  }, [targetHost]);

  const loading = Boolean(targetHost) && loadedHost !== targetHost;
  return (
    <div className="panel-box onboarding-card">
      <div className="modal-head">
        <h2>Create a Bot</h2>
        <button type="button" className="icon-button" aria-label="Close" onClick={onCancel}><Icon name="close" size={15} /></button>
      </div>
      {destination.ask && (
        <HostDestinationField value={targetHost} candidates={destination.candidates} unavailable={destination.unavailable} onChange={setTargetHost} />
      )}
      {!targetHost ? (
        <div className="create-host-pending">
          <p className="helper-text">Choose which machine should host this Bot.</p>
          <div className="inline-form modal-actions">
            <button type="button" className="secondary" onClick={onCancel}>Cancel</button>
          </div>
        </div>
      ) : loading ? (
        <p className="inline-loading" role="status"><Icon name="spinner" size={14} className="spin-icon" />Finding {targetHost === LOCAL_HOST_KEY ? "local" : "server"} Agents…</p>
      ) : (
        <BotForm key={targetHost} mode="create" hostKey={targetHost} agents={agents} submitLabel="Create Bot" onCancel={onCancel}
          onSubmit={async ({ name, command, soul }) => {
            const created = await transport.forHost(targetHost).botCreate({ name, command, soul: soul || null });
            await onBot(created, targetHost);
          }} />
      )}
    </div>
  );
}

function ProjectCreate(props: CreateModalProps) {
  const { onCancel, onProject, activeHostKey = LOCAL_HOST_KEY, routeKind = "empty", pinnedHostKey } = props;
  const entries = normalizedHosts(props);
  const destination = resolveCreateDestination({ kind: "project", entries, activeHostKey, routeKind, pinnedHostKey });
  const [targetHost, setTargetHost] = useState<HostKey>(destination.hostKey || "");
  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const clean = title.trim();
    if (!targetHost) { setError("Choose a machine for this Project."); return; }
    if (!clean) { setError("Project title is required."); return; }
    setBusy(true); setError("");
    try {
      const cleanDescription = description.trim();
      const project = await transport.forHost(targetHost).projectCreate(
        cleanDescription ? { title: clean, description: cleanDescription } : { title: clean },
      );
      await onProject(project.id, targetHost);
    } catch (reason) { setError(String(reason instanceof Error ? reason.message : reason)); }
    finally { setBusy(false); }
  }

  return (
    <form className="modal-form" id="project-composer" onSubmit={submit}>
      <div className="modal-head">
        <h2>New Project</h2>
        <button type="button" className="icon-button" aria-label="Close" onClick={onCancel}><Icon name="close" size={15} /></button>
      </div>
      {destination.ask && (
        <HostDestinationField value={targetHost} candidates={destination.candidates} unavailable={destination.unavailable} onChange={setTargetHost} />
      )}
      <input autoFocus className="text-input" name="title" required placeholder="Project title" aria-label="Project title" value={title} onChange={(event) => setTitle(event.target.value)} />
      <textarea className="text-area" name="description" rows={2} placeholder="Description (optional — helps Bots route tasks)" aria-label="Project description" value={description} onChange={(event) => setDescription(event.target.value)} />
      {error && <p className="error" role="status">{error}</p>}
      <div className="inline-form modal-actions">
        <button type="button" className="secondary" onClick={onCancel}>Cancel</button>
        <button className="primary" disabled={busy || !targetHost}>Create Project</button>
      </div>
    </form>
  );
}

const encodeProjectOption = (hostKey: HostKey, projectId: string) => `${hostKey}\0${projectId}`;
const decodeProjectOption = (value: string): { hostKey: HostKey; projectId: string } => {
  const sep = value.indexOf("\0");
  return sep === -1 ? { hostKey: LOCAL_HOST_KEY, projectId: value } : { hostKey: value.slice(0, sep), projectId: value.slice(sep + 1) };
};

function TaskCreate(props: CreateModalProps) {
  const { projectId, pinnedHostKey, activeHostKey = LOCAL_HOST_KEY, onCancel, onTask } = props;
  const entries = normalizedHosts(props);
  const combined = combineHosts(entries);
  const scopedProjects = pinnedHostKey
    ? combined.projects.filter((item) => item.hostKey === pinnedHostKey)
    : combined.projects;
  const initial = scopedProjects.find((item) => item.project.id === projectId && (!pinnedHostKey || item.hostKey === pinnedHostKey))
    ?? scopedProjects.find((item) => item.hostKey === activeHostKey)
    ?? scopedProjects[0];
  const [selected, setSelected] = useState(initial ? encodeProjectOption(initial.hostKey, initial.project.id) : "");
  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  const chosen = decodeProjectOption(selected);
  const chosenMeta = scopedProjects.find((item) => item.hostKey === chosen.hostKey && item.project.id === chosen.projectId);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!chosen.projectId) { setError("Choose a Project first."); return; }
    setBusy(true); setError("");
    try {
      const created = await transport.forHost(chosen.hostKey).taskCreate({
        project: chosen.projectId, title: title.trim(), description: description.trim(),
      });
      await onTask(chosen.projectId, created, chosen.hostKey);
    } catch (reason) { setError(String(reason instanceof Error ? reason.message : reason)); }
    finally { setBusy(false); }
  }

  return (
    <form className="modal-form" id="task-composer" onSubmit={submit}>
      <div className="modal-head">
        <h2>New Task</h2>
        <button type="button" className="icon-button" aria-label="Close" onClick={onCancel}><Icon name="close" size={15} /></button>
      </div>
      <Select autoFocus={!projectId} className="text-input" name="project" aria-label="Project" value={selected} onChange={setSelected}
        options={scopedProjects.map((item) => ({
          value: encodeProjectOption(item.hostKey, item.project.id),
          label: combined.isMultiHost && !pinnedHostKey ? `${item.project.title} · ${item.hostLabel}` : item.project.title,
        }))} />
      {combined.isMultiHost && pinnedHostKey && chosenMeta && (
        <p className="helper-text">Destination: {chosenMeta.hostLabel}</p>
      )}
      <input autoFocus={Boolean(projectId)} className="text-input" name="title" required placeholder="Task title" aria-label="Task title" value={title} onChange={(event) => setTitle(event.target.value)} />
      <textarea className="text-area" name="description" placeholder="Completion criteria (optional)" aria-label="Completion criteria" value={description} onChange={(event) => setDescription(event.target.value)} />
      {error && <p className="error" role="status">{error}</p>}
      <div className="inline-form modal-actions">
        <button type="button" className="secondary" onClick={onCancel}>Cancel</button>
        <button className="primary" disabled={busy || !chosen.projectId}>Create Task</button>
      </div>
    </form>
  );
}
