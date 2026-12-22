// Compact top navigation bar for narrow MCP side-pane surfaces (<= 768px).
// Houses Project/Bot switching, Needs you triage, quick Task creation, and Settings.
import * as DropdownMenu from "@radix-ui/react-dropdown-menu";
import type { BotSummary, ProjectSummary } from "../ipc/types";
import type { CombinedNeed } from "../state/hostDirectory";
import { Icon } from "./Icon";

interface McpTopbarProps {
  title: string;
  projects: ProjectSummary[];
  bots: BotSummary[];
  needs: CombinedNeed[];
  canCreateTask: boolean;
  onSelectProject: (id: string) => void;
  onSelectBot: (id: string) => void;
  onCreateProject: () => void;
  onCreateBot: () => void;
  onCreateTask: () => void;
  onOpenNeed: (need: CombinedNeed) => void;
  onRefresh: () => void;
  onOpenSettings: () => void;
}

export function McpTopbar({
  title, projects, bots, needs, canCreateTask,
  onSelectProject, onSelectBot, onCreateProject, onCreateBot, onCreateTask,
  onOpenNeed, onRefresh, onOpenSettings,
}: McpTopbarProps) {
  return (
    <header className="mcp-topbar">
      <div className="mcp-topbar-left">
        <DropdownMenu.Root>
          <DropdownMenu.Trigger asChild>
            <button type="button" className="mcp-switcher" aria-label="Switch Project or Bot">
              <span className="mcp-switcher-label">{title}</span>
              <Icon name="chevron-down" size={12} />
            </button>
          </DropdownMenu.Trigger>
          <DropdownMenu.Portal>
            <DropdownMenu.Content className="mcp-menu" align="start" sideOffset={4}>
              {projects.map((p) => (
                <DropdownMenu.Item key={p.id} className="mcp-menu-item" onSelect={() => onSelectProject(p.id)}>
                  <span>#{p.number} {p.title}</span>
                  <span className="mcp-menu-meta">{p.tasks.length}</span>
                </DropdownMenu.Item>
              ))}
              {projects.length === 0 && <div className="mcp-menu-item mcp-menu-meta">No projects yet</div>}
              <DropdownMenu.Separator className="mcp-menu-sep" />
              <DropdownMenu.Item className="mcp-menu-item" onSelect={onCreateProject}>
                <span>+ New Project</span>
              </DropdownMenu.Item>
              <DropdownMenu.Separator className="mcp-menu-sep" />
              {bots.map((b) => (
                <DropdownMenu.Item key={b.id} className="mcp-menu-item" onSelect={() => onSelectBot(b.id)}>
                  <span>@{b.name}</span>
                </DropdownMenu.Item>
              ))}
              <DropdownMenu.Item className="mcp-menu-item" onSelect={onCreateBot}>
                <span>+ New Bot</span>
              </DropdownMenu.Item>
            </DropdownMenu.Content>
          </DropdownMenu.Portal>
        </DropdownMenu.Root>
        <DropdownMenu.Root>
          <DropdownMenu.Trigger asChild>
            <button type="button" className={`mcp-needs-btn${needs.length === 0 ? " is-quiet" : ""}`} aria-label="Needs you">
              <span>{needs.length > 0 ? `Needs you (${needs.length})` : "All clear"}</span>
            </button>
          </DropdownMenu.Trigger>
          <DropdownMenu.Portal>
            <DropdownMenu.Content className="mcp-menu" align="start" sideOffset={4}>
              {needs.length === 0 ? (
                <div className="mcp-menu-item mcp-menu-meta">Nothing needs your attention</div>
              ) : needs.map((need) => (
                <DropdownMenu.Item key={need.key} className="mcp-menu-item" onSelect={() => onOpenNeed(need)}>
                  <span>{need.title}</span>
                  <span className="mcp-menu-meta">{need.reasonLabel}</span>
                </DropdownMenu.Item>
              ))}
            </DropdownMenu.Content>
          </DropdownMenu.Portal>
        </DropdownMenu.Root>
      </div>
      <div className="mcp-topbar-right">
        {canCreateTask && (
          <button type="button" className="icon-button" title="New Task" aria-label="New Task" onClick={onCreateTask}>
            <Icon name="plus" size={14} />
          </button>
        )}
        <button type="button" className="icon-button" title="Refresh" aria-label="Refresh" onClick={onRefresh}>
          <Icon name="refresh" size={14} />
        </button>
        <button type="button" className="icon-button" title="Settings" aria-label="Settings" onClick={onOpenSettings}>
          <Icon name="settings" size={14} />
        </button>
      </div>
    </header>
  );
}
