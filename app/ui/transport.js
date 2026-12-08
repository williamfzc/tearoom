// Format-6 IPC boundary. Writes remain CLI-backed in the app layer.
const invoke = (cmd, args = {}) => {
  const internals = window.__TAURI_INTERNALS__;
  if (!internals?.invoke) {
    throw new Error("Tearoom Tauri IPC runtime is unavailable");
  }
  return internals.invoke(cmd, args);
};

export function createChannel(onMessage) {
  const TauriChannel = window.__TAURI__?.core?.Channel;
  if (typeof TauriChannel === "function") {
    const channel = new TauriChannel();
    channel.onmessage = (msg) => onMessage?.(msg);
    return channel;
  }
  const internals = window.__TAURI_INTERNALS__;
  if (internals?.transformCallback) {
    const id = internals.transformCallback((raw) => {
      if (raw && typeof raw === "object" && "end" in raw) return;
      const msg = raw && typeof raw === "object" && "message" in raw ? raw.message : raw;
      if (msg !== undefined) onMessage?.(msg);
    });
    return `__CHANNEL__:${id}`;
  }
  return { onmessage: onMessage };
}

export const transport = {
  snapshot: () => invoke("workspace_snapshot"),
  agents: () => invoke("available_agents"),
  agentProbe: (args) => invoke("agent_probe", args),
  hcTemplateSave: (args) => invoke("hc_template_save", args),
  botCreate: (args) => invoke("bot_create", args),
  botUpdate: (args) => invoke("bot_update", args),
  botDelete: (args) => invoke("bot_delete", args),
  botFiles: (args) => invoke("bot_files_list", args),
  botRead: (args) => invoke("bot_file_read", args),
  botWrite: (args) => invoke("bot_file_write", args),
  projectCreate: (args) => invoke("project_create", args),
  projectUpdate: (args) => invoke("project_update", args),
  projectDelete: (args) => invoke("project_delete", args),
  projectRestart: (args) => invoke("project_restart", args),
  projectNewSession: (args) => invoke("project_new_session", args),
  projectDetail: (args) => invoke("project_detail", args),
  projectRecords: (args) => invoke("project_records", args),
  projectSend: (args) => invoke("project_send", args),
  taskCreate: (args) => invoke("task_create", args),
  taskUpdate: (args) => invoke("task_update", args),
  taskStatus: (args) => invoke("task_status", args),
  taskNote: (args) => invoke("task_note", args),
  taskDelete: (args) => invoke("task_delete", args),
  taskDetail: (args) => invoke("task_detail", args),
  taskRecords: (args) => invoke("task_records", args),
  workerList: (args) => invoke("worker_list", args),
  workerSpawn: (args) => invoke("worker_spawn", args),
  workerPolicyUpdate: (args) => invoke("worker_policy_update", args),
  workerStop: (args) => invoke("worker_stop", args),
  projectFilesOpen: (args) => invoke("project_files_open", args),
  taskFilesOpen: (args) => invoke("task_files_open", args),
  projectAttachmentUpload: (args) => invoke("project_attachment_upload", args),
  taskAttachmentUpload: (args) => invoke("task_attachment_upload", args),
  projectFilePreview: (args) => invoke("project_file_preview", args),
  taskPreview: (args) => invoke("task_file_preview", args),
  panelInfo: (args) => invoke("panel_info", args),
  attachPanel: (args) => invoke("attach_panel", args),
  terminalWrite: (args) => invoke("terminal_write", args),
  terminalResize: (args) => invoke("terminal_resize", args),
  detachPanel: (args) => invoke("detach_panel", args),
  resetKnock: (args) => invoke("reset_knock", args),
  runtimeStatus: () => invoke("runtime_status"),
  serviceRestart: () => invoke("service_restart"),
  hcRestart: (args) => invoke("hc_restart", args),
  wakePause: (args) => invoke("wake_pause", args),
  wakeResume: (args) => invoke("wake_resume", args),
  wakeTrigger: (args) => invoke("wake_trigger", args),
  wakeCancel: (args) => invoke("wake_cancel", args),
};

export const idempotency = (prefix) => `${prefix}-${Date.now()}-${Math.random().toString(16).slice(2)}`;
