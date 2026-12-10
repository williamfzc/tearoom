//! Format-6 workspace read projection for the navigation rail.
//! Store rows remain canonical; joins live-derived counts via `needs`.
use super::blocked_panels::{panel_activities, panel_error, panel_states};
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tearoom::collab::needs::{project_reasons, task_reasons, TaskThreads};
use tearoom::collab::{panel_name, project_open_asks, task_open_asks, task_panel_name};
use tearoom::core::{Project, Task, Worker};
use tearoom::store::task_knocks::TaskBotMailbox;
use tearoom::store::Store;

pub async fn workspace_snapshot() -> Result<Value, String> {
    tokio::task::spawn_blocking(|| snapshot_json().map_err(|e| format!("{e:#}")))
        .await
        .map_err(|e| format!("workspace snapshot failed: {e}"))?
}

pub fn cached_store(root: &Path) -> Result<Store> {
    static CACHE: OnceLock<Mutex<Option<(PathBuf, u64, Store)>>> = OnceLock::new();
    let path = root.join("tearoom.sqlite");
    let inode = file_identity(&path);
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((cached_root, cached_inode, store)) = guard.as_ref() {
        if cached_root == root && inode != 0 && *cached_inode == inode {
            return Ok(store.clone());
        }
    }
    let store = Store::open(root)?;
    *guard = Some((root.to_path_buf(), file_identity(&path), store.clone()));
    Ok(store)
}

#[cfg(unix)]
fn file_identity(path: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).map(|m| m.ino()).unwrap_or(0)
}
#[cfg(not(unix))]
fn file_identity(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

pub fn snapshot_json() -> Result<Value> {
    let root = Store::workspace_root()?;
    if !root.join("tearoom.sqlite").is_file() {
        // A retired Format-4 workspace must surface the same refusal the CLI
        // gives, instead of posing as an empty workspace awaiting onboarding.
        Store::reject_retired(&root)?;
        return Ok(
            json!({"initialized": false, "home": root, "serviceError": null, "bots": [], "projects": [], "workspaceTags": [], "workerPolicy": tearoom::store::worker_policy::WorkerPolicy::default()}),
        );
    }
    let store = cached_store(&root)?;
    let bots = store.list_bots()?;
    let projects = store.list_projects(None)?;
    let tasks = store.list_tasks(None, None)?;
    let workers = store.list_workers(None)?;
    let task_mailboxes = store.task_bot_mailboxes(None)?;
    let states = panel_states();
    let activities = panel_activities();
    let tags = tasks
        .iter()
        .flat_map(|t| t.tags.iter())
        .cloned()
        .collect::<BTreeSet<_>>();
    let bot_json = bots
        .iter()
        .map(|b| {
            let members = projects.iter().filter(|p| p.bots.contains(&b.id)).count();
            let active = workers
                .iter()
                .filter(|w| w.caller_bot_id.as_deref() == Some(b.id.as_str()) && w.state.active())
                .count();
            let direct_id = store.bot_direct_project(&b.id).ok().flatten();
            let mailbox = direct_id
                .as_deref()
                .and_then(|did| store.bot_mailboxes(Some(did)).ok())
                .and_then(|rows| rows.into_iter().find(|row| row.bot_id == b.id));
            let panel = direct_id
                .as_deref()
                .and_then(|did| panel_name(store.root(), did, &b.id).ok());
            let open_ask_count = match direct_id.as_deref() {
                Some(id) => project_open_asks(&store.read_project(id, 0, None)?).len(),
                None => 0,
            };
            let status = panel.as_deref().and_then(|p| states.get(p).cloned());
            let activity = panel.as_deref().and_then(|p| activities.get(p).cloned());
            Ok(json!({
                "id": b.id,
                "name": b.name,
                "command": b.command,
                "home": store.bot_home_dir(&b.id),
                "projectCount": members,
                "activeCount": active,
                "directProjectId": direct_id,
                "openAskCount": open_ask_count,
                "unread": mailbox.as_ref().map_or(0, |m| m.unread),
                "attention": mailbox.as_ref().map_or("", |m| m.attention.as_str()),
                "status": status,
                "activity": activity,
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    let project_json = projects
        .iter()
        .map(|p| {
            project_card(
                &store,
                p,
                (&tasks, &workers, &task_mailboxes),
                (&states, &activities),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let service_err = service_error(store.root());
    Ok(
        json!({"initialized": true, "home": store.root(), "serviceError": service_err, "workspaceTags": tags, "workerPolicy": store.worker_policy()?, "bots": bot_json, "projects": project_json}),
    )
}

fn service_error(root: &Path) -> Option<String> {
    service_state_error(root).or_else(panel_error)
}

fn service_state_error(root: &Path) -> Option<String> {
    let state_path = tearoom::collab::service_dir()
        .ok()?
        .join("service-state.json");
    let state: Value = serde_json::from_slice(&std::fs::read(state_path).ok()?).ok()?;
    let ws_root = state["workspace"]["root"].as_str()?;
    let same = std::fs::canonicalize(ws_root).ok()? == std::fs::canonicalize(root).ok()?;
    if !same {
        return None;
    }
    state["workspace"]["error"]
        .as_str()
        .map(str::trim)
        .filter(|err| !err.is_empty())
        .map(str::to_owned)
}

pub(crate) fn task_bot_panels(
    root: &Path,
    tasks: &[Task],
    mailboxes: &[TaskBotMailbox],
) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for task in tasks {
        let mut bots = task.assignees.clone();
        for mailbox in mailboxes.iter().filter(|m| m.task_id == task.id) {
            if !bots.contains(&mailbox.bot_id) {
                bots.push(mailbox.bot_id.clone());
            }
        }
        for bot in bots {
            if let Ok(panel) = task_panel_name(root, &task.id, &bot) {
                out.push((task.id.clone(), bot, panel));
            }
        }
    }
    out
}

fn project_card(
    store: &Store,
    project: &Project,
    rows: (&[Task], &[Worker], &[TaskBotMailbox]),
    panels: (&BTreeMap<String, String>, &BTreeMap<String, String>),
) -> Result<Value> {
    let (tasks, workers, task_mailboxes) = rows;
    let states = panels.0;
    let own: Vec<_> = tasks
        .iter()
        .filter(|t| t.project_id == project.id)
        .collect();
    let asks = project_open_asks(&store.read_project(&project.id, 0, None)?);
    let mailboxes = store.bot_mailboxes(Some(&project.id))?;
    let bot_panels = project
        .bots
        .iter()
        .map(|bot| Ok((bot.clone(), panel_name(store.root(), &project.id, bot)?)))
        .collect::<Result<Vec<_>>>()?;
    let mut all_asks = asks;
    let mut cards = Vec::with_capacity(own.len());
    let mut task_panels = Vec::new();
    for task in &own {
        let records = store.read_task(&task.id, 0, None)?;
        let task_asks = task_open_asks(&records);
        for mut ask in task_asks.clone() {
            ask["task"] = json!(task.id);
            all_asks.push(ask);
        }
        let own_mailboxes: Vec<_> = task_mailboxes
            .iter()
            .filter(|m| m.task_id == task.id)
            .cloned()
            .collect();
        let own_panels = task_bot_panels(store.root(), std::slice::from_ref(*task), &own_mailboxes);
        let threads = TaskThreads {
            panels: &own_panels,
            mailboxes: &own_mailboxes,
        };
        cards.push(task_card(
            store, task, workers, &records, &task_asks, threads, panels,
        ));
        task_panels.extend(own_panels);
    }
    let own_values = own.iter().copied().cloned().collect::<Vec<_>>();
    let active_workers = workers
        .iter()
        .filter(|w| w.state.active() && own.iter().any(|t| t.id == w.task_id))
        .count();
    let threads = TaskThreads {
        panels: &task_panels,
        mailboxes: task_mailboxes,
    };
    let needs = project_reasons(
        &all_asks,
        &bot_panels,
        &mailboxes,
        &own_values,
        workers,
        threads,
        |panel| states.get(panel).map(String::as_str),
    );
    Ok(
        json!({"id": project.id, "number": project.number, "title": project.title, "bots": project.bots, "created": project.created, "filesDir": store.project_files_dir(&project.id), "needsYou": needs, "joinRecipe": tearoom::collab::join_recipe(store.root(), project.number, &project.id), "counts": {"needsYou": needs.len(), "activeWorkers": active_workers, "todo": own.iter().filter(|t| t.status.as_str()=="todo").count(), "inProgress": own.iter().filter(|t| t.status.as_str()=="in_progress").count(), "waiting": own.iter().filter(|t| t.status.as_str()=="waiting").count(), "delivered": own.iter().filter(|t| t.status.as_str()=="delivered").count(), "canceled": own.iter().filter(|t| t.status.as_str()=="canceled").count()}, "tasks": cards}),
    )
}

fn task_card(
    store: &Store,
    task: &Task,
    workers: &[Worker],
    records: &[tearoom::core::Record],
    asks: &[Value],
    threads: TaskThreads<'_>,
    panels: (&BTreeMap<String, String>, &BTreeMap<String, String>),
) -> Value {
    let (states, activities) = panels;
    let own = workers
        .iter()
        .filter(|w| w.task_id == task.id)
        .cloned()
        .collect::<Vec<_>>();
    json!({"id": task.id, "number": task.number, "projectId": task.project_id, "title": task.title, "description": task.description, "status": task.status, "statusNote": task.status_note, "tags": task.tags, "assignees": task.assignees, "openAsks": asks, "created": task.created, "updated": task.updated, "filesDir": store.task_files_dir(&task.id), "joinRecipe": tearoom::collab::task_join_recipe(store.root(), task.number, &task.id), "workers": {"active": own.iter().filter(|w| w.state.active()).count(), "settled": own.len() - own.iter().filter(|w| w.state.active()).count(), "pending": own.iter().filter(|w| w.state.as_str() == "pending").count(), "launching": own.iter().filter(|w| w.state.as_str() == "launching").count(), "running": own.iter().filter(|w| w.state.as_str() == "running").count()}, "botThreads": {"working": working_panel_count(threads, states)}, "latestActivity": latest_task_activity(&own, records, activities), "needsYou": task_reasons(asks, &own, threads, |panel| states.get(panel).map(String::as_str))})
}

/// Panels observed as `working`; unknown panels count as silent (same rule as `Needs you`).
fn working_panel_count(threads: TaskThreads<'_>, states: &BTreeMap<String, String>) -> usize {
    threads
        .panels
        .iter()
        .filter(|(_, _, p)| states.get(p).is_some_and(|s| s == "working"))
        .count()
}

fn latest_task_activity(
    workers: &[Worker],
    records: &[tearoom::core::Record],
    activities: &BTreeMap<String, String>,
) -> Value {
    if let Some(w) = workers.iter().rev().find(|w| w.state.active()) {
        let agent = w
            .command
            .first()
            .and_then(|c| std::path::Path::new(c).file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("worker");
        let text = activities.get(&w.panel).cloned().unwrap_or_default();
        return json!({"kind": "worker_active", "agent": agent, "text": text, "startedMs": w.started_ms, "state": w.state});
    }
    let Some(rec) = records.last() else {
        return Value::Null;
    };
    let val = serde_json::from_str::<Value>(rec.content.get()).unwrap_or(Value::Null);
    let kind = val["type"].as_str().unwrap_or("note");
    let raw = match kind {
        "worker_done" => val["text"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Worker {}", val["ending"].as_str().unwrap_or("settled"))),
        "worker_spawn" => val["prompt"].as_str().unwrap_or("").to_owned(),
        "task_created" => format!("Created {}", val["title"].as_str().unwrap_or("")),
        _ => val["text"].as_str().unwrap_or("").to_owned(),
    };
    let first_line = raw
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    json!({"kind": kind, "author": rec.author, "text": first_line, "at": rec.at})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn working_panel_count_reads_observed_working_states_only() {
        let panels = vec![
            ("t1".to_owned(), "b1".to_owned(), "p1".to_owned()),
            ("t1".to_owned(), "b2".to_owned(), "p2".to_owned()),
            ("t1".to_owned(), "b3".to_owned(), "p3".to_owned()),
        ];
        let states = BTreeMap::from([
            ("p1".to_owned(), "working".to_owned()),
            ("p2".to_owned(), "blocked".to_owned()),
        ]);
        let threads = TaskThreads {
            panels: &panels,
            mailboxes: &[],
        };
        assert_eq!(working_panel_count(threads, &states), 1);
    }

    #[test]
    fn service_state_error_matches_current_workspace_only() {
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path().join("ws");
        let other = dir.path().join("other");
        let svc = dir.path().join("svc");
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::create_dir_all(&svc).unwrap();
        let prev = std::env::var_os("TEAROOM_SERVICE_DIR");
        std::env::set_var("TEAROOM_SERVICE_DIR", &svc);
        std::fs::write(
            svc.join("service-state.json"),
            json!({
                "workspace": {
                    "root": ws,
                    "error": "workspace pump delayed: hc offline"
                }
            })
            .to_string(),
        )
        .unwrap();
        let matched = service_state_error(&ws);
        let mismatched = service_state_error(&other);
        match prev {
            Some(v) => std::env::set_var("TEAROOM_SERVICE_DIR", v),
            None => std::env::remove_var("TEAROOM_SERVICE_DIR"),
        }
        assert_eq!(
            matched.as_deref(),
            Some("workspace pump delayed: hc offline")
        );
        assert!(mismatched.is_none());
    }
}
