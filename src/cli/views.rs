//! Read-side projections behind `show` and `list`: what a Project, Task, or
//! Worker holds and what in it needs you. Everything here is derived when it
//! is printed — from Store rows and, when asked, one live `hc` observation —
//! and nothing is stored.
use super::hc_runtime;
use crate::collab::dispatch::open_wake_entry;
use crate::collab::join_recipe;
use crate::collab::panel_name;
use crate::collab::runtime::{HcRuntime, PanelStatus, Runtime};
use crate::collab::wake_records::project_open_wakes;
use crate::core::{Project, Record, Task, Worker, WorkerState, OWNER_AUTHOR, RUNTIME_AUTHOR};
use crate::store::Store;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::HashMap;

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
}

/// The asks of each Project that are still open, read once for a list.
pub(super) struct OpenAsks(HashMap<String, Vec<Value>>);

impl OpenAsks {
    pub fn load(store: &Store, projects: &[Project]) -> Result<Self> {
        Ok(Self(
            projects
                .iter()
                .map(|project| {
                    Ok((
                        project.id.clone(),
                        open_asks(&store.read_project(&project.id, 0, None)?),
                    ))
                })
                .collect::<Result<_>>()?,
        ))
    }
    pub(super) fn for_project(&self, project: &str) -> &[Value] {
        self.0.get(project).map_or(&[], Vec::as_slice)
    }
}

/// Asks a Project holds open: Records addressing `owner`, each cleared by an
/// owner reply naming it, or by an owner message that names nothing and so
/// clears the latest one.
pub(super) fn open_asks(records: &[Record]) -> Vec<Value> {
    let mut open: Vec<Value> = Vec::new();
    for record in records {
        let Ok(value) = serde_json::from_str::<Value>(record.content.get()) else {
            continue;
        };
        if record.author == RUNTIME_AUTHOR || value.get("wake").is_some() {
            continue;
        }
        if record.author == OWNER_AUTHOR {
            match value.get("reply_to").and_then(Value::as_u64) {
                Some(seq) => open.retain(|ask| ask["seq"].as_u64() != Some(seq)),
                None => {
                    open.pop();
                }
            }
            continue;
        }
        let addresses_owner = value
            .get("mentions")
            .and_then(Value::as_array)
            .is_some_and(|items| items.iter().any(|item| item.as_str() == Some(OWNER_AUTHOR)));
        if addresses_owner {
            open.push(json!({
                "seq": record.seq,
                "author": record.author,
                "text": value["text"],
                "options": value["ask"]["options"],
            }));
        }
    }
    open
}

pub(super) fn project_summary(
    store: &Store,
    project: &Project,
    workers: &[Worker],
    live: &Live,
) -> Result<Value> {
    let records = store.read_project(&project.id, 0, None)?;
    let now = chrono::Utc::now();
    let runs = store.list_wake_runs(Some(&project.id))?;
    let open_wakes = project_open_wakes(&records)
        .iter()
        .filter(|wake| !wake.expired(now))
        .map(|wake| open_wake_entry(&records, &runs, &project.bots, wake))
        .collect::<Vec<_>>();
    let asks = open_asks(&records);
    let mailboxes = store.bot_mailboxes(Some(&project.id))?;
    let tasks = store.list_tasks(Some(&project.id), None)?;
    let mut sessions = Vec::new();
    let mut needs = Vec::new();
    for bot in &project.bots {
        let mailbox = mailboxes.iter().find(|row| row.bot_id == *bot);
        let unread = mailbox.map_or(0, |row| row.unread);
        let attention = mailbox.map_or("", |row| row.attention.as_str());
        let panel = panel_name(store.root(), &project.id, bot)?;
        let status = live.state(&panel)?;
        if !attention.is_empty() {
            needs.push(json!({"bot":bot,"reason":"blocked","text":attention}));
        }
        match status {
            "blocked" | "error" => needs.push(json!({"bot":bot,"reason":"blocked","state":status})),
            "unknown" => needs.push(json!({"bot":bot,"reason":"unknown"})),
            _ => {}
        }
        sessions.push(json!({
            "bot": bot,
            "panel": panel,
            "status": status,
            "unread": unread,
            "inFlight": mailbox.is_some_and(|row| row.in_flight),
            "knockRetries": mailbox.map_or(0, |row| row.knock_retries),
            "attention": attention,
        }));
    }
    for ask in &asks {
        needs.push(json!({"reason":"ask","seq":ask["seq"],"text":ask["text"]}));
    }
    needs.extend(unknown_workers(&tasks, workers));
    Ok(json!({
        "id": project.id,
        "number": project.number,
        "title": project.title,
        "bots": project.bots,
        "created": project.created,
        "filesDir": store.project_files_dir(&project.id),
        "recordCount": records.len(),
        "latestSeq": records.last().map(|record| record.seq),
        "openTasks": open_task_counts(&tasks),
        "botSessions": sessions,
        "openAsks": asks,
        "openWakes": open_wakes,
        "needs_you": needs,
        "joinRecipe": join_recipe(store.root(), project.number, &project.id),
    }))
}

/// A Project as `project list` prints it: the row, its open Tasks by status,
/// and how many reasons it currently needs you.
pub(super) fn project_row(store: &Store, project: &Project, workers: &[Worker]) -> Result<Value> {
    let asks = open_asks(&store.read_project(&project.id, 0, None)?);
    let tasks = store.list_tasks(Some(&project.id), None)?;
    let mut needs = asks.len() as u64;
    needs += store
        .bot_mailboxes(Some(&project.id))?
        .iter()
        .filter(|row| row.member && !row.attention.is_empty())
        .count() as u64;
    needs += unknown_workers(&tasks, workers).len() as u64;
    let mut row = serde_json::to_value(project)?;
    row["openTasks"] = open_task_counts(&tasks);
    row["needsYou"] = json!(needs);
    Ok(row)
}

fn open_task_counts(tasks: &[Task]) -> Value {
    let count = |status: &str| tasks.iter().filter(|t| t.status.as_str() == status).count();
    json!({"todo": count("todo"), "in_progress": count("in_progress"), "waiting": count("waiting")})
}

/// Workers whose ending is unknown — `unconfirmed` or `lost` — on these Tasks.
fn unknown_workers(tasks: &[Task], workers: &[Worker]) -> Vec<Value> {
    workers
        .iter()
        .filter(|worker| {
            matches!(worker.state, WorkerState::Unconfirmed | WorkerState::Lost)
                && tasks.iter().any(|task| task.id == worker.task_id)
        })
        .map(|worker| json!({"reason":"unknown","task":worker.task_id,"worker":worker.id,"state":worker.state.as_str()}))
        .collect()
}

/// Why a Task needs the owner: an open ask on its Project, a Worker terminal
/// reporting `blocked`/`error` (only when observed), or an unknown Worker ending.
pub(super) fn task_reasons(asks: &[Value], workers: &[Worker], live: &Live) -> Result<Vec<Value>> {
    let mut reasons: Vec<Value> = asks
        .iter()
        .map(|ask| json!({"reason":"ask","seq":ask["seq"],"text":ask["text"]}))
        .collect();
    for worker in workers {
        if matches!(worker.state, WorkerState::Unconfirmed | WorkerState::Lost) {
            reasons
                .push(json!({"reason":"unknown","worker":worker.id,"state":worker.state.as_str()}));
        } else if live.is_on() && worker.state.active() {
            let status = live.state(&worker.panel)?;
            if matches!(status, "blocked" | "error") {
                reasons.push(json!({"reason":"blocked","worker":worker.id,"state":status}));
            }
        }
    }
    Ok(reasons)
}

pub(super) fn task_summary(store: &Store, task: &Task, live: &Live) -> Result<Value> {
    let workers = store.list_workers(Some(&task.id))?;
    let asks = open_asks(&store.read_project(&task.project_id, 0, None)?);
    let needs = task_reasons(&asks, &workers, live)?;
    let mut value = serde_json::to_value(task)?;
    value["filesDir"] = json!(store.task_files_dir(&task.id));
    value["workers"] = serde_json::to_value(&workers)?;
    value["needs_you"] = json!(needs);
    value["joinRecipe"] = json!(format!("tearoom task show --task {}", task.id));
    Ok(value)
}

/// A Task as `task list` prints it: the indexed row, a Worker summary, and
/// flags naming why it needs you — from Store rows, so listing never needs `hc`.
pub(super) fn task_row(task: &Task, asks: &[Value], workers: &[Worker]) -> Result<Value> {
    let mut value = serde_json::to_value(task)?;
    value["workers"] = json!({
        "active": workers.iter().filter(|w| w.state.active()).count(),
        "settled": workers.iter().filter(|w| !w.state.active()).count(),
    });
    value["needsYou"] = json!(task_reasons(asks, workers, &Live::off())?
        .iter()
        .map(|reason| reason["reason"].clone())
        .collect::<Vec<_>>());
    Ok(value)
}

pub(super) fn worker_summary(worker: &Worker, live: &Live) -> Result<Value> {
    let mut value = serde_json::to_value(worker)?;
    if live.is_on() {
        value["terminal"] = json!({"panel": worker.panel, "status": live.state(&worker.panel)?});
    }
    Ok(value)
}
