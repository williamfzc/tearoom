//! Thin Tauri IPC adapter for Worker lifecycle and policy commands.
use serde_json::Value;
use tearoom::store::worker_policy::WorkerPolicy;
use tearoom_server::workspace::worker_commands as ws;

#[tauri::command]
pub async fn worker_spawn(
    task: String,
    agent: Option<String>,
    command: Option<Vec<String>>,
    prompt: String,
    cwd: Option<String>,
    idempotency_key: Option<String>,
) -> Result<Value, String> {
    ws::worker_spawn(task, agent, command, prompt, cwd, idempotency_key).await
}

#[tauri::command]
pub fn worker_policy_update(policy: WorkerPolicy) -> Result<Value, String> {
    ws::worker_policy_update(policy)
}

#[tauri::command]
pub async fn worker_stop(worker: String, reason: Option<String>) -> Result<Value, String> {
    ws::worker_stop(worker, reason).await
}

#[tauri::command]
pub fn worker_list(task: Option<String>, state: Option<String>) -> Result<Value, String> {
    ws::worker_list(task, state)
}
