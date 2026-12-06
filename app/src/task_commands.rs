//! Desktop Task IPC: indexed reads and CLI-backed lifecycle operations.
use crate::cli_runner::{cli_json, push_opt};
use crate::dashboard::cached_store;
use anyhow::Result;
use serde_json::{json, Value};
use tearoom::collab::needs::task_reasons;
use tearoom::store::Store;

#[tauri::command]
pub async fn task_create(
    project: String,
    title: String,
    description: Option<String>,
    tags: Option<Vec<String>>,
) -> Result<Value, String> {
    let mut args = vec![
        "task".into(),
        "create".into(),
        "--project".into(),
        project,
        "--title".into(),
        title,
    ];
    if let Some(description) = description {
        args.extend(["--description".into(), description]);
    }
    if let Some(tags) = tags {
        for tag in tags {
            args.extend(["--tag".into(), tag]);
        }
    }
    cli_json(args).await
}

#[tauri::command]
pub async fn task_update(
    task: String,
    title: Option<String>,
    description: Option<String>,
    add_tags: Option<Vec<String>>,
    remove_tags: Option<Vec<String>>,
) -> Result<Value, String> {
    let mut args = vec!["task".into(), "update".into(), "--task".into(), task];
    push_opt(&mut args, "--title", title);
    if let Some(description) = description {
        args.extend(["--description".into(), description]);
    }
    push_many(&mut args, "--add-tag", add_tags);
    push_many(&mut args, "--remove-tag", remove_tags);
    cli_json(args).await
}

#[tauri::command]
pub async fn task_status(
    task: String,
    set: String,
    text: String,
    idempotency_key: Option<String>,
) -> Result<Value, String> {
    let mut args = vec![
        "task".into(),
        "status".into(),
        "--task".into(),
        task,
        "--set".into(),
        set,
        "--text".into(),
        text,
    ];
    push_opt(&mut args, "--idempotency-key", idempotency_key);
    cli_json(args).await
}

#[tauri::command]
pub async fn task_note(
    task: String,
    text: String,
    reply_to: Option<u64>,
    idempotency_key: Option<String>,
) -> Result<Value, String> {
    let mut args = vec![
        "task".into(),
        "note".into(),
        "--task".into(),
        task,
        "--text".into(),
        text,
    ];
    if let Some(seq) = reply_to {
        args.extend(["--reply-to".into(), seq.to_string()]);
    }
    push_opt(&mut args, "--idempotency-key", idempotency_key);
    cli_json(args).await
}

#[tauri::command]
pub async fn task_delete(task: String, confirm: bool) -> Result<Value, String> {
    if !confirm {
        return Err("confirmation is required to delete a Task".into());
    }
    cli_json(vec![
        "task".into(),
        "delete".into(),
        "--task".into(),
        task,
        "--confirm".into(),
    ])
    .await
}

#[tauri::command]
pub fn task_detail(task: String) -> Result<Value, String> {
    detail(&task).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub fn task_records(
    task: String,
    after: Option<u64>,
    tail: Option<usize>,
) -> Result<Value, String> {
    let store = cached_store(&Store::workspace_root().map_err(|e| format!("{e:#}"))?)
        .map_err(|e| format!("{e:#}"))?;
    let records = store
        .read_task(&task, after.unwrap_or(0), tail)
        .map_err(|e| format!("{e:#}"))?;
    Ok(json!({"records": records}))
}

fn detail(reference: &str) -> Result<Value> {
    let store = cached_store(&Store::workspace_root()?)?;
    let task = store.resolve_task(reference)?;
    let workers = store.list_workers(Some(&task.id))?;
    let states = crate::blocked_panels::panel_states();
    let asks =
        tearoom::collab::project_open_asks(&store.read_project(&task.project_id, 0, None)?);
    let mut out = serde_json::to_value(&task)?;
    out["filesDir"] = json!(store.task_files_dir(&task.id));
    out["files"] = json!(crate::scoped_files::task_preview_files(&store, &task.id));
    out["joinRecipe"] = json!(tearoom::collab::task_join_recipe(
        store.root(),
        task.number,
        &task.id
    ));
    out["needsYou"] = json!(task_reasons(&asks, &workers, |panel| states
        .get(panel)
        .map(String::as_str)));
    Ok(out)
}

fn push_many(args: &mut Vec<String>, flag: &str, values: Option<Vec<String>>) {
    if let Some(values) = values {
        for v in values {
            args.extend([flag.into(), v]);
        }
    }
}
