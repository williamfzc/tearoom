// Project header and action menu in the Outside UI layer.
// Delegates Task filtering and grouped rows to the Project Board module.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import * as Dropdown from "@radix-ui/react-dropdown-menu";
import { transport } from "../../ipc/transport";
import { Icon } from "../../components/Icon";
import { useConfirm } from "../../components/WorkspaceDialog";
import { ProjectWakes } from "./ProjectWakes";
import { BOARD_GROUP_OPTIONS, ProjectBoard, readBoardGroupBy, saveBoardGroupBy, type BoardGroupBy } from "./ProjectBoard";
import type { BotSummary, ProjectDetail, ProjectSummary } from "../../ipc/types";

interface Props {
  hostKey?: string;
  hostLabel?: string;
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

function ProjectHeading({ project, description, onRefresh, onError }: Pick<Props, "project" | "onRefresh" | "onError"> & { description?: string }) {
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
  return <h1 className="room-title">
    <button type="button" className="editable-title project-title-trigger"
      title={description ? `${description} — click to rename Project` : "Click to rename Project"}
      onClick={() => { finished.current = false; setTitle(project.title); setEditing(true); }}>
      {project.title}
    </button>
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

function ProjectMenu({ project, hostLabel, onEditDescription, onDelete, onError }: Pick<Props, "project" | "hostLabel" | "onDelete" | "onError"> & { onEditDescription: () => void }) {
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
        {transport.capabilities.openFiles && <Dropdown.Item className="menu-item" onSelect={() => {
          transport.projectFilesOpen({ project: project.id }).catch(onError);
        }}>Open folder</Dropdown.Item>}
        {transport.capabilities.openFiles && <Dropdown.Separator className="menu-separator" />}
        <Dropdown.Item className="menu-item danger" onSelect={async () => {
          const scope = hostLabel ? `On ${hostLabel}: ` : "";
          if (!await confirm({ title: `Delete Project “${project.title}”?`, message: `${scope}All Tasks, records, and the entire Project folder will be permanently removed.`, confirmLabel: "Delete Project", danger: true })) return;
          try { await transport.projectDelete({ project: project.id, confirm: true }); await onDelete?.(); }
          catch (error) { onError?.(error); }
        }}>Delete Project</Dropdown.Item>
      </Dropdown.Content>
    </Dropdown.Portal>
  </Dropdown.Root>;
}

function GroupByMenu({ value, onChange }: { value: BoardGroupBy; onChange: (next: BoardGroupBy) => void }) {
  const current = BOARD_GROUP_OPTIONS.find((option) => option.value === value)?.label || "Status";
  const label = value === "status" ? "Group by" : `Group: ${current}`;
  return <Dropdown.Root modal={false}>
    <Dropdown.Trigger className={`icon-button task-group-toggle${value !== "status" ? " is-active" : ""}`}
      aria-label={value === "status" ? "Group tasks" : `Group by: ${current}`} title="Group tasks">
      <Icon name="layers" size={14} />
      <span>{label}</span>
    </Dropdown.Trigger>
    <Dropdown.Portal>
      <Dropdown.Content className="menu-panel floating-menu rail-view-menu" align="end" sideOffset={6}>
        <Dropdown.Label className="rail-menu-label">Group by</Dropdown.Label>
        {BOARD_GROUP_OPTIONS.map((option) => (
          <Dropdown.Item key={option.value} className="menu-item rail-menu-option" onSelect={() => onChange(option.value)}>
            <span>{option.label}</span>
            {value === option.value && <Icon name="check" size={13} />}
          </Dropdown.Item>
        ))}
      </Dropdown.Content>
    </Dropdown.Portal>
  </Dropdown.Root>;
}

export function ProjectWorkspace({ hostKey = "local", hostLabel, project, detail, bots, activeTaskId, onTask, onCreateTask, onWakeTerminal, onRefresh, onDelete, onError }: Props) {
  const [editingDescription, setEditingDescription] = useState(false);
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [activeFilterCount, setActiveFilterCount] = useState(0);
  const [groupBy, setGroupBy] = useState<BoardGroupBy>(readBoardGroupBy);
  useEffect(() => {
    setEditingDescription(false);
    setFiltersOpen(false);
    setActiveFilterCount(0);
  }, [hostKey, project.id]);
  const description = (project.description ?? detail?.description ?? "").trim();
  const wakes = detail?.openWakes ?? [];
  const showFilterToggle = project.tasks.length >= 5 || activeFilterCount > 0 || filtersOpen;
  const updateGroupBy = (next: BoardGroupBy) => {
    saveBoardGroupBy(next);
    setGroupBy(next);
  };
  return <section className="f6-canvas project-workspace">
    <header className="f6-head" data-tauri-drag-region="deep">
      <div className="f6-head-left">
        <ProjectHeading project={project} description={description} onRefresh={onRefresh} onError={onError} />
        {hostLabel && <span className="host-context-label">{hostLabel}</span>}
      </div>
      <div className="head-actions">
        {project.tasks.length > 0 && <GroupByMenu value={groupBy} onChange={updateGroupBy} />}
        {showFilterToggle && (
          <button type="button" className={`icon-button task-filter-toggle${filtersOpen || activeFilterCount > 0 ? " is-active" : ""}`}
            aria-expanded={filtersOpen} aria-controls="task-filters-bar"
            aria-label={activeFilterCount > 0 ? `Filter Tasks (${activeFilterCount} active)` : "Filter Tasks"}
            title="Filter Tasks" onClick={() => setFiltersOpen((open) => !open)}>
            <Icon name="filter" size={14} />
            <span>Filter</span>
            {activeFilterCount > 0 && <span className="task-filter-count">{activeFilterCount}</span>}
          </button>
        )}
        <button type="button" className="primary" onClick={() => onCreateTask?.(project.id)}>+ New Task</button>
        <ProjectMenu project={project} hostLabel={hostLabel} onEditDescription={() => setEditingDescription(true)} onDelete={onDelete} onError={onError} />
      </div>
    </header>
    {editingDescription && (
      <ProjectDescriptionEditor key={`${hostKey}:${project.id}`} project={project} description={description}
        onStopEdit={() => setEditingDescription(false)} onRefresh={onRefresh} onError={onError} />
    )}
    <ProjectBoard hostKey={hostKey} hostLabel={hostLabel} project={{ ...project, openWakes: wakes }} tasks={project.tasks} bots={bots}
      activeTaskId={activeTaskId} groupBy={groupBy} filtersOpen={filtersOpen} onFiltersOpenChange={setFiltersOpen} onFilterStateChange={setActiveFilterCount}
      onTask={onTask} onCreateTask={onCreateTask}
      onRefresh={onRefresh} onError={onError} />
    <ProjectWakes project={project.id} projectBots={project.bots} wakes={wakes} bots={bots}
      onWakeTerminal={onWakeTerminal} onRefresh={onRefresh} onError={onError} />
  </section>;
}
