// Project header and action menu in the Outside UI layer.
// Delegates Task filtering and grouped rows to the Project Board module.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import * as Dropdown from "@radix-ui/react-dropdown-menu";
import { transport } from "../../ipc/transport";
import { Icon } from "../../components/Icon";
import { useConfirm } from "../../components/WorkspaceDialog";
import { ProjectWakes } from "./ProjectWakes";
import { ProjectBoard } from "./ProjectBoard";
import type { BotSummary, ProjectDetail, ProjectSummary } from "../../ipc/types";

interface Props {
  project: ProjectSummary;
  detail?: ProjectDetail;
  bots: BotSummary[];
  activeTaskId: string | null;
  onTask?: (id: string) => void;
  onCreateTask?: (id: string) => void;
  onWakeTerminal?: (project: string, seq: number, occurrence: number) => void;
  onRefresh?: () => Promise<unknown> | void;
  onDelete?: () => Promise<unknown> | void;
  onError?: (error: unknown) => void;
}

function ProjectHeading({ project, onRefresh, onError }: Pick<Props, "project" | "onRefresh" | "onError">) {
  const [editing, setEditing] = useState(false);
  const [title, setTitle] = useState(project.title);
  const input = useRef<HTMLInputElement>(null);
  const finished = useRef(false);
  useLayoutEffect(() => { if (editing) { input.current?.focus(); input.current?.select(); } }, [editing]);
  const finish = async (save: boolean) => {
    if (finished.current) return;
    finished.current = true;
    setEditing(false);
    if (!save) return;
    const next = title.trim();
    try {
      if (next && next !== project.title) await transport.projectUpdate({ project: project.id, title: next });
      await onRefresh?.();
    } catch (error) { onError?.(error); }
  };
  if (editing) return <input ref={input} className="title-edit-input" value={title}
    aria-label="Project title" onChange={(event) => setTitle(event.currentTarget.value)}
    onBlur={() => void finish(true)}
    onKeyDown={(event) => {
      if (event.key === "Enter") void finish(true);
      if (event.key === "Escape") { event.stopPropagation(); void finish(false); }
    }} />;
  return <h1 className="room-title editable-title" tabIndex={0} title="Click to rename Project"
    onClick={() => { finished.current = false; setTitle(project.title); setEditing(true); }}
    onKeyDown={(event) => { if (event.key === "Enter") { finished.current = false; setTitle(project.title); setEditing(true); } }}>
    {project.title}
  </h1>;
}

function ProjectDescriptionEditor({ project, description, onStopEdit, onRefresh, onError }: {
  project: ProjectSummary;
  description: string;
  onStopEdit: () => void;
  onRefresh?: () => Promise<unknown> | void;
  onError?: (error: unknown) => void;
}) {
  const [draft, setDraft] = useState(description);
  const input = useRef<HTMLInputElement>(null);
  const finished = useRef(false);
  useLayoutEffect(() => { input.current?.focus(); input.current?.select(); }, []);
  const finish = async (save: boolean) => {
    if (finished.current) return;
    finished.current = true;
    onStopEdit();
    if (!save) return;
    const next = draft.trim();
    if (next === description) return;
    try {
      await transport.projectUpdate({ project: project.id, description: next });
      await onRefresh?.();
    } catch (error) { onError?.(error); }
  };
  return <input ref={input} className="text-input project-description-input" value={draft}
    placeholder="Description (optional — helps Bots route tasks)" aria-label="Project description"
    onChange={(event) => setDraft(event.currentTarget.value)}
    onBlur={() => void finish(true)}
    onKeyDown={(event) => {
      if (event.key === "Enter") { event.preventDefault(); void finish(true); }
      if (event.key === "Escape") { event.stopPropagation(); void finish(false); }
    }} />;
}

function ProjectMenu({ project, onEditDescription, onDelete, onError }: Pick<Props, "project" | "onDelete" | "onError"> & { onEditDescription: () => void }) {
  const confirm = useConfirm();
  const skipCloseFocus = useRef(false);
  return <Dropdown.Root modal={false}>
    <Dropdown.Trigger className="icon-button" title="Project menu" aria-label="Project menu">
      <Icon name="more" />
    </Dropdown.Trigger>
    <Dropdown.Portal>
      <Dropdown.Content className="menu-panel floating-menu" align="end" sideOffset={6}
        onCloseAutoFocus={(event) => { if (skipCloseFocus.current) { event.preventDefault(); skipCloseFocus.current = false; } }}>
        <Dropdown.Item className="menu-item" onSelect={() => { skipCloseFocus.current = true; onEditDescription(); }}>
          Edit description
        </Dropdown.Item>
        <Dropdown.Separator className="menu-separator" />
        <Dropdown.Item className="menu-item danger" onSelect={async () => {
          if (!await confirm({ title: `Delete Project “${project.title}”?`, message: "All Tasks and records in this Project will be permanently removed.", confirmLabel: "Delete Project", danger: true })) return;
          try { await transport.projectDelete({ project: project.id, confirm: true }); await onDelete?.(); }
          catch (error) { onError?.(error); }
        }}>Delete Project</Dropdown.Item>
      </Dropdown.Content>
    </Dropdown.Portal>
  </Dropdown.Root>;
}

export function ProjectWorkspace({ project, detail, bots, activeTaskId, onTask, onCreateTask, onWakeTerminal, onRefresh, onDelete, onError }: Props) {
  const [editingDescription, setEditingDescription] = useState(false);
  useEffect(() => { setEditingDescription(false); }, [project.id]);
  const description = (project.description ?? detail?.description ?? "").trim();
  const wakes = detail?.openWakes ?? [];
  const done = project.counts?.delivered ?? 0;
  const total = (project.counts?.todo ?? 0) + (project.counts?.inProgress ?? 0) + (project.counts?.waiting ?? 0) + done;
  return <section className="f6-canvas project-workspace">
    <header className="f6-head" data-tauri-drag-region="deep">
      <div className="f6-head-left">
        <ProjectHeading project={project} onRefresh={onRefresh} onError={onError} />
        {total > 0 && <span className="project-progress" aria-label={`${done} of ${total} tasks done`}>{done}/{total} done</span>}
      </div>
      <div className="head-actions">
        <button type="button" className="primary" onClick={() => onCreateTask?.(project.id)}>+ New Task</button>
        <ProjectMenu project={project} onEditDescription={() => setEditingDescription(true)} onDelete={onDelete} onError={onError} />
      </div>
    </header>
    {editingDescription
      ? <ProjectDescriptionEditor key={project.id} project={project} description={description}
          onStopEdit={() => setEditingDescription(false)} onRefresh={onRefresh} onError={onError} />
      : description
        ? <p className="project-description" tabIndex={0} title={`${description} — click to edit`}
            onClick={() => setEditingDescription(true)}
            onKeyDown={(event) => { if (event.key === "Enter") setEditingDescription(true); }}>
            {description}
          </p>
        : null}
    <ProjectBoard project={{ ...project, openWakes: wakes }} tasks={project.tasks} bots={bots}
      activeTaskId={activeTaskId} onTask={onTask} onCreateTask={onCreateTask}
      onRefresh={onRefresh} onError={onError} />
    <ProjectWakes project={project.id} wakes={wakes} bots={bots} onWakeTerminal={onWakeTerminal} onRefresh={onRefresh} onError={onError} />
  </section>;
}
