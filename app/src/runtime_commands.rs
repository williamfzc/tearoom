//! Thin Tauri IPC adapter for runtime status and recovery commands.
use serde_json::Value;
use tearoom_server::workspace::runtime_commands as ws;

#[tauri::command]
pub async fn runtime_status() -> Result<Value, String> {
    ws::runtime_status().await
}

#[tauri::command]
pub async fn service_restart() -> Result<Value, String> {
    ws::service_restart().await
}

#[tauri::command]
pub async fn hc_restart(confirm: Option<bool>) -> Result<Value, String> {
    ws::hc_restart(confirm).await
}

#[tauri::command]
pub async fn runtime_cleanup_orphan(address: String) -> Result<Value, String> {
    ws::runtime_cleanup_orphan(address).await
}

#[tauri::command]
pub async fn runtime_cleanup_finished() -> Result<Value, String> {
    ws::runtime_cleanup_finished().await
}
