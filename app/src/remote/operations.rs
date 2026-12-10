//! Typed remote workspace operations.
//! Only the small owner-facing read/write surface belongs here; the desktop
//! commands and Store remain the canonical policy boundaries.
use serde::Deserialize;
use serde_json::{json, Map, Value};
use tearoom::collab::{project_open_asks, task_open_asks};
use tearoom::core::Record;
use tearoom::store::Store;
use tearoom_server::workspace::{dashboard::cached_store, project_commands, task_commands};

const RECORD_TAIL: usize = 200;
const MAX_KEY_BYTES: usize = 128;
const MAX_TEXT_CHARS: usize = 16_384;
const MAX_OPTION_CHARS: usize = 512;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Message {
    pub project: String,
    pub text: String,
    pub to: Option<Vec<String>>,
    pub reply_to: Option<u64>,
    pub key: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Note {
    pub task: String,
    pub text: String,
    pub to: Option<Vec<String>>,
    pub reply_to: Option<u64>,
    pub key: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Status {
    pub task: String,
    pub set: String,
    pub text: String,
    pub key: String,
}

pub(super) async fn workspace() -> Result<Value, String> {
    read_blocking(workspace_value).await
}

pub(super) async fn project(id: String) -> Result<Value, String> {
    read_blocking(move || project_value(&id)).await
}

pub(super) async fn task(id: String) -> Result<Value, String> {
    read_blocking(move || task_value(&id)).await
}

pub(super) async fn message(input: Message) -> Result<Value, String> {
    let key = checked_key(&input.key)?;
    let quiet = input.to.as_ref().is_none_or(Vec::is_empty);
    let result = project_commands::project_send(
        input.project,
        Some(input.text),
        input.to,
        Some(quiet),
        input.reply_to,
        None,
        Some(key),
        None,
        None,
        None,
    )
    .await;
    record_result(result)
}

pub(super) async fn note(input: Note) -> Result<Value, String> {
    let key = checked_key(&input.key)?;
    let result = task_commands::task_note(
        input.task,
        input.text,
        input.to,
        None,
        input.reply_to,
        None,
        Some(key),
        None,
        None,
    )
    .await;
    record_result(result)
}

pub(super) async fn status(input: Status) -> Result<Value, String> {
    let key = checked_key(&input.key)?;
    task_commands::task_status(input.task, input.set, input.text, Some(key))
        .await
        .map_err(remote_error)
        .map(|_| json!({}))
}

async fn read_blocking<F>(work: F) -> Result<Value, String>
where
    F: FnOnce() -> anyhow::Result<Value> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| "Could not read the workspace.")?
        .map_err(|error| hide_local_paths(format!("{error:#}"), "Could not read the workspace."))
}

fn workspace_value() -> anyhow::Result<Value> {
    let root = Store::workspace_root()?;
    if !root.join("tearoom.sqlite").is_file() {
        Store::reject_retired(&root)?;
        return Ok(json!({"projects": [], "bots": []}));
    }
    let store = cached_store(&root)?;
    let tasks = store.list_tasks(None, None)?;
    let projects = store
        .list_projects(None)?
        .into_iter()
        .map(|project| {
            let project_tasks = tasks
                .iter()
                .filter(|task| task.project_id == project.id)
                .map(|task| {
                    json!({
                        "id": task.id,
                        "title": task.title,
                        "number": task.number,
                        "status": task.status.as_str(),
                    })
                })
                .collect::<Vec<_>>();
            json!({"id": project.id, "title": project.title, "tasks": project_tasks})
        })
        .collect::<Vec<_>>();
    let bots = store
        .list_bots()?
        .into_iter()
        .map(|bot| {
            Ok(json!({
                "id": bot.id,
                "name": bot.name,
                "directProjectId": store.bot_direct_project(&bot.id)?,
            }))
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    Ok(json!({"projects": projects, "bots": bots}))
}

fn project_value(reference: &str) -> anyhow::Result<Value> {
    let store = open_store()?;
    let project = store.resolve_project(reference)?;
    let all = store.read_project(&project.id, 0, None)?;
    let records = tail(&all);
    let bots = project
        .bots
        .iter()
        .map(|id| {
            store
                .resolve_bot(id)
                .map(|bot| json!({"id": bot.id, "name": bot.name}))
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    Ok(json!({
        "id": project.id,
        "title": project.title,
        "bots": bots,
        "records": records.iter().map(record_value).collect::<Vec<_>>(),
        "asks": project_open_asks(&all).iter().map(ask_value).collect::<Vec<_>>(),
    }))
}

fn task_value(reference: &str) -> anyhow::Result<Value> {
    let store = open_store()?;
    let task = store.resolve_task(reference)?;
    let all = store.read_task(&task.id, 0, None)?;
    let records = tail(&all);
    Ok(json!({
        "id": task.id,
        "title": task.title,
        "description": task.description,
        "status": task.status.as_str(),
        "records": records.iter().map(record_value).collect::<Vec<_>>(),
        "asks": task_open_asks(&all).iter().map(ask_value).collect::<Vec<_>>(),
    }))
}

fn record_value(record: &Record) -> Value {
    let value = serde_json::from_str::<Value>(record.content.get()).unwrap_or(Value::Null);
    let mut out = Map::new();
    out.insert("seq".into(), json!(record.seq));
    out.insert("author".into(), json!(record.author));
    out.insert("text".into(), json!(text_value(&value)));
    if let Some(reply) = value.get("reply_to").and_then(Value::as_u64) {
        if reply > 0 {
            out.insert("replyTo".into(), json!(reply));
        }
    }
    if let Some(options) = option_values(value.get("ask").and_then(|ask| ask.get("options"))) {
        out.insert("askOptions".into(), json!(options));
    }
    Value::Object(out)
}

fn ask_value(ask: &Value) -> Value {
    json!({
        "seq": ask.get("seq").and_then(Value::as_u64).unwrap_or(0),
        "author": ask.get("author").and_then(Value::as_str).unwrap_or(""),
        "text": text_value(ask.get("text").unwrap_or(&Value::Null)),
        "options": option_values(ask.get("options")).unwrap_or_default(),
    })
}

fn text_value(value: &Value) -> String {
    let text = value
        .as_str()
        .or_else(|| value.get("text").and_then(Value::as_str))
        .unwrap_or("");
    text.chars().take(MAX_TEXT_CHARS).collect()
}

fn option_values(value: Option<&Value>) -> Option<Vec<String>> {
    let values = value?.as_array()?;
    Some(
        values
            .iter()
            .filter_map(Value::as_str)
            .map(|text| text.chars().take(MAX_OPTION_CHARS).collect())
            .collect(),
    )
}

fn tail(records: &[Record]) -> &[Record] {
    let start = records.len().saturating_sub(RECORD_TAIL);
    &records[start..]
}

fn checked_key(raw: &str) -> Result<String, String> {
    let key = raw.trim();
    if key.is_empty() {
        return Err("key is required".into());
    }
    if key.len() > MAX_KEY_BYTES || key.chars().any(char::is_control) {
        return Err(format!(
            "key must be 1..={MAX_KEY_BYTES} bytes without control characters"
        ));
    }
    Ok(key.to_owned())
}

fn remote_error(error: String) -> String {
    hide_local_paths(error, "The desktop could not save this change.")
}

// The CLI reports this failure after committing the Record and its delivery intent.
fn record_result(result: Result<Value, String>) -> Result<Value, String> {
    match result {
        Ok(_) => Ok(json!({})),
        Err(error)
            if error
                .strip_prefix("Record e")
                .and_then(|tail| tail.split_once(" is saved but the local service did not start:"))
                .is_some_and(|(seq, _)| seq.parse::<u64>().is_ok()) =>
        {
            Ok(json!({"warning": "Saved. The desktop could not start delivery to the Bot."}))
        }
        Err(error) => Err(remote_error(error)),
    }
}

fn hide_local_paths(error: String, fallback: &str) -> String {
    if error.contains('/') || error.contains('\\') {
        fallback.into()
    } else {
        error
    }
}

fn open_store() -> anyhow::Result<Store> {
    let root = Store::workspace_root()?;
    cached_store(&root)
}
