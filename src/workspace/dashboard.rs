//! Format-6 workspace read projection for the navigation rail and Home overview.
//! Store rows remain canonical; joins live-derived counts via `needs`.
use super::blocked_panels::{panel_activities, panel_error, panel_states};
use super::dashboard_cards::{bot_card, running_wakes_json, task_card};
use crate::collab::needs::{project_reasons, TaskThreads};
use crate::collab::{panel_name, project_open_asks, task_open_asks};
use crate::core::{Project, Task, Worker};
use crate::store::Store;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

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
        let cfg = crate::store::theme::update_theme_config(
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
            "theme": crate::store::theme::read_theme_config(root),
            "workerPolicy": crate::store::worker_policy::WorkerPolicy::default()
        }));
    }
    let store = cached_store(root)?;
    let bots = store.list_bots()?;
    let projects = store.list_projects(None)?;
    let tasks = store.list_tasks(None, None)?;
    let workers = store.list_workers(None)?;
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
            bot_card(
                &store,
                b,
                members,
                active,
                (&states, &activities),
                &mut direct_ids,
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let project_json = projects
        .iter()
        .map(|p| project_card(&store, p, (&tasks, &workers), (&states, &activities)))
        .collect::<Result<Vec<_>>>()?;
    let running_wakes = running_wakes_json(&store, &bots, &projects, &direct_ids)?;
    let service_err = service_error(store.root());
    Ok(json!({
        "initialized": true, "home": store.root(), "serviceError": service_err,
        "workspaceTags": tags, "workerPolicy": store.worker_policy()?,
        "theme": crate::store::theme::read_theme_config(store.root()),
        "bots": bot_json, "projects": project_json, "runningWakes": running_wakes
    }))
}

fn service_error(root: &Path) -> Option<String> {
    service_state_error(root).or_else(panel_error)
}

fn service_state_error(root: &Path) -> Option<String> {
    let state_path = crate::collab::service_dir()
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

fn project_card(
    store: &Store,
    project: &Project,
    rows: (&[Task], &[Worker]),
    panels: (&BTreeMap<String, String>, &BTreeMap<String, String>),
) -> Result<Value> {
    let (tasks, workers) = rows;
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
    let blocks = store.worker_block_states(workers)?;
    let threads = TaskThreads::with_worker_blocks(&blocks, chrono::Utc::now().timestamp_millis());
    let mut cards = Vec::with_capacity(own.len());
    for task in &own {
        let records = store.read_task(&task.id, 0, None)?;
        let task_asks = if task.status.is_closed() {
            Vec::new()
        } else {
            task_open_asks(&records)
        };
        for mut ask in task_asks.clone() {
            ask["task"] = json!(task.id);
            all_asks.push(ask);
        }
        cards.push(task_card(
            store, task, workers, &records, &task_asks, threads, panels,
        ));
    }
    let open_values = own
        .iter()
        .copied()
        .filter(|t| !t.status.is_closed())
        .cloned()
        .collect::<Vec<_>>();
    let active_workers = workers
        .iter()
        .filter(|w| w.state.active() && own.iter().any(|t| t.id == w.task_id))
        .count();
    let needs = project_reasons(
        &all_asks,
        &bot_panels,
        &mailboxes,
        &open_values,
        workers,
        threads,
        |panel| states.get(panel).map(String::as_str),
    );
    Ok(json!({
        "id": project.id, "number": project.number, "title": project.title,
        "description": project.description,
        "bots": project.bots, "created": project.created,
        "projectDir": store.project_dir(&project.id),
        "filesDir": store.project_files_dir(&project.id),
        "needsYou": needs,
        "joinRecipe": crate::collab::join_recipe(store.root(), project.number, &project.id),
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
    use crate::core::AppendRequest;
    use crate::store::wake_rows::WakeRunRow;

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
        let empty_bot = store.create_bot("Quiet", &["pi".into()]).unwrap();
        let _ = &empty_bot;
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
        let quiet_row = idle_snap["bots"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == "Quiet")
            .unwrap();
        let lead_row = idle_snap["bots"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == "Lead")
            .unwrap();
        assert!(quiet_row["lastActivityAt"].is_null());
        assert_eq!(lead_row["lastActivityAt"], ask_rec.at);
        assert_eq!(lead_row["openAskCount"], 1);
        assert_eq!(lead_row["openAsks"][0]["seq"], ask_rec.seq);
        assert_eq!(lead_row["openAsks"][0]["text"], "Ship release?");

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

        // Side session threads appear under `bots[0].threads` and stay out of `projects`.
        let side = store
            .create_bot_side_project(&bot.id, Some("Side QA"))
            .unwrap();
        let side_rec = store
            .append_project(
                &side.id,
                AppendRequest {
                    author: &bot.id,
                    content: &json!({
                        "text": "Confirm side fix?",
                        "mentions": ["owner"],
                        "ask": {"options": ["Yes"]}
                    })
                    .to_string(),
                    idempotency_key: "side-ask-1",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        let with_side = snapshot_json_at(dir.path()).unwrap();
        assert_eq!(with_side["projects"].as_array().unwrap().len(), 1);
        let lead_with_side = with_side["bots"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == "Lead")
            .unwrap();
        assert_eq!(lead_with_side["lastActivityAt"], side_rec.at);
        let threads = lead_with_side["threads"].as_array().unwrap();
        assert_eq!(threads.len(), 2);
        assert_eq!(threads[0]["kind"], "main");
        assert_eq!(threads[0]["openAskCount"], 1);
        assert_eq!(threads[1]["id"], side.id);
        assert_eq!(threads[1]["kind"], "side");
        assert_eq!(threads[1]["title"], "Side QA");
        assert_eq!(threads[1]["openAskCount"], 1);
        assert_eq!(lead_with_side["openAskCount"], 2);
    }

    #[test]
    fn delivered_and_canceled_tasks_are_excluded_from_needs_you() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let empty_bot = store.create_bot("Quiet", &["pi".into()]).unwrap();
        let _ = &empty_bot;
        let bot = store.create_bot("Lead", &["pi".into()]).unwrap();
        let project = store
            .create_project_with_description(
                "Alpha",
                "Primary release track",
                std::slice::from_ref(&bot.id),
            )
            .unwrap();
        let delivered = store
            .create_task(&project.id, "Delivered summary", "", &[])
            .unwrap();
        let canceled = store
            .create_task(&project.id, "Canceled ask", "", &[])
            .unwrap();
        let waiting = store
            .create_task(&project.id, "Open decision", "", &[])
            .unwrap();
        let mention = json!({
            "text": "Report for owner",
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
                        idempotency_key: &format!("note-{idx}"),
                        allow_runtime_author: false,
                    },
                )
                .unwrap();
        }
        store
            .transition_task(
                &delivered.id,
                crate::core::TaskStatus::Delivered,
                "Done",
                &bot.id,
                "",
            )
            .unwrap();
        store
            .transition_task(
                &canceled.id,
                crate::core::TaskStatus::Canceled,
                "Dropped",
                &bot.id,
                "",
            )
            .unwrap();
        store
            .transition_task(
                &waiting.id,
                crate::core::TaskStatus::Waiting,
                "Need approval",
                &bot.id,
                "",
            )
            .unwrap();

        let snap = snapshot_json_at(dir.path()).unwrap();
        let proj = &snap["projects"][0];
        assert_eq!(proj["description"], "Primary release track");
        assert_eq!(proj["counts"]["needsYou"], 1);
        assert_eq!(proj["needsYou"].as_array().unwrap().len(), 1);
        let cards = proj["tasks"].as_array().unwrap();
        let card_for = |id: &str| cards.iter().find(|c| c["id"] == id).unwrap();
        assert_eq!(card_for(&delivered.id)["needsYou"], json!([]));
        assert_eq!(card_for(&delivered.id)["openAsks"], json!([]));
        assert_eq!(card_for(&canceled.id)["needsYou"], json!([]));
        assert_eq!(card_for(&canceled.id)["openAsks"], json!([]));
        assert_eq!(
            card_for(&waiting.id)["needsYou"].as_array().unwrap().len(),
            1
        );
        assert_eq!(
            card_for(&waiting.id)["openAsks"].as_array().unwrap().len(),
            1
        );
    }

    #[test]
    fn project_card_applies_bot_worker_block_grace_and_post_input_escalation() {
        use crate::core::OWNER_AUTHOR;
        use crate::store::workers::WorkerSpawn;
        use chrono::{Duration, Utc};

        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        store.allow_all_worker_commands_for_tests();
        let bot = store.create_bot("Lead", &["mock".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        let task = store.create_task(&project.id, "Fix", "", &[]).unwrap();
        let worker = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["mock".into()],
                cwd: dir.path().display().to_string(),
                prompt: "fix".into(),
                caller_project_id: Some(project.id.clone()),
                caller_task_id: None,
                caller_bot_id: Some(bot.id.clone()),
                idempotency_key: "grace-1".into(),
            })
            .unwrap();
        assert!(store.claim_worker_launch(&worker.id).unwrap());
        store
            .set_worker_running(&worker.id, Some("t1"), Some(0), 1_000)
            .unwrap();
        assert!(store
            .record_worker_blocked(&worker.id, "blocked", 1, Some("Trust?"), None)
            .unwrap());

        let set_record_at = |record_type: &str, author: &str, secs_ago: i64| {
            let conn = rusqlite::Connection::open(dir.path().join("tearoom.sqlite")).unwrap();
            let at = (Utc::now() - Duration::seconds(secs_ago)).to_rfc3339();
            conn.execute(
                "UPDATE task_records SET at=?1
                 WHERE task_id=?2
                   AND json_extract(content, '$.type')=?3
                   AND author=?4",
                rusqlite::params![at, task.id, record_type, author],
            )
            .unwrap();
        };

        let tasks = store.list_tasks(None, None).unwrap();
        let workers = store.list_workers(None).unwrap();
        let mut states = BTreeMap::new();
        states.insert(worker.panel.clone(), "blocked".to_owned());
        let activities = BTreeMap::new();

        // 1. Fresh worker_blocked (< 45s): suppressed on both project & task cards.
        let card =
            project_card(&store, &project, (&tasks, &workers), (&states, &activities)).unwrap();
        assert_eq!(card["needsYou"], json!([]));
        assert_eq!(card["tasks"][0]["needsYou"], json!([]));

        // 2. Owner worker_input does not accelerate escalation while < 45s.
        store
            .record_worker_input(
                &worker.id,
                OWNER_AUTHOR,
                "keys",
                json!(["Enter"]),
                "blocked",
                "peek",
            )
            .unwrap();
        set_record_at("worker_input", OWNER_AUTHOR, 10);
        let card =
            project_card(&store, &project, (&tasks, &workers), (&states, &activities)).unwrap();
        assert_eq!(card["needsYou"], json!([]));

        // 3. Fresh Bot worker_input (< 5s): no flicker while terminal transitions.
        store
            .record_worker_input(
                &worker.id,
                &bot.id,
                "keys",
                json!(["Enter"]),
                "blocked",
                "trust",
            )
            .unwrap();
        let card =
            project_card(&store, &project, (&tasks, &workers), (&states, &activities)).unwrap();
        assert_eq!(card["needsYou"], json!([]));

        // 4. Bot worker_input >= 5s ago (while blocked < 45s): escalates immediately.
        set_record_at("worker_input", &bot.id, 6);
        let card =
            project_card(&store, &project, (&tasks, &workers), (&states, &activities)).unwrap();
        assert_eq!(
            card["needsYou"],
            json!([{"reason":"blocked","worker":worker.id,"state":"blocked"}])
        );
        assert_eq!(
            card["tasks"][0]["needsYou"],
            json!([{"reason":"blocked","worker":worker.id,"state":"blocked"}])
        );

        // 5. notify: "never" worker escalates immediately without waiting 45s.
        let quiet_worker = store
            .spawn_worker_with_meta(
                &WorkerSpawn {
                    task: task.id.clone(),
                    command: vec!["mock".into()],
                    cwd: dir.path().display().to_string(),
                    prompt: "quiet".into(),
                    caller_project_id: Some(project.id.clone()),
                    caller_task_id: None,
                    caller_bot_id: Some(bot.id.clone()),
                    idempotency_key: "quiet-1".into(),
                },
                Some("never"),
                None,
            )
            .unwrap();
        let workers = store.list_workers(None).unwrap();
        states.clear();
        states.insert(quiet_worker.panel.clone(), "blocked".to_owned());
        let card =
            project_card(&store, &project, (&tasks, &workers), (&states, &activities)).unwrap();
        assert_eq!(
            card["needsYou"],
            json!([{"reason":"blocked","worker":quiet_worker.id,"state":"blocked"}])
        );
    }
}
