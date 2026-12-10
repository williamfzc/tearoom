//! Thin Tauri IPC adapter for workspace snapshot reads.
use serde_json::Value;
use tearoom_server::workspace::dashboard as ws;

#[tauri::command]
pub async fn workspace_snapshot() -> Result<Value, String> {
    ws::workspace_snapshot().await
}

#[tauri::command]
pub async fn theme_update(
    appearance: Option<String>,
    theme: Option<String>,
) -> Result<Value, String> {
    ws::theme_update(appearance, theme).await
}
