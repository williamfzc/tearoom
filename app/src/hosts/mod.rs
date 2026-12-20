//! Desktop multi-host connection manager: local IPC + paired remote Tearoom servers.
//! Owns host persistence, workspace_id continuity verification, RPC proxy, and WS terminal bridge.
pub mod client;
pub mod store;
pub mod terminal;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_continuity;

use client::HostRuntime;
use serde_json::{json, Value};
use std::sync::Arc;
use store::{list_hosts, HostHealth, HostSummary};
use tauri::{ipc::Channel, State};
use tearoom::store::Store;
use tearoom::workspace::terminal_target::WakeTarget;
use terminal::RemoteTerminalState;

fn root_dir() -> Result<std::path::PathBuf, String> {
    Store::workspace_root().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn host_list() -> Result<Vec<HostSummary>, String> {
    let root = root_dir()?;
    let hosts = list_hosts(&root).map_err(|e| e.to_string())?;
    Ok(hosts.iter().map(HostSummary::from).collect())
}

#[tauri::command]
pub async fn host_pair(
    runtime: State<'_, Arc<HostRuntime>>,
    invite: String,
    label: Option<String>,
) -> Result<HostSummary, String> {
    let root = root_dir()?;
    runtime
        .pair(&root, &invite, label.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn host_check(
    runtime: State<'_, Arc<HostRuntime>>,
    workspace_id: String,
) -> Result<HostHealth, String> {
    let root = root_dir()?;
    runtime
        .check(&root, &workspace_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn host_remove(
    runtime: State<'_, Arc<HostRuntime>>,
    workspace_id: String,
) -> Result<(), String> {
    let root = root_dir()?;
    runtime
        .remove(&root, &workspace_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn host_rpc(
    runtime: State<'_, Arc<HostRuntime>>,
    workspace_id: String,
    command: String,
    args: Option<Value>,
) -> Result<Value, String> {
    let root = root_dir()?;
    runtime
        .rpc(
            &root,
            &workspace_id,
            &command,
            args.unwrap_or_else(|| json!({})),
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn host_attach_panel(
    runtime: State<'_, Arc<HostRuntime>>,
    terminals: State<'_, Arc<RemoteTerminalState>>,
    workspace_id: String,
    project: Option<String>,
    task: Option<String>,
    bot: Option<String>,
    worker: Option<String>,
    wake: Option<WakeTarget>,
    cols: u16,
    rows: u16,
    on: Channel<Value>,
) -> Result<Value, String> {
    let root = root_dir()?;
    let wake_json = wake.map(|w| json!({ "seq": w.seq, "occurrence": w.occurrence }));
    let attach_frame = json!({
        "t": "attach",
        "project": project,
        "task": task,
        "bot": bot,
        "worker": worker,
        "wake": wake_json,
        "cols": cols,
        "rows": rows,
    });
    terminals
        .inner()
        .attach(&root, runtime.inner(), &workspace_id, attach_frame, on)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn host_terminal_write(
    terminals: State<'_, Arc<RemoteTerminalState>>,
    session: u32,
    data: String,
) -> Result<(), String> {
    terminals.write(session, &data).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn host_terminal_resize(
    terminals: State<'_, Arc<RemoteTerminalState>>,
    session: u32,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    terminals.resize(session, cols, rows);
    Ok(())
}

#[tauri::command]
pub fn host_detach_panel(
    terminals: State<'_, Arc<RemoteTerminalState>>,
    session: u32,
) -> Result<(), String> {
    terminals.detach(session);
    Ok(())
}
