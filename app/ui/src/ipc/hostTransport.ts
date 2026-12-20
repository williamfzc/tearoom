/**
 * Host-bound workspace commands in the Outside IPC layer.
 * Keeps operations attached to the selected deployment throughout a workflow.
 */
import type { CommandArgs, CommandResult } from "./commands";
import type { HostKey } from "./hosts";
import type { PanelTarget } from "./types";
type Args<K extends keyof CommandArgs> = CommandArgs[K];

type HostCall = <K extends keyof CommandArgs>(
  hostKey: HostKey, command: K,
  ...args: CommandArgs[K] extends undefined ? [] : [args: CommandArgs[K]]
) => Promise<CommandResult[K]>;

export function hostTransport(hostKey: HostKey, callOnHost: HostCall) {
  return {
    snapshot: () => callOnHost(hostKey, "workspace_snapshot"),
    agents: () => callOnHost(hostKey, "available_agents"),
    agentProbe: (args: Args<"agent_probe">) => callOnHost(hostKey, "agent_probe", args),
    hcTemplateSave: (args: Args<"hc_template_save">) => callOnHost(hostKey, "hc_template_save", args),
    botRead: (args: Args<"bot_file_read">) => callOnHost(hostKey, "bot_file_read", args),
    botUpdate: (args: Args<"bot_update">) => callOnHost(hostKey, "bot_update", args),
    botDelete: (args: Args<"bot_delete">) => callOnHost(hostKey, "bot_delete", args),
    wakeCreate: (args: Args<"wake_create">) => callOnHost(hostKey, "wake_create", args),
    wakePause: (args: Args<"wake_pause">) => callOnHost(hostKey, "wake_pause", args),
    wakeResume: (args: Args<"wake_resume">) => callOnHost(hostKey, "wake_resume", args),
    wakeTrigger: (args: Args<"wake_trigger">) => callOnHost(hostKey, "wake_trigger", args),
    wakeCancel: (args: Args<"wake_cancel">) => callOnHost(hostKey, "wake_cancel", args),
    botCreate: (args: Args<"bot_create">) => callOnHost(hostKey, "bot_create", args),
    projectCreate: (args: Args<"project_create">) => callOnHost(hostKey, "project_create", args),
    projectDelete: (args: Args<"project_delete">) => callOnHost(hostKey, "project_delete", args),
    projectNewSession: (args: Args<"project_new_session">) => callOnHost(hostKey, "project_new_session", args),
    projectCompact: (args: Args<"project_compact">) => callOnHost(hostKey, "project_compact", args),
    projectDetail: (args: Args<"project_detail">) => callOnHost(hostKey, "project_detail", args),
    projectRecords: (args: Args<"project_records">) => callOnHost(hostKey, "project_records", args),
    taskCreate: (args: Args<"task_create">) => callOnHost(hostKey, "task_create", args),
    taskDelete: (args: Args<"task_delete">) => callOnHost(hostKey, "task_delete", args),
    taskDetail: (args: Args<"task_detail">) => callOnHost(hostKey, "task_detail", args),
    taskRecords: (args: Args<"task_records">) => callOnHost(hostKey, "task_records", args),
    workerList: (args: Args<"worker_list">) => callOnHost(hostKey, "worker_list", args),
    workerStop: (args: Args<"worker_stop">) => callOnHost(hostKey, "worker_stop", args),
    panelInfo: (args: PanelTarget & { includeContext?: boolean }) => callOnHost(hostKey, "panel_info", args),
  };
}
