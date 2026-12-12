//! Thin Tauri IPC adapter for Task reads and lifecycle operations.
use serde_json::Value;
use tearoom_server::workspace::task_commands as ws;

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn task_create(
    project: String,
    title: String,
    description: Option<String>,
    workspace: Option<String>,
    tags: Option<Vec<String>>,
    assign_bots: Option<Vec<String>>,
    handoff: Option<bool>,
) -> Result<Value, String> {
    ws::task_create(
        project,
        title,
        description,
        workspace,
        tags,
        assign_bots,
        handoff,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn task_update(
    task: String,
    title: Option<String>,
    description: Option<String>,
    workspace: Option<String>,
    add_tags: Option<Vec<String>>,
    remove_tags: Option<Vec<String>>,
    assign_bots: Option<Vec<String>>,
    unassign_bots: Option<Vec<String>>,
    handoff: Option<bool>,
) -> Result<Value, String> {
    ws::task_update(
        task,
        title,
        description,
        workspace,
        add_tags,
        remove_tags,
        assign_bots,
        unassign_bots,
        handoff,
    )
    .await
}

#[tauri::command]
pub async fn task_status(
    task: String,
    set: String,
    text: String,
    idempotency_key: Option<String>,
) -> Result<Value, String> {
    ws::task_status(task, set, text, idempotency_key).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn task_note(
    task: String,
    text: String,
    to: Option<Vec<String>>,
    ask_options: Option<Vec<String>>,
    reply_to: Option<u64>,
    quiet: Option<bool>,
    ask_action: Option<String>,
    idempotency_key: Option<String>,
    attachments: Option<Vec<Value>>,
    follow_up: Option<bool>,
) -> Result<Value, String> {
    ws::task_note(
        task,
        text,
        to,
        ask_options,
        reply_to,
        quiet,
        ask_action,
        idempotency_key,
        attachments,
        follow_up,
    )
    .await
}

#[tauri::command]
pub async fn task_delete(task: String, confirm: bool) -> Result<Value, String> {
    ws::task_delete(task, confirm).await
}

#[tauri::command]
pub async fn task_bot_restart(
    task: String,
    bot: String,
    confirm: Option<bool>,
    new_session: Option<bool>,
) -> Result<Value, String> {
    ws::task_bot_restart(task, bot, confirm, new_session).await
}

#[tauri::command]
pub async fn task_bot_new_session(
    task: String,
    bot: String,
    confirm: Option<bool>,
) -> Result<Value, String> {
    ws::task_bot_new_session(task, bot, confirm).await
}

#[tauri::command]
pub fn task_detail(task: String) -> Result<Value, String> {
    ws::task_detail(task)
}

#[tauri::command]
pub fn task_records(
    task: String,
    after: Option<u64>,
    tail: Option<usize>,
) -> Result<Value, String> {
    ws::task_records(task, after, tail)
}
