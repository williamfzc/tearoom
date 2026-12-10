//! Format-6 workspace read projection for the navigation rail and Home overview.
//! Store rows remain canonical; joins live-derived counts via `needs`.
use super::blocked_panels::{panel_activities, panel_error, panel_states};
use super::dashboard_cards::{running_wakes_json, task_card};
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tearoom::collab::needs::{project_reasons, TaskThreads};
use tearoom::collab::{panel_name, project_open_asks, task_open_asks, task_panel_name};
use tearoom::core::{Project, Task, Worker};
use tearoom::store::task_knocks::TaskBotMailbox;
use tearoom::store::Store;

pub async fn workspace_snapshot() -> Result<Value, String> {
    tokio::task::spawn_blocking(|| snapshot_json().map_err(|e| format!("{e:#}")))
        .await
        .map_err(|e| format!("workspace snapshot failed: {e}"))?
}

pub async fn theme_update(
    appearance: Option<String>,
    theme: Option<String>,
) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        let root = Store::workspace_root()?;
        let cfg = tearoom::store::theme::update_theme_config(
            &root,
            appearance.as_deref(),
            theme.as_deref(),
        )?;
        serde_json::to_value(cfg).map_err(anyhow::Error::from)
    })
    .await
    .map_err(|e| format!("theme update failed: {e}"))?
    .map_err(|e| format!("{e:#}"))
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
    snapshot_json_at(&root)
}

pub(crate) fn snapshot_json_at(root: &Path) -> Result<Value> {
    if !root.join("tearoom.sqlite").is_file() {
        // A retired Format-4 workspace must surface the same refusal the CLI
        // gives, instead of posing as an empty workspace awaiting onboarding.
        Store::reject_retired(root)?;
        return Ok(json!({
            "initialized": false, "home": root, "serviceError": null,
            "bots": [], "projects": [], "runningWakes": [],
            "workspaceTags": [],
            "theme": tearoom::store::theme::read_theme_config(root),
            "workerPolicy": tearoom::store::worker_policy::WorkerPolicy::default()
        }));
    }
    let store = cached_store(root)?;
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
    let mut direct_ids = BTreeMap::new();
    let bot_json = bots
        .iter()
        .map(|b| {
            let members = projects.iter().filter(|p| p.bots.contains(&b.id)).count();
            let active = workers
                .iter()
                .filter(|w| w.caller_bot_id.as_deref() == Some(b.id.as_str()) && w.state.active())
                .count();
            let direct_id = store.bot_direct_project(&b.id).ok().flatten();
            if let Some(ref did) = direct_id {
                direct_ids.insert(did.clone(), b.id.clone());
            }
            let mailbox = direct_id
                .as_deref()
                .and_then(|did| store.bot_mailboxes(Some(did)).ok())
                .and_then(|rows| rows.into_iter().find(|row| row.bot_id == b.id));
            let panel = direct_id
                .as_deref()
                .and_then(|did| panel_name(store.root(), did, &b.id).ok());
            let open_asks = match direct_id.as_deref() {
                Some(id) => project_open_asks(&store.read_project(id, 0, None)?),
                None => Vec::new(),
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
                "openAskCount": open_asks.len(),
                "openAsks": open_asks,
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
    let running_wakes = running_wakes_json(&store, &bots, &projects, &direct_ids)?;
    let service_err = service_error(store.root());
    Ok(json!({
        "initialized": true, "home": store.root(), "serviceError": service_err,
        "workspaceTags": tags, "workerPolicy": store.worker_policy()?,
        "theme": tearoom::store::theme::read_theme_config(store.root()),
        "bots": bot_json, "projects": project_json, "runningWakes": running_wakes
    }))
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
    Ok(json!({
        "id": project.id, "number": project.number, "title": project.title,
        "bots": project.bots, "created": project.created,
        "filesDir": store.project_files_dir(&project.id),
        "needsYou": needs,
        "joinRecipe": tearoom::collab::join_recipe(store.root(), project.number, &project.id),
        "counts": {
            "needsYou": needs.len(), "activeWorkers": active_workers,
            "todo": own.iter().filter(|t| t.status.as_str() == "todo").count(),
            "inProgress": own.iter().filter(|t| t.status.as_str() == "in_progress").count(),
            "waiting": own.iter().filter(|t| t.status.as_str() == "waiting").count(),
            "delivered": own.iter().filter(|t| t.status.as_str() == "delivered").count(),
            "canceled": own.iter().filter(|t| t.status.as_str() == "canceled").count(),
        },
        "tasks": cards,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tearoom::core::AppendRequest;
    use tearoom::store::wake_rows::WakeRunRow;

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

    #[test]
    fn snapshot_exposes_bot_open_asks_and_running_wakes() {
        let dir = tempfile::tempdir().unwrap();
        let empty = snapshot_json_at(dir.path()).unwrap();
        assert_eq!(empty["initialized"], false);
        assert_eq!(empty["runningWakes"], json!([]));
        assert_eq!(empty["theme"]["appearance"], "system");
        assert_eq!(empty["theme"]["theme"], "celadon");

        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Lead", &["pi".into()]).unwrap();
        let direct_id = store.bot_direct_project(&bot.id).unwrap().unwrap();
        let ask_rec = store
            .append_project(
                &direct_id,
                AppendRequest {
                    author: &bot.id,
                    content: &json!({
                        "text": "Ship release?",
                        "mentions": ["owner"],
                        "ask": {"options": ["Yes", "No"]}
                    })
                    .to_string(),
                    idempotency_key: "ask-1",
                    allow_runtime_author: false,
                },
            )
            .unwrap();

        let idle_snap = snapshot_json_at(dir.path()).unwrap();
        assert_eq!(idle_snap["runningWakes"], json!([]));
        assert_eq!(idle_snap["bots"][0]["openAskCount"], 1);
        assert_eq!(idle_snap["bots"][0]["openAsks"][0]["seq"], ask_rec.seq);
        assert_eq!(idle_snap["bots"][0]["openAsks"][0]["text"], "Ship release?");

        let project = store
            .create_project("Alpha", std::slice::from_ref(&bot.id))
            .unwrap();
        let wake_rec = store
            .append_project(
                &project.id,
                AppendRequest {
                    author: "owner",
                    content: &json!({
                        "text": "Nightly checks",
                        "wake": {
                            "every": 600,
                            "worker": {"command": ["pi"], "prompt": "Run checks", "notify": "on_failure"}
                        }
                    })
                    .to_string(),
                    idempotency_key: "wake-1",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        store
            .insert_wake_run(&WakeRunRow {
                project_id: project.id.clone(),
                wake_seq: wake_rec.seq,
                occurrence: 0,
                name: "tr-w-1".into(),
                started_ms: 42_000,
                finished_ms: None,
                exit_code: None,
                signal: None,
                timed_out: false,
                settled: None,
                refusal: None,
            })
            .unwrap();

        let active_snap = snapshot_json_at(dir.path()).unwrap();
        let wakes = active_snap["runningWakes"].as_array().unwrap();
        assert_eq!(wakes.len(), 1);
        assert_eq!(wakes[0]["projectId"], project.id);
        assert_eq!(wakes[0]["projectTitle"], "Alpha");
        assert_eq!(wakes[0]["seq"], wake_rec.seq);
        assert_eq!(wakes[0]["occurrence"], 0);
        assert_eq!(wakes[0]["text"], "Nightly checks");
        assert_eq!(wakes[0]["startedMs"], 42_000);
        assert_eq!(wakes[0]["kind"], "worker");
    }
}
