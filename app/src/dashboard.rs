//! Format-6 workspace read projection for the desktop navigation rail.
//! Store rows remain canonical; this module only joins live-derived counts
//! through the shared `needs` projection.
use crate::blocked_panels::panel_states;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tearoom::collab::needs::{project_reasons, task_reasons};
use tearoom::collab::{panel_name, project_open_asks, task_open_asks};
use tearoom::core::{Project, Task, Worker};
use tearoom::store::Store;

#[tauri::command]
pub async fn workspace_snapshot() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| snapshot_json().map_err(|e| format!("{e:#}")))
        .await
        .map_err(|e| format!("workspace snapshot failed: {e}"))?
}

pub(crate) fn cached_store(root: &Path) -> Result<Store> {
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

pub(crate) fn snapshot_json() -> Result<Value> {
    let root = Store::workspace_root()?;
    if !root.join("tearoom.sqlite").is_file() {
        // A retired Format-4 workspace must surface the same refusal the CLI
        // gives, instead of posing as an empty workspace awaiting onboarding.
        Store::reject_retired(&root)?;
        return Ok(
            json!({"initialized": false, "home": root, "bots": [], "projects": [], "workspaceTags": []}),
        );
    }
    let store = cached_store(&root)?;
    let bots = store.list_bots()?;
    let projects = store.list_projects(None)?;
    let tasks = store.list_tasks(None, None)?;
    let workers = store.list_workers(None)?;
    let states = panel_states();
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
            let open_ask_count = match direct_id.as_deref() {
                Some(id) => project_open_asks(&store.read_project(id, 0, None)?).len(),
                None => 0,
            };
            let status = direct_id
                .as_deref()
                .and_then(|did| panel_name(store.root(), did, &b.id).ok())
                .and_then(|panel| states.get(&panel).cloned());
            Ok(json!({
                "id": b.id,
                "name": b.name,
                "command": b.command,
                "home": store.bot_home_dir(&b.id),
                "projectCount": members,
                "activeCount": active,
                "directProjectId": direct_id,
                "openAskCount": open_ask_count,
                "status": status,
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    let project_json = projects
        .iter()
        .map(|p| project_card(&store, p, &tasks, &workers, &states))
        .collect::<Result<Vec<_>>>()?;
    Ok(
        json!({"initialized": true, "home": store.root(), "workspaceTags": tags, "bots": bot_json, "projects": project_json}),
    )
}

fn project_card(
    store: &Store,
    project: &Project,
    tasks: &[Task],
    workers: &[Worker],
    states: &BTreeMap<String, String>,
) -> Result<Value> {
    let own = tasks
        .iter()
        .filter(|t| t.project_id == project.id)
        .collect::<Vec<_>>();
    let asks = project_open_asks(&store.read_project(&project.id, 0, None)?);
    let mailboxes = store.bot_mailboxes(Some(&project.id))?;
    let bot_panels = project
        .bots
        .iter()
        .map(|bot| Ok((bot.clone(), panel_name(store.root(), &project.id, bot)?)))
        .collect::<Result<Vec<_>>>()?;
    let mut all_asks = asks;
    let mut cards = Vec::with_capacity(own.len());
    for task in &own {
        let task_asks = task_open_asks(&store.read_task(&task.id, 0, None)?);
        for mut ask in task_asks.clone() {
            ask["task"] = json!(task.id);
            all_asks.push(ask);
        }
        cards.push(task_card(store, task, workers, &task_asks, states));
    }
    let own_values = own.iter().copied().cloned().collect::<Vec<_>>();
    let needs = project_reasons(
        &all_asks,
        &bot_panels,
        &mailboxes,
        &own_values,
        workers,
        |panel| states.get(panel).map(String::as_str),
    );
    Ok(
        json!({"id": project.id, "number": project.number, "title": project.title, "bots": project.bots, "created": project.created, "filesDir": store.project_files_dir(&project.id), "needsYou": needs, "counts": {"needsYou": needs.len(), "todo": own.iter().filter(|t| t.status.as_str()=="todo").count(), "inProgress": own.iter().filter(|t| t.status.as_str()=="in_progress").count(), "waiting": own.iter().filter(|t| t.status.as_str()=="waiting").count(), "delivered": own.iter().filter(|t| t.status.as_str()=="delivered").count(), "canceled": own.iter().filter(|t| t.status.as_str()=="canceled").count()}, "tasks": cards}),
    )
}

fn task_card(
    store: &Store,
    task: &Task,
    workers: &[Worker],
    asks: &[Value],
    states: &BTreeMap<String, String>,
) -> Value {
    let own = workers
        .iter()
        .filter(|w| w.task_id == task.id)
        .cloned()
        .collect::<Vec<_>>();
    let needs = task_reasons(asks, &own, |panel| states.get(panel).map(String::as_str));
    json!({"id": task.id, "number": task.number, "projectId": task.project_id, "title": task.title, "description": task.description, "status": task.status, "statusNote": task.status_note, "tags": task.tags, "assignees": task.assignees, "openAsks": asks, "created": task.created, "updated": task.updated, "filesDir": store.task_files_dir(&task.id), "workers": {"active": own.iter().filter(|w| w.state.active()).count(), "settled": own.iter().filter(|w| !w.state.active()).count()}, "needsYou": needs})
}
