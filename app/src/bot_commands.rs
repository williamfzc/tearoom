//! Thin Tauri IPC adapter for Bot CRUD and Bot-home file access.
use serde_json::Value;
use tearoom_server::workspace::bot_commands as ws;

#[tauri::command]
pub async fn bot_create(
    name: String,
    command: Vec<String>,
    soul: Option<String>,
) -> Result<Value, String> {
    ws::bot_create(name, command, soul).await
}

#[tauri::command]
pub async fn bot_update(
    bot: String,
    name: Option<String>,
    command: Option<Vec<String>>,
    soul: Option<String>,
) -> Result<Value, String> {
    ws::bot_update(bot, name, command, soul).await
}

#[tauri::command]
pub async fn bot_delete(bot: String, confirm: Option<bool>) -> Result<Value, String> {
    ws::bot_delete(bot, confirm).await
}

#[tauri::command]
pub fn bot_files_list(bot: String) -> Result<Value, String> {
    ws::bot_files_list(bot)
}

#[tauri::command]
pub fn bot_file_read(bot: String, path: String) -> Result<Value, String> {
    ws::bot_file_read(bot, path)
}

#[tauri::command]
pub fn bot_file_write(bot: String, path: String, content: String) -> Result<Value, String> {
    ws::bot_file_write(bot, path, content)
}
