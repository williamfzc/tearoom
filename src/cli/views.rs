//! Read-side projections behind `show` and `list`: what a Project, Task, or
//! Worker holds and what in it needs you. Everything here is derived when it
//! is printed — from Store rows and, when asked, one live `hc` observation —
//! and nothing is stored.
use super::hc_runtime;
use crate::collab::dispatch::open_wake_entries;
use crate::collab::needs::{project_reasons, task_reasons, TaskThreads};
use crate::collab::panel_name;
use crate::collab::runtime::{HcRuntime, PanelStatus, Runtime};
use crate::collab::{join_recipe, project_open_asks, task_join_recipe, task_open_asks};
use crate::core::{Project, Task, Worker};
use crate::store::Store;
use anyhow::Result;
use serde_json::{json, Value};

/// An optional live look at `hc`. Without it a terminal is "not observed".
pub(super) struct Live(Option<HcRuntime>);

impl Live {
    pub fn off() -> Self {
        Self(None)
    }
    pub fn observe(store: &Store) -> Result<Self> {
        Ok(Self(Some(hc_runtime(store)?)))
    }
    pub fn is_on(&self) -> bool {
        self.0.is_some()
    }
    pub fn state(&self, panel: &str) -> Result<&'static str> {
        match &self.0 {
            Some(runtime) => Ok(match runtime.status(panel)? {
                PanelStatus::Missing => "not running",
                PanelStatus::Idle => "idle",
                PanelStatus::Done => "done",
                PanelStatus::Working => "working",
                PanelStatus::Blocked => "blocked",
                PanelStatus::Unknown => "unknown",
            }),
            None => Ok("not observed"),
        }
    }
    /// The Needs-you panel lookup behind this view. It never turns a failed
    /// or absent observation into a need; a view that was asked to observe
    /// still fails loudly through `state` before relying on it.
    pub fn panel_state(&self) -> impl Fn(&str) -> Option<&'static str> + '_ {
        move |panel: &str| self.state(panel).ok()
    }
    /// `--observe` promised a live look: an `hc` that cannot be read is an
    /// error to report, not a panel that happens to be silent.
    fn require_observed(&self, workers: &[Worker]) -> Result<()> {
        if self.is_on() {
            for worker in workers.iter().filter(|worker| worker.state.active()) {
                self.state(&worker.panel)?;
            }
        }
        Ok(())
    }
}

pub(super) fn project_summary(
    store: &Store,
    project: &Project,
    workers: &[Worker],
    live: &Live,
) -> Result<Value> {
    let records = store.read_project(&project.id, 0, None)?;
    let runs = store.list_wake_runs(Some(&project.id))?;
    let open_wakes = open_wake_entries(&records, &runs, &project.bots);
    let asks = project_open_asks(&records);
    let mailboxes = store.bot_mailboxes(Some(&project.id))?;
    let tasks = store.list_tasks(Some(&project.id), None)?;
    let mut sessions = Vec::new();
    let mut bot_panels = Vec::new();
    for bot in &project.bots {
        let mailbox = mailboxes.iter().find(|row| row.bot_id == *bot);
        let unread = mailbox.map_or(0, |row| row.unread);
        let attention = mailbox.map_or("", |row| row.attention.as_str());
        let panel = panel_name(store.root(), &project.id, bot)?;
        let status = live.state(&panel)?;
        sessions.push(json!({
            "bot": bot,
            "panel": panel,
            "status": status,
            "unread": unread,
            "inFlight": mailbox.is_some_and(|row| row.in_flight),
            "knockRetries": mailbox.map_or(0, |row| row.knock_retries),
            "attention": attention,
        }));
        bot_panels.push((bot.clone(), panel));
    }
    let open_tasks = tasks
        .iter()
        .filter(|t| !t.status.is_closed())
        .cloned()
        .collect::<Vec<_>>();
    let mut all_asks = asks.clone();
    for task in &open_tasks {
        for mut ask in task_open_asks(&store.read_task(&task.id, 0, None)?) {
            ask["task"] = json!(task.id);
            all_asks.push(ask);
        }
    }
    let blocks = if live.is_on() {
        store.worker_block_states(workers)?
    } else {
        Default::default()
    };
    let threads = TaskThreads::with_worker_blocks(&blocks, chrono::Utc::now().timestamp_millis());
    let needs_you = project_reasons(
        &all_asks,
        &bot_panels,
        &mailboxes,
        &open_tasks,
        workers,
        threads,
        live.panel_state(),
    );
    Ok(json!({
        "id": project.id,
        "number": project.number,
        "title": project.title,
        "description": project.description,
        "bots": project.bots,
        "directBotId": project.direct_bot_id,
        "sideBotId": project.side_bot_id,
        "created": project.created,
        "projectDir": store.project_dir(&project.id),
        "filesDir": store.project_files_dir(&project.id),
        "recordCount": records.len(),
        "latestSeq": records.last().map(|record| record.seq),
        "openTasks": open_task_counts(&tasks),
        "botSessions": sessions,
        "openAsks": asks,
        "openWakes": open_wakes,
        "needs_you": needs_you,
        "joinRecipe": join_recipe(store.root(), project.number, &project.id),
    }))
}

/// A Project as `project list` prints it: the row, its open Tasks by status,
/// and how many reasons it currently needs you — from Store rows only, so
/// listing never needs `hc`.
pub(super) fn project_row(store: &Store, project: &Project, workers: &[Worker]) -> Result<Value> {
    let asks = project_open_asks(&store.read_project(&project.id, 0, None)?);
    let tasks = store.list_tasks(Some(&project.id), None)?;
    let mailboxes = store.bot_mailboxes(Some(&project.id))?;
    let bot_panels = project
        .bots
        .iter()
        .map(|bot| Ok((bot.clone(), panel_name(store.root(), &project.id, bot)?)))
        .collect::<Result<Vec<_>>>()?;
    let open_tasks = tasks
        .iter()
        .filter(|t| !t.status.is_closed())
        .cloned()
        .collect::<Vec<_>>();
    let mut all_asks = asks;
    for task in &open_tasks {
        for mut ask in task_open_asks(&store.read_task(&task.id, 0, None)?) {
            ask["task"] = json!(task.id);
            all_asks.push(ask);
        }
    }
    let needs = project_reasons(
        &all_asks,
        &bot_panels,
        &mailboxes,
        &open_tasks,
        workers,
        TaskThreads::default(),
        unobserved,
    );
    let mut row = serde_json::to_value(project)?;
    row["openTasks"] = open_task_counts(&tasks);
    row["needsYou"] = json!(needs.len() as u64);
    Ok(row)
}

fn open_task_counts(tasks: &[Task]) -> Value {
    let count = |status: &str| tasks.iter().filter(|t| t.status.as_str() == status).count();
    json!({"todo": count("todo"), "in_progress": count("in_progress"), "waiting": count("waiting")})
}

/// Listing reads no live panels: every panel counts as unobserved.
fn unobserved(_panel: &str) -> Option<&'static str> {
    None
}

pub(super) fn task_summary(store: &Store, task: &Task, live: &Live) -> Result<Value> {
    let workers = store.list_workers(Some(&task.id))?;
    let task_asks = if task.status.is_closed() {
        Vec::new()
    } else {
        task_open_asks(&store.read_task(&task.id, 0, None)?)
    };
    live.require_observed(&workers)?;
    let mut sessions = Vec::with_capacity(task.assignees.len());
    for bot in &task.assignees {
        let direct_id = store.bot_direct_project(bot)?;
        let panel = match direct_id.as_deref() {
            Some(did) => Some(panel_name(store.root(), did, bot)?),
            None => None,
        };
        let mailbox = match direct_id.as_deref() {
            Some(did) => store
                .bot_mailboxes(Some(did))?
                .into_iter()
                .find(|row| row.bot_id == *bot),
            None => None,
        };
        let status = match panel.as_deref() {
            Some(name) => live.state(name)?,
            None => "not observed",
        };
        sessions.push(json!({
            "bot": bot,
            "panel": panel,
            "status": status,
            "unread": mailbox.as_ref().map_or(0, |row| row.unread),
            "inFlight": mailbox.as_ref().is_some_and(|row| row.in_flight),
            "knockRetries": mailbox.as_ref().map_or(0, |row| row.knock_retries),
            "attention": mailbox.as_ref().map_or("", |row| row.attention.as_str()),
        }));
    }
    let needs = if task.status.is_closed() {
        Vec::new()
    } else {
        let blocks = if live.is_on() {
            store.worker_block_states(&workers)?
        } else {
            Default::default()
        };
        let threads =
            TaskThreads::with_worker_blocks(&blocks, chrono::Utc::now().timestamp_millis());
        task_reasons(&task_asks, &workers, threads, live.panel_state())
    };
    let mut value = serde_json::to_value(task)?;
    let ws = store.task_workspace_dir(task);
    value["workspaceDir"] = json!(&ws);
    if let Some(branch) = crate::store::task_workspace::git_branch(&ws) {
        value["workspaceBranch"] = json!(branch);
    }
    value["projectDir"] = json!(store.project_dir(&task.project_id));
    value["filesDir"] = json!(store.task_files_dir(&task.id));
    value["workers"] = serde_json::to_value(&workers)?;
    value["botSessions"] = json!(sessions);
    value["openAsks"] = json!(task_asks);
    value["needs_you"] = json!(needs);
    value["joinRecipe"] = json!(task_join_recipe(store.root(), task.number, &task.id));
    Ok(value)
}

/// A Task as `task list` prints it: the indexed row, a Worker summary, and
/// flags naming why it needs you — from Store rows, so listing never needs `hc`.
pub(super) fn task_row(
    store: &Store,
    task: &Task,
    asks: &[Value],
    workers: &[Worker],
) -> Result<Value> {
    let mut value = serde_json::to_value(task)?;
    value["workspaceDir"] = json!(store.task_workspace_dir(task));
    value["workers"] = json!({
        "active": workers.iter().filter(|w| w.state.active()).count(),
        "settled": workers.iter().filter(|w| !w.state.active()).count(),
    });
    value["needsYou"] = json!(if task.status.is_closed() {
        Vec::new()
    } else {
        task_reasons(asks, workers, TaskThreads::default(), unobserved)
            .iter()
            .map(|reason| reason["reason"].clone())
            .collect::<Vec<_>>()
    });
    Ok(value)
}

pub(super) fn worker_summary(worker: &Worker, live: &Live) -> Result<Value> {
    let mut value = serde_json::to_value(worker)?;
    if live.is_on() {
        value["terminal"] = json!({"panel": worker.panel, "status": live.state(&worker.panel)?});
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{AppendRequest, TaskStatus};

    #[test]
    fn closed_tasks_are_excluded_from_cli_needs_you_views() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Lead", &["pi".into()]).unwrap();
        let project = store
            .create_project("Alpha", std::slice::from_ref(&bot.id))
            .unwrap();
        let delivered = store
            .create_task(&project.id, "Delivered report", "", &[])
            .unwrap();
        let canceled = store
            .create_task(&project.id, "Canceled ask", "", &[])
            .unwrap();
        let waiting = store
            .create_task(&project.id, "Waiting decision", "", &[])
            .unwrap();
        let mention = json!({
            "text": "Status for owner",
            "mentions": ["owner"],
            "ask": {"options": ["Ack"]}
        })
        .to_string();
        for (idx, task) in [&delivered, &canceled, &waiting].iter().enumerate() {
            store
                .append_task(
                    &task.id,
                    AppendRequest {
                        author: &bot.id,
                        content: &mention,
                        idempotency_key: &format!("cli-note-{idx}"),
                        allow_runtime_author: false,
                    },
                )
                .unwrap();
        }
        let delivered = store
            .transition_task(&delivered.id, TaskStatus::Delivered, "Shipped", &bot.id, "")
            .unwrap();
        let canceled = store
            .transition_task(&canceled.id, TaskStatus::Canceled, "Dropped", &bot.id, "")
            .unwrap();
        let waiting = store
            .transition_task(&waiting.id, TaskStatus::Waiting, "Need input", &bot.id, "")
            .unwrap();

        let p_summary = project_summary(&store, &project, &[], &Live::off()).unwrap();
        assert_eq!(p_summary["needs_you"].as_array().unwrap().len(), 1);
        let p_row = project_row(&store, &project, &[]).unwrap();
        assert_eq!(p_row["needsYou"], 1);

        let d_summary = task_summary(&store, &delivered, &Live::off()).unwrap();
        assert_eq!(d_summary["needs_you"], json!([]));
        assert_eq!(d_summary["openAsks"], json!([]));
        let c_summary = task_summary(&store, &canceled, &Live::off()).unwrap();
        assert_eq!(c_summary["needs_you"], json!([]));
        assert_eq!(c_summary["openAsks"], json!([]));
        let w_summary = task_summary(&store, &waiting, &Live::off()).unwrap();
        assert_eq!(w_summary["needs_you"].as_array().unwrap().len(), 1);

        let raw_asks = task_open_asks(&store.read_task(&delivered.id, 0, None).unwrap());
        assert_eq!(raw_asks.len(), 1);
        assert_eq!(
            task_row(&store, &delivered, &raw_asks, &[]).unwrap()["needsYou"],
            json!([])
        );
        assert_eq!(
            task_row(&store, &canceled, &raw_asks, &[]).unwrap()["needsYou"],
            json!([])
        );
        assert_eq!(
            task_row(&store, &waiting, &raw_asks, &[]).unwrap()["needsYou"],
            json!(["ask"])
        );
    }

    #[test]
    fn project_list_and_show_views_include_description() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let with_desc = store
            .create_project_with_description("API", "Core HTTP gateway & RPC", &[])
            .unwrap();
        let without_desc = store.create_project("Scratch", &[]).unwrap();

        let list_with = project_row(&store, &with_desc, &[]).unwrap();
        assert_eq!(list_with["description"], "Core HTTP gateway & RPC");
        let show_with = project_summary(&store, &with_desc, &[], &Live::off()).unwrap();
        assert_eq!(show_with["description"], "Core HTTP gateway & RPC");

        let list_without = project_row(&store, &without_desc, &[]).unwrap();
        assert_eq!(list_without["description"], "");
        let show_without = project_summary(&store, &without_desc, &[], &Live::off()).unwrap();
        assert_eq!(show_without["description"], "");
    }
}
