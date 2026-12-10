//! Thin Tauri IPC adapter for local Agent CLI and template discovery.
use serde_json::Value;
use tearoom_server::workspace::agent_discovery as ws;

#[tauri::command]
pub async fn available_agents() -> Result<Value, String> {
    ws::available_agents().await
}

#[tauri::command]
pub async fn agent_probe(
    command: Vec<String>,
    timeout_secs: Option<u64>,
    cwd: Option<String>,
) -> Result<Value, String> {
    ws::agent_probe(command, timeout_secs, cwd).await
}

#[tauri::command]
pub async fn hc_template_save(
    name: String,
    command: String,
    description: Option<String>,
    ready_quiet: bool,
) -> Result<Value, String> {
    ws::hc_template_save(name, command, description, ready_quiet).await
}
