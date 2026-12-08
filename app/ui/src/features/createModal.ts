// Creation forms for the desktop Outside layer.
// Selects the existing Bot, Project, and Task forms and returns their results.
import { renderBotOnboarding } from "../../onboarding.js";
import { renderProjectComposer } from "../../project-composer.js";
import { renderTaskComposer } from "../../task-composer.js";
import type { BotSummary, TaskSummary, WorkspaceSnapshot } from "../ipc/types";

export type CreateKind = "project" | "bot" | "task";

interface CreateActions {
  onCancel: () => void;
  onBot: (created: Pick<BotSummary, "id">) => Promise<void>;
  onProject: (id: string) => Promise<void> | undefined;
  onTask: (owner: string, created: Pick<TaskSummary, "id">) => Promise<void>;
}

export function renderCreateModal(
  host: HTMLElement,
  kind: CreateKind,
  snapshot: WorkspaceSnapshot,
  projectId: string | undefined,
  actions: CreateActions,
): void {
  const { onCancel, onBot, onProject, onTask } = actions;
  if (kind === "bot") {
    void renderBotOnboarding(host, { onCancel, onCreated: onBot });
  } else if (kind === "project") {
    renderProjectComposer(host, snapshot, { onCancel, onCreated: onProject });
  } else {
    renderTaskComposer(host, snapshot.projects, {
      bots: snapshot.bots, projectId, onCancel, onCreated: onTask,
    });
  }
}
