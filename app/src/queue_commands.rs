//! Thin Tauri IPC adapter for staged queue mutations.
use serde_json::Value;
use tearoom_server::workspace::queue_commands as ws;

#[tauri::command]
pub async fn queue_enqueue(
    scope_type: String,
    scope_id: String,
    text: String,
    to: Option<Vec<String>>,
    reply_to: Option<u64>,
    attachments: Option<Vec<Value>>,
) -> Result<Value, String> {
    ws::queue_enqueue(scope_type, scope_id, text, to, reply_to, attachments).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn queue_update(
    scope_type: String,
    id: String,
    text: Option<String>,
    to: Option<Vec<String>>,
    reply_to: Option<u64>,
    clear_reply_to: Option<bool>,
    attachments: Option<Vec<Value>>,
    clear_attachments: Option<bool>,
) -> Result<Value, String> {
    ws::queue_update(
        scope_type,
        id,
        text,
        to,
        reply_to,
        clear_reply_to,
        attachments,
        clear_attachments,
    )
    .await
}

#[tauri::command]
pub async fn queue_cancel(scope_type: String, id: String) -> Result<Value, String> {
    ws::queue_cancel(scope_type, id).await
}

#[tauri::command]
pub async fn queue_send_now(scope_type: String, id: String) -> Result<Value, String> {
    ws::queue_send_now(scope_type, id).await
}

#[tauri::command]
pub async fn queue_resume(
    scope_type: String,
    scope_id: String,
    bot: Option<String>,
) -> Result<Value, String> {
    ws::queue_resume(scope_type, scope_id, bot).await
}
