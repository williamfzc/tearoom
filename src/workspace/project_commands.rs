//! Workspace Project reads and CLI-backed invariant mutations.
use super::blocked_panels::{panel_activities, panel_activity_trails, panel_states};
use super::cli_runner::{cli_json, parse_send_values, push_opt};
use super::dashboard::cached_store;
use crate::collab::needs::{project_reasons, TaskThreads};
use crate::store::staged_queue::QueueScope;
use crate::store::Store;
use anyhow::Result;
use serde_json::{json, Value};

pub async fn project_create(
    title: String,
    description: Option<String>,
    bots: Option<Vec<String>>,
) -> Result<Value, String> {
    let mut args = vec!["project".into(), "create".into(), "--title".into(), title];
    if let Some(description) = description {
        args.extend(["--description".into(), description]);
    }
    push_many(&mut args, "--bot", bots);
    cli_json(args).await
}

pub async fn project_update(
    project: String,
    title: Option<String>,
    description: Option<String>,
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
    if let Some(description) = description {
        args.extend(["--description".into(), description]);
    }
    push_many(&mut args, "--add-bot", add_bots);
    push_many(&mut args, "--remove-bot", remove_bots);
    cli_json(args).await
}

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

pub async fn project_restart(
    project: String,
    bot: String,
    confirm: Option<bool>,
    new_session: Option<bool>,
    stop: Option<bool>,
) -> Result<Value, String> {
    restart_project(
        project,
        bot,
        confirm,
        new_session.unwrap_or(false),
        stop.unwrap_or(false),
    )
    .await
}

pub async fn project_new_session(
    project: String,
    bot: String,
    confirm: Option<bool>,
) -> Result<Value, String> {
    restart_project(project, bot, confirm, true, false).await
}

fn project_bot_args(group: &str, action: &str, project: String, bot: String) -> Vec<String> {
    vec![
        group.into(),
        action.into(),
        "--project".into(),
        project,
        "--bot".into(),
        bot,
    ]
}

pub async fn project_compact(
    project: String,
    bot: String,
    text: Option<String>,
) -> Result<Value, String> {
    let mut args = project_bot_args("project", "compact", project, bot);
    push_opt(&mut args, "--text", text);
    cli_json(args).await
}

async fn restart_project(
    project: String,
    bot: String,
    confirm: Option<bool>,
    new_session: bool,
    stop: bool,
) -> Result<Value, String> {
    let mut args = project_bot_args("project", "restart", project, bot);
    if confirm.unwrap_or(false) {
        args.push("--confirm".into());
    }
    if new_session {
        args.push("--new-session".into());
    }
    if stop {
        args.push("--stop".into());
    }
    cli_json(args).await
}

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
    if follow_up.unwrap_or(false) {
        args.push("--follow-up".into());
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

pub fn project_detail(project: String) -> Result<Value, String> {
    detail(&project).map_err(|e| format!("{e:#}"))
}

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

pub async fn reset_knock(project: String, bot: String) -> Result<Value, String> {
    cli_json(project_bot_args("service", "reset-knock", project, bot)).await
}

fn detail(reference: &str) -> Result<Value> {
    let root = Store::workspace_root()?;
    detail_at(&root, reference)
}

pub(crate) fn detail_at(root: &std::path::Path, reference: &str) -> Result<Value> {
    let store = cached_store(root)?;
    let project = store.resolve_project(reference)?;
    let records = store.read_project(&project.id, 0, None)?;
    let workers = store.list_workers(None)?;
    let tasks = store.list_tasks(Some(&project.id), None)?;
    let mailboxes = store.bot_mailboxes(Some(&project.id))?;
    let (states, activities, trails) =
        (panel_states(), panel_activities(), panel_activity_trails());
    let open_asks = crate::collab::project_open_asks(&records);
    let runs = store.list_wake_runs(Some(&project.id))?;
    let open_wakes = crate::collab::dispatch::open_wake_entries(&records, &runs, &project.bots);
    let bot_panels = project
        .bots
        .iter()
        .map(|bot| {
            let panel = crate::collab::panel_name(store.root(), &project.id, bot).ok();
            (bot.clone(), panel)
        })
        .collect::<Vec<_>>();
    let sessions = bot_panels.iter().map(|(bot, panel)| {
        let m = mailboxes.iter().find(|x| x.bot_id == *bot);
        let status = panel.as_ref().and_then(|name| states.get(name));
        let activity = panel.as_ref().and_then(|name| activities.get(name));
        let trail = panel.as_ref().and_then(|name| trails.get(name));
        json!({"bot": bot, "panel": panel, "live": status.is_some(), "status":status, "activity":activity, "activityTrail":trail, "unread": m.map_or(0, |x| x.unread), "attention": m.map_or("", |x| x.attention.as_str()), "queued": m.is_some_and(|x| x.latest > x.last_knock_seq)})
    }).collect::<Vec<_>>();
    let named = bot_panels
        .iter()
        .filter_map(|(bot, panel)| panel.as_ref().map(|name| (bot.clone(), name.clone())))
        .collect::<Vec<_>>();
    let open_tasks = tasks
        .iter()
        .filter(|t| !t.status.is_closed())
        .cloned()
        .collect::<Vec<_>>();
    let mut all_asks = open_asks.clone();
    for task in &open_tasks {
        for mut ask in crate::collab::task_open_asks(&store.read_task(&task.id, 0, None)?) {
            ask["task"] = json!(task.id);
            all_asks.push(ask);
        }
    }
    let blocks = store.worker_block_states(&workers)?;
    let threads = TaskThreads::with_worker_blocks(&blocks, chrono::Utc::now().timestamp_millis());
    let needs_you = project_reasons(
        &all_asks,
        &named,
        &mailboxes,
        &open_tasks,
        &workers,
        threads,
        |panel| states.get(panel).map(String::as_str),
    );
    let queued_messages = store.list_staged_messages(QueueScope::Project, &project.id)?;
    Ok(json!({
        "id": project.id, "number": project.number, "title": project.title,
        "description": project.description, "bots": project.bots,
        "directBotId": project.direct_bot_id, "sideBotId": project.side_bot_id,
        "created": project.created,
        "projectDir": store.project_dir(&project.id),
        "filesDir": store.project_files_dir(&project.id),
        "records": records, "recordCount": records.len(), "tasks": tasks,
        "workers": workers.iter().filter(|w| tasks.iter().any(|t| t.id == w.task_id)).collect::<Vec<_>>(),
        "botSessions": sessions, "botMailboxes": mailboxes, "queuedMessages": queued_messages,
        "openAsks": open_asks, "openWakes": open_wakes, "needsYou": needs_you,
        "joinRecipe": crate::collab::join_recipe(store.root(), project.number, &project.id),
    }))
}

fn push_many(args: &mut Vec<String>, flag: &str, values: Option<Vec<String>>) {
    if let Some(values) = values {
        if !values.is_empty() {
            args.extend([flag.into(), values.join(",")]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{AppendRequest, TaskStatus};

    #[test]
    fn project_detail_includes_description_and_excludes_closed_task_asks() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Lead", &["pi".into()]).unwrap();
        let project = store
            .create_project_with_description(
                "Alpha",
                "Core workspace routing",
                std::slice::from_ref(&bot.id),
            )
            .unwrap();
        let delivered = store
            .create_task(&project.id, "Delivered work", "", &[])
            .unwrap();
        let canceled = store
            .create_task(&project.id, "Canceled work", "", &[])
            .unwrap();
        let waiting = store
            .create_task(&project.id, "Open decision", "", &[])
            .unwrap();
        for (idx, (task, text)) in [
            (&delivered, "Delivered ask"),
            (&canceled, "Canceled ask"),
            (&waiting, "Waiting ask"),
        ]
        .iter()
        .enumerate()
        {
            let ask = json!({
                "text": text,
                "mentions": ["owner"],
                "ask": {"options": ["Ack"]}
            })
            .to_string();
            store
                .append_task(
                    &task.id,
                    AppendRequest {
                        author: &bot.id,
                        content: &ask,
                        idempotency_key: &format!("detail-ask-{idx}"),
                        allow_runtime_author: false,
                    },
                )
                .unwrap();
        }
        store
            .transition_task(&delivered.id, TaskStatus::Delivered, "Done", &bot.id, "")
            .unwrap();
        store
            .transition_task(&canceled.id, TaskStatus::Canceled, "Dropped", &bot.id, "")
            .unwrap();
        store
            .transition_task(&waiting.id, TaskStatus::Waiting, "Waiting", &bot.id, "")
            .unwrap();

        let detail = detail_at(dir.path(), &project.id).unwrap();
        assert_eq!(detail["projectDir"], json!(store.project_dir(&project.id)));
        assert_eq!(
            detail["filesDir"],
            json!(store.project_files_dir(&project.id))
        );
        assert_eq!(detail["description"], "Core workspace routing");
        let needs = detail["needsYou"].as_array().unwrap();
        assert_eq!(needs.len(), 1);
        assert_eq!(needs[0]["reason"], "ask");
        assert_eq!(needs[0]["text"], "Waiting ask");
    }
}
