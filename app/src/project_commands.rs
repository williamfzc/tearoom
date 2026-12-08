//! Desktop Project IPC: Store reads and CLI-backed invariant mutations.
use crate::cli_runner::{cli_json, parse_send_values, push_opt};
use crate::dashboard::cached_store;
use anyhow::Result;
use serde_json::{json, Value};
use tearoom::collab::needs::project_reasons;
use tearoom::store::Store;

#[tauri::command]
pub async fn project_create(title: String, bots: Option<Vec<String>>) -> Result<Value, String> {
    let mut args = vec!["project".into(), "create".into(), "--title".into(), title];
    push_many(&mut args, "--bot", bots);
    cli_json(args).await
}

#[tauri::command]
pub async fn project_update(
    project: String,
    title: Option<String>,
    add_bots: Option<Vec<String>>,
    remove_bots: Option<Vec<String>>,
) -> Result<Value, String> {
    let mut args = vec![
        "project".into(),
        "update".into(),
        "--project".into(),
        project,
    ];
    push_opt(&mut args, "--title", title);
    push_many(&mut args, "--add-bot", add_bots);
    push_many(&mut args, "--remove-bot", remove_bots);
    cli_json(args).await
}

#[tauri::command]
pub async fn project_delete(project: String, confirm: bool) -> Result<Value, String> {
    if !confirm {
        return Err("confirmation is required to delete a Project".into());
    }
    cli_json(vec![
        "project".into(),
        "delete".into(),
        "--project".into(),
        project,
        "--confirm".into(),
    ])
    .await
}

#[tauri::command]
pub async fn project_restart(
    project: String,
    bot: String,
    confirm: Option<bool>,
    new_session: Option<bool>,
) -> Result<Value, String> {
    restart_project(project, bot, confirm, new_session.unwrap_or(false)).await
}

#[tauri::command]
pub async fn project_new_session(
    project: String,
    bot: String,
    confirm: Option<bool>,
) -> Result<Value, String> {
    restart_project(project, bot, confirm, true).await
}

async fn restart_project(
    project: String,
    bot: String,
    confirm: Option<bool>,
    new_session: bool,
) -> Result<Value, String> {
    let mut args = vec![
        "project".into(),
        "restart".into(),
        "--project".into(),
        project,
        "--bot".into(),
        bot,
    ];
    if confirm.unwrap_or(false) {
        args.push("--confirm".into());
    }
    if new_session {
        args.push("--new-session".into());
    }
    cli_json(args).await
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
) -> Result<Value, String> {
    let mut args = vec!["project".into(), "send".into(), "--project".into(), project];
    let attachments = attachments.unwrap_or_default();
    match (text, json) {
        (Some(text), None) => {
            args.extend(["--text".into(), text]);
            for attachment in attachments {
                args.extend([
                    "--attachment".into(),
                    serde_json::to_string(&attachment).map_err(|e| e.to_string())?,
                ]);
            }
        }
        (None, Some(payload)) => {
            let payload = if attachments.is_empty() {
                payload
            } else {
                let mut object: Value = serde_json::from_str(&payload)
                    .map_err(|e| format!("invalid json payload: {e}"))?;
                let map = object.as_object_mut().ok_or_else(|| {
                    "json payload must be an object when attachments are used".to_owned()
                })?;
                map.insert("attachments".into(), Value::Array(attachments));
                object.to_string()
            };
            args.extend(["--json".into(), payload]);
        }
        _ => return Err("provide exactly one of text or json".into()),
    }
    if let Some(to) = to.filter(|v| !v.is_empty()) {
        let parsed = parse_send_values(&to).map_err(|e| e.to_string())?;
        if !parsed.is_empty() {
            args.extend([
                "--to".into(),
                parsed
                    .iter()
                    .map(|x| format!("@{x}"))
                    .collect::<Vec<_>>()
                    .join(","),
            ]);
        }
    }
    if quiet.unwrap_or(false) {
        args.push("--quiet".into());
    }
    if let Some(seq) = reply_to {
        args.extend(["--reply-to".into(), seq.to_string()]);
    }
    if cancel.unwrap_or(false) {
        args.push("--cancel".into());
    }
    push_opt(&mut args, "--idempotency-key", idempotency_key);
    cli_json(args).await
}

#[tauri::command]
pub fn project_detail(project: String) -> Result<Value, String> {
    detail(&project).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub fn project_records(
    project: String,
    after: Option<u64>,
    tail: Option<usize>,
) -> Result<Value, String> {
    let store = cached_store(&Store::workspace_root().map_err(|e| format!("{e:#}"))?)
        .map_err(|e| format!("{e:#}"))?;
    let records = store
        .read_project(&project, after.unwrap_or(0), tail)
        .map_err(|e| format!("{e:#}"))?;
    Ok(json!({"records": records}))
}

#[tauri::command]
pub async fn reset_knock(project: String, bot: String) -> Result<Value, String> {
    cli_json(vec![
        "service".into(),
        "reset-knock".into(),
        "--project".into(),
        project,
        "--bot".into(),
        bot,
    ])
    .await
}

/// Cancel one standing Wake while preserving the CLI's validation and
/// idempotency behavior.
#[tauri::command]
pub async fn wake_pause(project: String, wake_seq: u64) -> Result<Value, String> {
    wake_control(project, wake_seq, "pause").await
}

#[tauri::command]
pub async fn wake_resume(project: String, wake_seq: u64) -> Result<Value, String> {
    wake_control(project, wake_seq, "resume").await
}

#[tauri::command]
pub async fn wake_trigger(project: String, wake_seq: u64) -> Result<Value, String> {
    wake_control(project, wake_seq, "trigger").await
}

async fn wake_control(project: String, wake_seq: u64, action: &str) -> Result<Value, String> {
    cli_json(vec![
        "wake".into(),
        action.into(),
        "--project".into(),
        project,
        "--seq".into(),
        wake_seq.to_string(),
    ])
    .await
}

#[tauri::command]
pub async fn wake_cancel(
    project: String,
    wake_seq: u64,
    reason: Option<String>,
    idempotency_key: Option<String>,
) -> Result<Value, String> {
    let mut args = vec![
        "project".into(),
        "send".into(),
        "--project".into(),
        project,
        "--text".into(),
        reason.unwrap_or_else(|| "Wake canceled".into()),
        "--reply-to".into(),
        wake_seq.to_string(),
        "--cancel".into(),
    ];
    push_opt(&mut args, "--idempotency-key", idempotency_key);
    cli_json(args).await
}

fn detail(reference: &str) -> Result<Value> {
    let store = cached_store(&Store::workspace_root()?)?;
    let project = store.resolve_project(reference)?;
    let records = store.read_project(&project.id, 0, None)?;
    let workers = store.list_workers(None)?;
    let tasks = store.list_tasks(Some(&project.id), None)?;
    let mailboxes = store.bot_mailboxes(Some(&project.id))?;
    let states = crate::blocked_panels::panel_states();
    let activities = crate::blocked_panels::panel_activities();
    let open_asks = tearoom::collab::project_open_asks(&records);
    let runs = store.list_wake_runs(Some(&project.id))?;
    let open_wakes = tearoom::collab::dispatch::open_wake_entries(&records, &runs, &project.bots);
    let bot_panels = project
        .bots
        .iter()
        .map(|bot| {
            let panel = tearoom::collab::panel_name(store.root(), &project.id, bot).ok();
            (bot.clone(), panel)
        })
        .collect::<Vec<_>>();
    let sessions = bot_panels.iter().map(|(bot, panel)| {
        let m = mailboxes.iter().find(|x| x.bot_id == *bot);
        let status = panel.as_ref().and_then(|name| states.get(name));
        let activity = panel.as_ref().and_then(|name| activities.get(name));
        json!({"bot": bot, "panel": panel, "live": status.is_some(), "status":status, "activity":activity, "unread": m.map_or(0, |x| x.unread), "attention": m.map_or("", |x| x.attention.as_str())})
    }).collect::<Vec<_>>();
    let named = bot_panels
        .iter()
        .filter_map(|(bot, panel)| panel.as_ref().map(|name| (bot.clone(), name.clone())))
        .collect::<Vec<_>>();
    let needs_you = project_reasons(&open_asks, &named, &mailboxes, &tasks, &workers, |panel| {
        states.get(panel).map(String::as_str)
    });
    Ok(
        json!({"id": project.id, "number": project.number, "title": project.title, "bots": project.bots, "directBotId": project.direct_bot_id, "created": project.created, "filesDir": store.project_files_dir(&project.id), "records": records, "recordCount": records.len(), "tasks": tasks, "workers": workers.iter().filter(|w| tasks.iter().any(|t| t.id == w.task_id)).collect::<Vec<_>>(), "botSessions": sessions, "botMailboxes": mailboxes, "openAsks": open_asks, "openWakes": open_wakes, "needsYou": needs_you, "joinRecipe": tearoom::collab::join_recipe(store.root(), project.number, &project.id)}),
    )
}

fn push_many(args: &mut Vec<String>, flag: &str, values: Option<Vec<String>>) {
    if let Some(values) = values {
        if !values.is_empty() {
            args.extend([flag.into(), values.join(",")]);
        }
    }
}
