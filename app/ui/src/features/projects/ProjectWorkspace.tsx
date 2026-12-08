// Project header and action menu in the Outside UI layer.
// Delegates Task filtering and grouped rows to the Project Board module.
import { useLayoutEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import { ProjectBoard } from "./ProjectBoard";
import type { BotSummary, ProjectSummary, TaskSummary } from "../../ipc/types";

interface Helpers {
  transport: { projectUpdate: (args: { project: string; title: string }) => Promise<unknown>;
    projectDelete: (args: { project: string; confirm: boolean }) => Promise<unknown> };
  copyText: (value: unknown) => Promise<unknown>;
  icon: (name: string, size: number) => Node;
  liveDot: (...args: unknown[]) => Node;
  liveElapsed: (startedMs?: number) => Node | null;
  statePill: (state: string, label: string, options: { compact: boolean }) => Node;
  formatFullTime: (value: string) => string;
  formatRelativeTime: (value: string) => string;
  needsYouLabel: (reason: string) => string;
  taskStatusLabels: Record<string, string>;
}
interface Props {
  project: ProjectSummary;
  bots: BotSummary[];
  tasks: TaskSummary[];
  activeTaskId: string | null;
  onTask?: (id: string) => void;
  onCreateTask?: (id: string) => void;
  onRefresh?: () => Promise<unknown> | void;
  onDelete?: (id: string) => Promise<unknown> | void;
  onError?: (error: unknown) => void;
  onCopyCli?: (id: string) => Promise<unknown>;
  helpers: Helpers;
}

function NativeNode({ create }: { create: () => Node }) {
  const host = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => { host.current?.replaceChildren(create()); }, [create]);
  return <span ref={host} />;
}

function ProjectHeading({ project, onRefresh, onError, update }: Pick<Props, "project" | "onRefresh" | "onError"> & {
  update: Helpers["transport"]["projectUpdate"];
}) {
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
      if (next && next !== project.title) await update({ project: project.id, title: next });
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

function ProjectMenu({ project, onDelete, onError, onCopyCli, helpers }: Pick<Props,
  "project" | "onDelete" | "onError" | "onCopyCli" | "helpers">) {
  const menu = useRef<HTMLDetailsElement>(null);
  return <details ref={menu} className="menu">
    <summary className="icon-button" title="Project menu" aria-label="Project menu">
      <NativeNode create={() => helpers.icon("more", 16)} />
    </summary>
    <div className="menu-panel">
      <button type="button" className="menu-item" onClick={async () => {
        if (menu.current) menu.current.open = false;
        try { await helpers.copyText(project.joinRecipe || await onCopyCli?.(project.id)); }
        catch (error) { onError?.(error); }
      }}>Copy CLI link</button>
      <button type="button" className="menu-item danger" onClick={async () => {
        if (menu.current) menu.current.open = false;
        if (!window.confirm(`Delete Project “${project.title}” and its Tasks?`)) return;
        try {
          await helpers.transport.projectDelete({ project: project.id, confirm: true });
          await onDelete?.(project.id);
        } catch (error) { onError?.(error); }
      }}>Delete Project</button>
    </div>
  </details>;
}

export function ProjectWorkspace(props: Props): ReactNode {
  const { project, bots, tasks, activeTaskId, onTask, onCreateTask, onRefresh, onDelete, onError, onCopyCli, helpers } = props;
  return <>
    <header className="f6-head" data-tauri-drag-region="deep">
      <div className="f6-head-left">
        <ProjectHeading project={project} onRefresh={onRefresh} onError={onError}
          update={helpers.transport.projectUpdate} />
        {(project.counts?.activeWorkers ?? 0) > 0 && <NativeNode create={() =>
          helpers.statePill("working", `${project.counts.activeWorkers} running`, { compact: true })} />}
      </div>
      <div className="head-actions">
        <button type="button" className="primary" onClick={() => onCreateTask?.(project.id)}>+ New task</button>
        <ProjectMenu project={project} onDelete={onDelete} onError={onError}
          onCopyCli={onCopyCli} helpers={helpers} />
      </div>
    </header>
    <ProjectBoard project={project} tasks={tasks} bots={bots} activeTaskId={activeTaskId}
      onTask={onTask} onCreateTask={onCreateTask} onCopyCli={onCopyCli} helpers={helpers} />
  </>;
}
