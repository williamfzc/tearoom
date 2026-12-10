//! Thin Tauri IPC adapter for Wake commands.
use serde_json::Value;
use tearoom_server::workspace::wake_commands as ws;

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn wake_create(
    project: String,
    text: String,
    task: Option<String>,
    to: Option<Vec<String>>,
    cron: Option<String>,
    tz: Option<String>,
    every: Option<u64>,
    in_secs: Option<u64>,
    at: Option<String>,
    until: Option<String>,
    run: Option<Vec<String>>,
    run_cwd: Option<String>,
    when: Option<String>,
    once: Option<bool>,
    timeout_secs: Option<u64>,
    worker_agent: Option<String>,
    worker_model: Option<String>,
    worker_prompt: Option<String>,
    worker_cwd: Option<String>,
    notify: Option<String>,
    idempotency_key: Option<String>,
) -> Result<Value, String> {
    ws::wake_create(
        project,
        text,
        task,
        to,
        cron,
        tz,
        every,
        in_secs,
        at,
        until,
        run,
        run_cwd,
        when,
        once,
        timeout_secs,
        worker_agent,
        worker_model,
        worker_prompt,
        worker_cwd,
        notify,
        idempotency_key,
    )
    .await
}

#[tauri::command]
pub async fn wake_show(project: String, wake_seq: u64) -> Result<Value, String> {
    ws::wake_show(project, wake_seq).await
}

#[tauri::command]
pub async fn wake_pause(project: String, wake_seq: u64) -> Result<Value, String> {
    ws::wake_pause(project, wake_seq).await
}

#[tauri::command]
pub async fn wake_resume(project: String, wake_seq: u64) -> Result<Value, String> {
    ws::wake_resume(project, wake_seq).await
}

#[tauri::command]
pub async fn wake_trigger(project: String, wake_seq: u64) -> Result<Value, String> {
    ws::wake_trigger(project, wake_seq).await
}

#[tauri::command]
pub async fn wake_cancel(
    project: String,
    wake_seq: u64,
    reason: Option<String>,
    idempotency_key: Option<String>,
) -> Result<Value, String> {
    ws::wake_cancel(project, wake_seq, reason, idempotency_key).await
}
