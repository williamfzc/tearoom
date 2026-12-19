//! Thin Tauri IPC adapter for scoped Project and Task file access.
use serde_json::Value;
use tearoom::workspace::scoped_files as ws;

#[tauri::command]
pub async fn project_attachment_upload(
    project: String,
    name: String,
    mime: String,
    data: String,
) -> Result<Value, String> {
    ws::project_attachment_upload(project, name, mime, data).await
}

#[tauri::command]
pub async fn task_attachment_upload(
    task: String,
    name: String,
    mime: String,
    data: String,
) -> Result<Value, String> {
    ws::task_attachment_upload(task, name, mime, data).await
}

#[tauri::command]
pub async fn project_file_preview(
    project: String,
    file: String,
    mime: Option<String>,
) -> Result<Value, String> {
    ws::project_file_preview(project, file, mime).await
}

#[tauri::command]
pub async fn project_files_open(project: String) -> Result<(), String> {
    ws::project_files_open(project).await
}

#[tauri::command]
pub async fn task_files_open(task: String) -> Result<(), String> {
    ws::task_files_open(task).await
}

#[tauri::command]
pub async fn task_workspace_open(task: String) -> Result<(), String> {
    ws::task_workspace_open(task).await
}

#[tauri::command]
pub async fn task_file_preview(
    task: String,
    file: String,
    mime: Option<String>,
) -> Result<Value, String> {
    ws::task_file_preview(task, file, mime).await
}

#[tauri::command]
pub async fn link_preview(url: String) -> Result<Value, String> {
    tearoom::workspace::link_preview::link_preview(url).await
}
