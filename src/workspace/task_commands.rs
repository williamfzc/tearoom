//! Workspace Task reads and CLI-backed lifecycle operations.
use super::blocked_panels::{panel_activities, panel_activity_trails, panel_states};
use super::cli_runner::{cli_json, push_opt};
use super::dashboard::cached_store;
use super::scoped_files::task_preview_files;
use crate::collab::needs::{task_reasons, TaskThreads};
use crate::store::staged_queue::QueueScope;
use crate::store::Store;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::BTreeMap;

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
    push_opt(&mut args, "--workspace", workspace);
    push_many(&mut args, "--tag", tags);
    push_many(&mut args, "--assign", assign_bots);
    if handoff == Some(true) {
        args.push("--handoff".into());
    }
    cli_json(args).await
}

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
    let mut args = vec!["task".into(), "update".into(), "--task".into(), task];
    push_opt(&mut args, "--title", title);
    if let Some(description) = description {
        args.extend(["--description".into(), description]);
    }
    if let Some(workspace) = workspace {
        args.extend(["--workspace".into(), workspace]);
    }
    push_many(&mut args, "--add-tag", add_tags);
    push_many(&mut args, "--remove-tag", remove_tags);
    push_many(&mut args, "--assign", assign_bots);
    push_many(&mut args, "--unassign", unassign_bots);
    if handoff == Some(true) {
        args.push("--handoff".into());
    }
    cli_json(args).await
}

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
    let mut args = vec!["task".into(), "note".into(), "--task".into(), task];
    args.extend(["--text".into(), text]);
    if let Some(to) = to {
        let refs = to
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>();
        if !refs.is_empty() {
            args.extend(["--to".into(), refs.join(",")]);
        }
    }
    push_many(&mut args, "--ask-option", ask_options);
    if let Some(seq) = reply_to {
        args.extend(["--reply-to".into(), seq.to_string()]);
    }
    if quiet == Some(true) {
        args.push("--quiet".into());
    }
    push_opt(&mut args, "--ask-action", ask_action);
    if follow_up == Some(true) {
        args.push("--follow-up".into());
    }
    for attachment in attachments.unwrap_or_default() {
        args.extend([
            "--attachment".into(),
            serde_json::to_string(&attachment).map_err(|e| e.to_string())?,
        ]);
    }
    push_opt(&mut args, "--idempotency-key", idempotency_key);
    cli_json(args).await
}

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

pub async fn task_bot_restart(
    task: String,
    bot: String,
    confirm: Option<bool>,
    new_session: Option<bool>,
) -> Result<Value, String> {
    restart_task_bot(task, bot, confirm, new_session.unwrap_or(false)).await
}

pub async fn task_bot_new_session(
    task: String,
    bot: String,
    confirm: Option<bool>,
) -> Result<Value, String> {
    restart_task_bot(task, bot, confirm, true).await
}

async fn restart_task_bot(
    task: String,
    bot: String,
    confirm: Option<bool>,
    new_session: bool,
) -> Result<Value, String> {
    let mut args = vec![
        "task".into(),
        "restart".into(),
        "--task".into(),
        task,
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

pub fn task_detail(task: String) -> Result<Value, String> {
    detail(&task).map_err(|e| format!("{e:#}"))
}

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
    detail_in(&store, reference, &panel_states())
}

fn detail_in(store: &Store, reference: &str, states: &BTreeMap<String, String>) -> Result<Value> {
    let task = store.resolve_task(reference)?;
    let workers = store.list_workers(Some(&task.id))?;
    let activities = panel_activities();
    let trails = panel_activity_trails();
    let asks = if task.status.is_closed() {
        Vec::new()
    } else {
        crate::collab::task_open_asks(&store.read_task(&task.id, 0, None)?)
    };
    let bot_sessions = task
        .assignees
        .iter()
        .map(|bot| {
            let direct_id = store.bot_direct_project(bot).ok().flatten();
            let panel = direct_id
                .as_deref()
                .and_then(|did| crate::collab::panel_name(store.root(), did, bot).ok());
            let mailbox = direct_id
                .as_deref()
                .and_then(|did| store.bot_mailboxes(Some(did)).ok())
                .and_then(|rows| rows.into_iter().find(|x| x.bot_id == *bot));
            let status = panel.as_ref().and_then(|name| states.get(name));
            let activity = panel.as_ref().and_then(|name| activities.get(name));
            let trail = panel.as_ref().and_then(|name| trails.get(name));
            json!({
                "bot": bot,
                "panel": panel,
                "live": status.is_some(),
                "status": status,
                "activity": activity,
                "activityTrail": trail,
                "unread": mailbox.as_ref().map_or(0, |x| x.unread),
                "attention": mailbox.as_ref().map_or("", |x| x.attention.as_str()),
                "queued": mailbox.as_ref().is_some_and(|x| x.latest > x.last_knock_seq),
            })
        })
        .collect::<Vec<_>>();
    let mut out = serde_json::to_value(&task)?;
    let workspace_dir = store.task_workspace_dir(&task);
    out["workspaceDir"] = json!(&workspace_dir);
    out["workspaceBranch"] = json!(crate::store::task_workspace::git_branch(&workspace_dir));
    out["filesDir"] = json!(store.task_files_dir(&task.id));
    out["files"] = json!(task_preview_files(store, &task.id));
    out["botSessions"] = json!(bot_sessions);
    out["queuedMessages"] = json!(store.list_staged_messages(QueueScope::Task, &task.id)?);
    out["openAsks"] = json!(asks);
    out["joinRecipe"] = json!(crate::collab::task_join_recipe(
        store.root(),
        task.number,
        &task.id
    ));
    let waiting_wake = if let Some(seq) = task.waiting_wake_seq {
        let project = store.resolve_project(&task.project_id)?;
        let records = store.read_project(&project.id, 0, None)?;
        let runs = store.list_wake_runs(Some(&project.id))?;
        crate::collab::dispatch::open_wake_entries(&records, &runs, &project.bots)
            .into_iter()
            .find(|entry| entry["seq"].as_u64() == Some(seq))
    } else {
        None
    };
    out["waitingWake"] = json!(waiting_wake);
    // Bot Direct session attention/blocked states surface once on the Bot's
    // Direct Project card rather than duplicating across every assigned Task.
    out["needsYou"] = json!(if task.status.is_closed() {
        Vec::new()
    } else {
        let blocks = store.worker_block_states(&workers)?;
        let threads =
            TaskThreads::with_worker_blocks(&blocks, chrono::Utc::now().timestamp_millis());
        task_reasons(&asks, &workers, threads, |p| {
            states.get(p).map(String::as_str)
        })
    });
    Ok(out)
}

fn push_many(args: &mut Vec<String>, flag: &str, values: Option<Vec<String>>) {
    if let Some(values) = values {
        for v in values {
            args.extend([flag.into(), v]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{AppendRequest, TaskStatus, OWNER_AUTHOR};

    #[test]
    fn closed_task_detail_suppresses_open_asks_and_needs_you() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Builder", &["/bin/true".into()]).unwrap();
        let project = store
            .create_project("Board", std::slice::from_ref(&bot.id))
            .unwrap();
        let task = store.create_task(&project.id, "Ship fix", "", &[]).unwrap();
        let ask_body = json!({
            "text": "Approve rollout?",
            "mentions": [OWNER_AUTHOR],
            "ask": {"options": ["Yes", "No"]}
        })
        .to_string();
        store
            .append_task_comment(
                &task.id,
                AppendRequest {
                    author: &bot.id,
                    content: &ask_body,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
                &[],
            )
            .unwrap();

        let states = BTreeMap::new();
        let open = detail_in(&store, &task.id, &states).unwrap();
        assert_eq!(open["openAsks"].as_array().unwrap().len(), 1);
        assert_eq!(open["needsYou"].as_array().unwrap().len(), 1);

        store
            .transition_task(&task.id, TaskStatus::Delivered, "done", OWNER_AUTHOR, "")
            .unwrap();
        let delivered = detail_in(&store, &task.id, &states).unwrap();
        assert_eq!(delivered["openAsks"], json!([]));
        assert_eq!(delivered["needsYou"], json!([]));

        let task2 = store
            .create_task(&project.id, "Canceled fix", "", &[])
            .unwrap();
        store
            .append_task_comment(
                &task2.id,
                AppendRequest {
                    author: &bot.id,
                    content: &ask_body,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
                &[],
            )
            .unwrap();
        store
            .transition_task(&task2.id, TaskStatus::Canceled, "dropped", OWNER_AUTHOR, "")
            .unwrap();
        let canceled = detail_in(&store, &task2.id, &states).unwrap();
        assert_eq!(canceled["openAsks"], json!([]));
        assert_eq!(canceled["needsYou"], json!([]));
    }
}
