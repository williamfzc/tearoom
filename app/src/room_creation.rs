//! Desktop task intake into the same Store as the CLI.

use crate::dashboard;
use anyhow::Result;
use serde_json::{json, Value};
use tearoom::tasks;

/// Add an unstaffed task to the same Store as the external CLI intake.
#[tauri::command]
pub async fn create_task(
    title: String,
    note: Option<String>,
    author: Option<String>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        create_task_json(&title, note.as_deref(), author.as_deref().unwrap_or("me"))
            .map_err(|error| format!("{error:#}"))
    })
    .await
    .map_err(|error| format!("task creation failed: {error}"))?
}

fn create_task_json(title: &str, note: Option<&str>, author: &str) -> Result<Value> {
    let room = tasks::create(title, note, author)?;
    Ok(json!({ "room": dashboard::room_json(&tasks::root()?, &room.id)? }))
}
