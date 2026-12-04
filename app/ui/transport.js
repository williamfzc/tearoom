// Tauri IPC transport for Format-5 single-workspace desktop commands.
const invoke = (cmd, args = {}) => {
  const internals = window.__TAURI_INTERNALS__;
  if (!internals?.invoke) {
    throw new Error("Tearoom Tauri IPC runtime is unavailable");
  }
  return internals.invoke(cmd, args);
};

export function createChannel(onMessage) {
  const internals = window.__TAURI_INTERNALS__;
  if (internals?.transformCallback) {
    const id = internals.transformCallback((msg) => onMessage?.(msg));
    return `__CHANNEL__:${id}`;
  }
  return { onmessage: onMessage };
}

export const transport = {
  workspaceSnapshot: () => invoke("workspace_snapshot"),
  availableAgents: () => invoke("available_agents"),
  botCreate: (args) => invoke("bot_create", args),
  botUpdate: (args) => invoke("bot_update", args),
  botDelete: (args) => invoke("bot_delete", args),
  botDirectRoom: (args) => invoke("bot_direct_room", args),
  botFilesList: (args) => invoke("bot_files_list", args),
  botFileRead: (args) => invoke("bot_file_read", args),
  botFileWrite: (args) => invoke("bot_file_write", args),
  roomCreate: (args) => invoke("room_create", args),
  roomUpdate: (args) => invoke("room_update", args),
  roomDelete: (args) => invoke("room_delete", args),
  roomRestart: (args) => invoke("room_restart", args),
  roomDetail: (args) => invoke("room_detail", args),
  roomRecords: (args) => invoke("room_records", args),
  sendMessage: (args) => invoke("send_message", args),
  deliveryResolve: (args) => invoke("delivery_resolve", args),
  roomFilesOpen: (args) => invoke("room_files_open", args),
  roomFilePreview: (args) => invoke("room_file_preview", args),
  panelInfo: (args) => invoke("panel_info", args),
  attachPanel: (args) => invoke("attach_panel", args),
  terminalWrite: (args) => invoke("terminal_write", args),
  terminalResize: (args) => invoke("terminal_resize", args),
  detachPanel: (args) => invoke("detach_panel", args),
};
