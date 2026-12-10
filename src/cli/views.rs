//! Read-side projections behind `show` and `list`: what a Project, Task, or
//! Worker holds and what in it needs you. Everything here is derived when it
//! is printed — from Store rows and, when asked, one live `hc` observation —
//! and nothing is stored.
use super::hc_runtime;
use crate::collab::dispatch::open_wake_entries;
use crate::collab::needs::{project_reasons, task_reasons, TaskThreads};
use crate::collab::runtime::{HcRuntime, PanelStatus, Runtime};
use crate::collab::{join_recipe, project_open_asks, task_join_recipe, task_open_asks};
use crate::collab::{panel_name, task_panel_name};
use crate::core::{Project, Task, Worker};
use crate::store::task_knocks::TaskBotMailbox;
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
    let task_mailboxes = store.task_bot_mailboxes(None)?;
    let task_panels = task_bot_panels(store, &tasks, &task_mailboxes)?;
    if live.is_on() {
        for (_, _, panel) in &task_panels {
            live.state(panel)?;
        }
    }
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
    let mut all_asks = asks.clone();
    for task in &tasks {
        for mut ask in task_open_asks(&store.read_task(&task.id, 0, None)?) {
            ask["task"] = json!(task.id);
            all_asks.push(ask);
        }
    }
    let needs_you = project_reasons(
        &all_asks,
        &bot_panels,
        &mailboxes,
        &tasks,
        workers,
        TaskThreads {
            panels: &task_panels,
            mailboxes: &task_mailboxes,
        },
        live.panel_state(),
    );
    Ok(json!({
        "id": project.id,
        "number": project.number,
        "title": project.title,
        "bots": project.bots,
        "directBotId": project.direct_bot_id,
        "created": project.created,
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
    let task_mailboxes = store.task_bot_mailboxes(None)?;
    let bot_panels = project
        .bots
        .iter()
        .map(|bot| Ok((bot.clone(), panel_name(store.root(), &project.id, bot)?)))
        .collect::<Result<Vec<_>>>()?;
    let mut all_asks = asks;
    for task in &tasks {
        for mut ask in task_open_asks(&store.read_task(&task.id, 0, None)?) {
            ask["task"] = json!(task.id);
            all_asks.push(ask);
        }
    }
    let needs = project_reasons(
        &all_asks,
        &bot_panels,
        &mailboxes,
        &tasks,
        workers,
        TaskThreads {
            panels: &[],
            mailboxes: &task_mailboxes,
        },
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
    let task_asks = task_open_asks(&store.read_task(&task.id, 0, None)?);
    let mailboxes = store.task_bot_mailboxes(Some(&task.id))?;
    live.require_observed(&workers)?;
    let mut bots = task.assignees.clone();
    for mailbox in &mailboxes {
        if !bots.contains(&mailbox.bot_id) {
            bots.push(mailbox.bot_id.clone());
        }
    }
    let mut sessions = Vec::with_capacity(bots.len());
    let mut task_panels = Vec::with_capacity(bots.len());
    for bot in bots {
        let mailbox = mailboxes.iter().find(|row| row.bot_id == bot);
        let panel = task_panel_name(store.root(), &task.id, &bot)?;
        let status = live.state(&panel)?;
        sessions.push(json!({
            "bot": bot,
            "panel": panel,
            "status": status,
            "unread": mailbox.map_or(0, |row| row.unread),
            "inFlight": mailbox.is_some_and(|row| row.in_flight),
            "knockRetries": mailbox.map_or(0, |row| row.knock_retries),
            "attention": mailbox.map_or("", |row| row.attention.as_str()),
        }));
        task_panels.push((task.id.clone(), bot, panel));
    }
    let needs = task_reasons(
        &task_asks,
        &workers,
        TaskThreads {
            panels: &task_panels,
            mailboxes: &mailboxes,
        },
        live.panel_state(),
    );
    let mut value = serde_json::to_value(task)?;
    let ws = store.task_workspace_dir(task);
    value["workspaceDir"] = json!(&ws);
    if let Some(branch) = crate::store::task_workspace::git_branch(&ws) {
        value["workspaceBranch"] = json!(branch);
    }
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
    mailboxes: &[TaskBotMailbox],
) -> Result<Value> {
    let own_mailboxes: Vec<_> = mailboxes
        .iter()
        .filter(|m| m.task_id == task.id)
        .cloned()
        .collect();
    let mut value = serde_json::to_value(task)?;
    value["workspaceDir"] = json!(store.task_workspace_dir(task));
    value["workers"] = json!({
        "active": workers.iter().filter(|w| w.state.active()).count(),
        "settled": workers.iter().filter(|w| !w.state.active()).count(),
    });
    value["needsYou"] = json!(task_reasons(
        asks,
        workers,
        TaskThreads {
            panels: &[],
            mailboxes: &own_mailboxes,
        },
        unobserved,
    )
    .iter()
    .map(|reason| reason["reason"].clone())
    .collect::<Vec<_>>());
    Ok(value)
}

fn task_bot_panels(
    store: &Store,
    tasks: &[Task],
    mailboxes: &[TaskBotMailbox],
) -> Result<Vec<(String, String, String)>> {
    let mut out = Vec::new();
    for task in tasks {
        let mut bots = task.assignees.clone();
        for mailbox in mailboxes.iter().filter(|m| m.task_id == task.id) {
            if !bots.contains(&mailbox.bot_id) {
                bots.push(mailbox.bot_id.clone());
            }
        }
        for bot in bots {
            let panel = task_panel_name(store.root(), &task.id, &bot)?;
            out.push((task.id.clone(), bot, panel));
        }
    }
    Ok(out)
}

pub(super) fn worker_summary(worker: &Worker, live: &Live) -> Result<Value> {
    let mut value = serde_json::to_value(worker)?;
    if live.is_on() {
        value["terminal"] = json!({"panel": worker.panel, "status": live.state(&worker.panel)?});
    }
    Ok(value)
}
