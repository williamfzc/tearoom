//! Desktop runtime recovery IPC. Status is read-only; both restart actions
//! delegate to the same checked CLI surface as the terminal.
use crate::cli_runner::cli_json;
use serde_json::Value;

#[tauri::command]
pub async fn runtime_status() -> Result<Value, String> {
    cli_json(vec!["service".into(), "status".into()]).await
}

#[tauri::command]
pub async fn service_restart() -> Result<Value, String> {
    cli_json(vec!["service".into(), "restart".into()]).await
}

#[tauri::command]
pub async fn hc_restart(confirm: Option<bool>) -> Result<Value, String> {
    if confirm != Some(true) {
        return Err("confirmation is required to restart hc and close terminals".into());
    }
    cli_json(vec![
        "service".into(),
        "restart-hc".into(),
        "--confirm".into(),
    ])
    .await
}
