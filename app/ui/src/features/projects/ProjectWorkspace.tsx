// Project header and action menu in the Outside UI layer.
// Delegates Task filtering and grouped rows to the Project Board module.
import { useLayoutEffect, useRef, useState } from "react";
import * as Dropdown from "@radix-ui/react-dropdown-menu";
import { transport } from "../../ipc/transport";
import { copyText } from "../../presentation";
import { Icon } from "../../components/Icon";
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

function ProjectMenu({ project, onDelete, onError }: Pick<Props, "project" | "onDelete" | "onError">) {
  return <Dropdown.Root modal={false}>
    <Dropdown.Trigger className="icon-button" title="Project menu" aria-label="Project menu">
      <Icon name="more" />
    </Dropdown.Trigger>
    <Dropdown.Portal>
      <Dropdown.Content className="menu-panel floating-menu" align="end" sideOffset={6}>
        <Dropdown.Item className="menu-item" onSelect={async () => {
          try { await copyText(project.joinRecipe || (await transport.projectDetail({ project: project.id })).joinRecipe); }
          catch (error) { onError?.(error); }
        }}>Copy CLI link</Dropdown.Item>
        <Dropdown.Item className="menu-item danger" onSelect={async () => {
          if (!window.confirm(`Delete Project “${project.title}” and its Tasks?`)) return;
          try { await transport.projectDelete({ project: project.id, confirm: true }); await onDelete?.(); }
          catch (error) { onError?.(error); }
        }}>Delete Project</Dropdown.Item>
      </Dropdown.Content>
    </Dropdown.Portal>
  </Dropdown.Root>;
}

export function ProjectWorkspace({ project, detail, bots, activeTaskId, onTask, onCreateTask, onWakeTerminal, onRefresh, onDelete, onError }: Props) {
  const wakes = detail?.openWakes ?? [];
  const running = project.counts?.activeWorkers ?? 0;
  const done = project.counts?.delivered ?? 0;
  const total = (project.counts?.todo ?? 0) + (project.counts?.inProgress ?? 0) + (project.counts?.waiting ?? 0) + done;
  return <section className="f6-canvas project-workspace">
    <header className="f6-head" data-tauri-drag-region="deep">
      <div className="f6-head-left">
        <ProjectHeading project={project} onRefresh={onRefresh} onError={onError} />
        {total > 0 && <span className="project-progress" aria-label={`${done} of ${total} tasks done`}>{done}/{total} done</span>}
        {running > 0 && <span className="state-pill is-working is-compact"><span className="live-dot is-working" aria-hidden="true" />{running} running</span>}
      </div>
      <div className="head-actions">
        <button type="button" className="primary" onClick={() => onCreateTask?.(project.id)}>+ New task</button>
        <ProjectMenu project={project} onDelete={onDelete} onError={onError} />
      </div>
    </header>
    <ProjectBoard project={{ ...project, openWakes: wakes }} tasks={project.tasks} bots={bots}
      activeTaskId={activeTaskId} onTask={onTask} onCreateTask={onCreateTask} />
    <ProjectWakes project={project.id} wakes={wakes} bots={bots} onWakeTerminal={onWakeTerminal} onRefresh={onRefresh} onError={onError} />
  </section>;
}
