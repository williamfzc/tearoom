//! Thin Tauri IPC adapter for Project reads and mutations.
use serde_json::Value;
use tearoom::workspace::project_commands as ws;

#[tauri::command]
pub async fn project_create(
    title: String,
    description: Option<String>,
    bots: Option<Vec<String>>,
) -> Result<Value, String> {
    ws::project_create(title, description, bots).await
}

#[tauri::command]
pub async fn project_update(
    project: String,
    title: Option<String>,
    description: Option<String>,
    add_bots: Option<Vec<String>>,
    remove_bots: Option<Vec<String>>,
) -> Result<Value, String> {
    ws::project_update(project, title, description, add_bots, remove_bots).await
}

#[tauri::command]
pub async fn project_delete(project: String, confirm: bool) -> Result<Value, String> {
    ws::project_delete(project, confirm).await
}

#[tauri::command]
pub async fn project_restart(
    project: String,
    bot: String,
    confirm: Option<bool>,
    new_session: Option<bool>,
    stop: Option<bool>,
) -> Result<Value, String> {
    ws::project_restart(project, bot, confirm, new_session, stop).await
}

#[tauri::command]
pub async fn project_new_session(
    project: String,
    bot: String,
    confirm: Option<bool>,
) -> Result<Value, String> {
    ws::project_new_session(project, bot, confirm).await
}

#[tauri::command]
pub async fn project_compact(
    project: String,
    bot: String,
    text: Option<String>,
) -> Result<Value, String> {
    ws::project_compact(project, bot, text).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn project_send(
    project: String,
    text: Option<String>,
    to: Option<Vec<String>>,
    quiet: Option<bool>,
    reply_to: Option<u64>,
    cancel: Option<bool>,
    idempotency_key: Option<String>,
    json: Option<String>,
    attachments: Option<Vec<Value>>,
    follow_up: Option<bool>,
) -> Result<Value, String> {
    ws::project_send(
        project,
        text,
        to,
        quiet,
        reply_to,
        cancel,
        idempotency_key,
        json,
        attachments,
        follow_up,
    )
    .await
}

#[tauri::command]
pub fn project_detail(project: String) -> Result<Value, String> {
    ws::project_detail(project)
}

#[tauri::command]
pub fn project_records(
    project: String,
    after: Option<u64>,
    tail: Option<usize>,
) -> Result<Value, String> {
    ws::project_records(project, after, tail)
}

#[tauri::command]
pub async fn reset_knock(project: String, bot: String) -> Result<Value, String> {
    ws::reset_knock(project, bot).await
}
