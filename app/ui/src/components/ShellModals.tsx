// Shared workspace modal host used by both desktop Shell and MCP Shell.
// Renders Bot settings, Bot schedules, and creation modals inside WorkspaceDialog.
import type { RefObject } from "react";
import type { HostKey } from "../ipc/hosts";
import type { AgentDto, BotSummary, TaskSummary, WorkspaceSnapshot } from "../ipc/types";
import type { HostDirectoryEntry } from "../state/hostDirectory";
import type { Route } from "../state/useWorkspace";
import type { ProjectRead } from "../state/workspace-reads";
import { CreateModal, type CreateKind } from "../features/createModal";
import { BotSchedulesModal } from "../features/bots/BotSchedulesModal";
import { BotSettingsModal } from "../features/bots/BotSettingsModal";
import { WorkspaceDialog } from "./WorkspaceDialog";

export type ShellModal =
  | { kind: CreateKind; projectId?: string; hostKey?: HostKey }
  | { kind: "bot-settings"; bot: BotSummary; hostKey: HostKey }
  | { kind: "bot-schedules"; bot: BotSummary; hostKey: HostKey };

interface ShellModalsProps {
  modal: ShellModal | null;
  modalFocus: RefObject<HTMLElement | null>;
  snapshot?: WorkspaceSnapshot;
  settingsSnapshot?: WorkspaceSnapshot;
  hosts: HostDirectoryEntry[];
  hostKey: HostKey;
  routeKind: Route["kind"];
  currentProjectRead: ProjectRead | null;
  agents: AgentDto[];
  onClose: () => void;
  onNavigate: (kind: Route["kind"], id: string | null, nextHostKey?: HostKey) => void;
  onSelectTask: (projectId: string, taskId: string, targetHost?: HostKey) => Promise<void>;
  onRefresh: () => Promise<void>;
  onWakeTerminal?: (project: string, seq: number, occurrence: number, hostKey: HostKey) => void;
}

export function ShellModals({
  modal, modalFocus, snapshot, settingsSnapshot, hosts, hostKey, routeKind,
  currentProjectRead, agents, onClose, onNavigate, onSelectTask, onRefresh, onWakeTerminal,
}: ShellModalsProps) {
  if (!modal) return null;
  const label = modal.kind === "bot-settings"
    ? `${modal.bot.name} Settings`
    : modal.kind === "bot-schedules"
      ? `${modal.bot.name} Schedules`
      : `New ${modal.kind}`;
  return (
    <WorkspaceDialog label={label} returnFocus={modalFocus} onClose={onClose}>
      {modal.kind === "bot-settings" ? (
        <BotSettingsModal
          bot={modal.bot}
          hostKey={modal.hostKey}
          onCancel={onClose}
          onSaved={async () => { onClose(); await onRefresh(); }}
          onDeleted={async () => { onNavigate("empty", null); await onRefresh(); }}
        />
      ) : modal.kind === "bot-schedules" ? (
        <BotSchedulesModal
          bot={modal.bot}
          hostKey={modal.hostKey}
          wakes={currentProjectRead?.id === modal.bot.directProjectId ? (currentProjectRead.detail.openWakes ?? []) : []}
          agents={agents}
          workerPolicy={settingsSnapshot?.workerPolicy}
          onCancel={onClose}
          onWakeTerminal={onWakeTerminal ? (project, seq, occurrence) => onWakeTerminal(project, seq, occurrence, modal.hostKey) : undefined}
          onChanged={onRefresh}
        />
      ) : (
        <CreateModal
          kind={modal.kind}
          snapshot={snapshot ?? settingsSnapshot}
          hosts={hosts}
          activeHostKey={hostKey}
          routeKind={routeKind}
          pinnedHostKey={modal.hostKey}
          projectId={modal.projectId}
          onCancel={onClose}
          onBot={async (created, targetHost) => { onNavigate("bot", created.id, targetHost); }}
          onProject={async (id, targetHost) => { onNavigate("project", id, targetHost); }}
          onTask={async (projectId, created: Pick<TaskSummary, "id">, targetHost) => {
            onClose();
            await onSelectTask(projectId, created.id, targetHost);
          }}
        />
      )}
    </WorkspaceDialog>
  );
}
