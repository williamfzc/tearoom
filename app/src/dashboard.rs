//! The dashboard aggregate: the task list and explicitly registered projects,
//! with their Rooms, Roles, and latest activity.

use anyhow::Result;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tearoom::store::Store;
use tearoom::tasks;

use crate::task_directory;
use crate::workspace::{load_known, open_exact, recent_projects, recent_repositories};
/// The task catalog and explicitly registered workspaces, ordered by activity.
pub fn workspaces_json(config_path: &Path) -> Result<Value> {
    let roots = load_known(config_path);
    let recent = recent_projects(config_path, &roots);
    let task_root = tasks::root()?;
    let catalog = tasks::open()?;
    // One best-effort runtime observation for the whole rail, without starting hc.
    let attention_panels = if roots.is_empty() && catalog.is_none() {
        HashSet::new()
    } else {
        attention_panels()
    };
    let detected = crate::agent_discovery::probe_configs();
    let mut workspaces: Vec<Value> = roots
        .iter()
        .filter(|root| **root != task_root)
        .filter_map(|root| workspace_json_with_attention(root, &attention_panels, &detected).ok())
        .collect();
    workspaces.sort_by_key(|workspace| std::cmp::Reverse(activity(workspace)));
    let task_workspace = match catalog {
        Some(store) => workspace_value(&task_root, &store, &attention_panels, &detected)?,
        None => {
            json!({ "root": task_root.display().to_string(), "name": "Tasks", "rooms": [], "roleOptions": [] })
        }
    };

    let actor = ["TEAROOM_ACTOR", "USER", "LOGNAME"]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok())
        .map(|value| value.trim().to_owned())
        .find(|value| !value.is_empty())
        .unwrap_or_else(|| "me".into());
    Ok(json!({
        "actor": actor,
        "workspaces": workspaces,
        "taskWorkspace": task_workspace,
        "recentProjects": recent,
        "recentRepositories": recent_repositories(config_path),
    }))
}

fn activity(workspace: &Value) -> String {
    workspace["rooms"]
        .as_array()
        .and_then(|rooms| {
            rooms
                .iter()
                .filter_map(|room| room["last"]["at"].as_str())
                .max()
                .map(str::to_owned)
        })
        .unwrap_or_default()
}
/// One workspace's dashboard entry: its rooms with roles and last activity.
pub fn workspace_json(root: &Path) -> Result<Value> {
    let detected = crate::agent_discovery::probe_configs();
    workspace_json_with_attention(root, &HashSet::new(), &detected)
}

fn workspace_json_with_attention(
    root: &Path,
    attention_panels: &HashSet<String>,
    detected: &[crate::agent_discovery::DetectedAgent],
) -> Result<Value> {
    let store = open_exact(root)?;
    workspace_value(root, &store, attention_panels, detected)
}

fn workspace_value(
    root: &Path,
    store: &Store,
    attention_panels: &HashSet<String>,
    detected: &[crate::agent_discovery::DetectedAgent],
) -> Result<Value> {
    let config = tearoom::collab::Config::load(store.root())?;
    let dispatch = tearoom::collab::state::DispatchState::load(store.root()).ok();
    let catalog = tasks::is_catalog(store);
    let rooms: Vec<Value> = store
        .rooms()?
        .into_iter()
        .map(|room| {
            room_value(
                store,
                &config,
                dispatch.as_ref(),
                &room,
                attention_panels,
                catalog,
            )
        })
        .collect();
    let name = if catalog {
        "Tasks".to_owned()
    } else {
        workspace_name(root)
    };
    let role_options: Vec<Value> = config
        .roles
        .iter()
        .map(|(name, role)| {
            crate::agent_discovery::role_option_json(name, role, detected, catalog.then_some(store))
        })
        .collect();
    Ok(json!({
        "root": root.display().to_string(),
        "name": name,
        "rooms": rooms,
        "roleOptions": role_options,
    }))
}

fn workspace_name(root: &Path) -> String {
    match (root.parent(), root.file_name()) {
        (Some(parent), Some(base))
            if parent
                != std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .as_deref()
                    .unwrap_or(Path::new("")) =>
        {
            format!(
                "{}/{}",
                parent
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                base.to_string_lossy()
            )
        }
        (Some(_), Some(base)) => base.to_string_lossy().into_owned(),
        _ => root.display().to_string(),
    }
}

/// The complete dashboard shape for one Room, used after CLI creation too.
pub fn room_json(root: &Path, id: &str) -> Result<Value> {
    let store = Store::open(root)?;
    let config = tearoom::collab::Config::load(store.root())?;
    let dispatch = tearoom::collab::state::DispatchState::load(store.root()).ok();
    let room = store
        .rooms()?
        .into_iter()
        .find(|room| room.id == id)
        .ok_or_else(|| anyhow::anyhow!("room {id:?}: not found"))?;
    Ok(room_value(
        &store,
        &config,
        dispatch.as_ref(),
        &room,
        &HashSet::new(),
        tasks::is_catalog(&store),
    ))
}

fn room_value(
    store: &Store,
    config: &tearoom::collab::Config,
    dispatch: Option<&tearoom::collab::state::DispatchState>,
    room: &tearoom::core::Room,
    attention_panels: &HashSet<String>,
    catalog: bool,
) -> Value {
    let binding = config.rooms.get(&room.id);
    let roles = binding
        .map(|binding| binding.roles.clone())
        .unwrap_or_default();
    let coordinator = binding.and_then(|binding| binding.effective_mediator());
    let (last, outcome, progress, handoff) = match store.read(&room.id, 0) {
        Ok(records) => {
            let last = records.last().map_or(Value::Null, |record| {
                json!({
                    "author": record.author,
                    "text": tearoom::collab::preview_text(&record.content),
                    "at": record.at,
                })
            });
            let (progress, delivery) =
                tearoom::collab::progress::room_progress_with_delivery(&records);
            let outcome = delivery.map_or(Value::Null, |record| {
                    let content = serde_json::from_str::<Value>(record.content.get()).unwrap_or_default();
                    json!({ "author": record.author, "seq": record.seq, "text": content["text"], "at": record.at })
                });
            let handoff = records.iter().rev().find(|record| {
                record.author != tearoom::collab::RUNTIME_AUTHOR
                    && serde_json::from_str::<tearoom::collab::Message>(record.content.get())
                        .is_ok_and(|message| !message.mentions.is_empty())
            });
            (
                last,
                outcome,
                json!(progress),
                handoff.map(|record| record.seq),
            )
        }
        Err(_) => (Value::Null, Value::Null, Value::Null, None),
    };
    let attention_role = roles
        .iter()
        .find(|role| {
            tearoom::collab::panel_name(store.root(), &room.id, role)
                .ok()
                .is_some_and(|panel| attention_panels.contains(&panel))
        })
        .or_else(|| {
            dispatch.and_then(|state| {
                roles.iter().find(|role| {
                    state.intents.iter().any(|intent| {
                        intent.room == room.id
                            && intent.deliveries.iter().any(|delivery| {
                                delivery.role == **role
                                    && delivery.state
                                        == tearoom::collab::state::DeliveryState::Unknown
                            })
                    })
                })
            })
        });
    let mut value = json!({
        "id": room.id,
        "name": room.name,
        "parent": room.parent,
        "description": room.description,
        "created": room.created,
        "roles": roles,
        "coordinator": coordinator,
        "last": last,
        "outcome": outcome,
        "handoffSeq": handoff,
        "progress": progress,
    });
    if let Some(role) = attention_role {
        value["attentionRole"] = json!(role);
    }
    if catalog {
        match tasks::binding(store, &room.id) {
            // A visible binding that a launch would refuse is a repairable
            // condition. The launch's own refusal decides; nothing falls back.
            Ok(Some(directory)) => {
                value["directory"] = json!(directory);
                match tasks::launch_binding(store, &room.id) {
                    Ok(_) => {
                        let managed = tasks::managed_directory_path(store, &room.id).ok();
                        let (kind, branch) =
                            task_directory::classify(&directory, managed.as_deref());
                        value["directoryKind"] = json!(kind);
                        value["directoryBranch"] = json!(branch);
                    }
                    Err(error) => {
                        value["directoryMissing"] = json!(true);
                        value["directoryError"] = json!(format!("{error:#}"));
                    }
                }
            }
            Ok(None) => value["directory"] = Value::Null,
            Err(error) => {
                value["directory"] = Value::Null;
                value["directoryError"] = json!(format!("{error:#}"));
            }
        }
    }
    value
}
/// Return live panels whose runtime has explicitly reported a blockage.
/// Missing/unknown status is intentionally not an attention signal.
fn attention_panels() -> HashSet<String> {
    let Ok(client) = tearoom::hc::HcClient::from_env() else {
        return HashSet::new();
    };
    let Ok(list) = client.call_existing("terminal.list", json!({}), Duration::from_millis(250))
    else {
        return HashSet::new();
    };
    list["terminals"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|terminal| terminal["state"] == "live")
        .filter(|terminal| {
            matches!(
                tearoom::collab::terminal_report(terminal).state,
                Some("blocked" | "error")
            )
        })
        .filter_map(|terminal| terminal["name"].as_str().map(str::to_owned))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_workspaces_are_named_after_their_project() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("cartridge").join("tacticsfront");
        std::fs::create_dir_all(&nested).unwrap();
        let store = Store::init(&nested).unwrap();
        store.create_room("matches", "").unwrap();
        let value = workspace_json(&nested).unwrap();
        assert_eq!(value["name"], "cartridge/tacticsfront");
    }

    #[test]
    fn dashboard_points_to_the_latest_handoff_under_newer_history() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::init(dir.path()).unwrap();
        let room = store.create_room("task", "").unwrap();
        let addressed = r#"{"text":"Review the change","mentions":["reviewer"]}"#;
        for (author, content) in [
            ("builder", addressed),
            (tearoom::collab::RUNTIME_AUTHOR, addressed),
            ("operator", r#""Later note for @reviewer""#),
        ] {
            store
                .append(
                    &room.id,
                    author,
                    tearoom::core::AppendRequest {
                        content,
                        idempotency_key: "",
                    },
                )
                .unwrap();
        }
        let value = room_json(dir.path(), &room.id).unwrap();
        assert_eq!(value["handoffSeq"], 1);
    }

    #[test]
    fn workspace_lists_reusable_roles_with_descriptions() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::init(dir.path()).unwrap();
        tearoom::collab::Config::update(store.root(), |config| {
            config.roles.insert(
                "reviewer".into(),
                tearoom::collab::Role {
                    description: "Checks the change".into(),
                    agent_type: "probe".into(),
                    command: vec!["true".into()],
                    ..Default::default()
                },
            );
            config.roles.insert(
                "builder".into(),
                tearoom::collab::Role {
                    description: "Implements".into(),
                    agent_type: "claude".into(),
                    command: vec!["claude".into()],
                    model: "example-model".into(),
                    ..Default::default()
                },
            );
            Ok(())
        })
        .unwrap();
        let value = workspace_json(dir.path()).unwrap();
        let builder = value["roleOptions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == "builder")
            .unwrap();
        assert_eq!(builder["description"], "Implements");
        assert_eq!(builder["agentType"], "claude");
        assert_eq!(builder["model"], "example-model");
        let reviewer = value["roleOptions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == "reviewer")
            .unwrap();
        assert_eq!(reviewer["description"], "Checks the change");
        assert_eq!(reviewer["agentType"], "probe");
        assert!(reviewer.get("model").is_none());
    }

    #[test]
    fn room_surfaces_unknown_delivery_as_attention_role() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::init(dir.path()).unwrap();
        let room = store.create_room("solo", "").unwrap();
        tearoom::collab::Config::update(store.root(), |config| {
            config.roles.insert(
                "builder".into(),
                tearoom::collab::Role {
                    agent_type: "probe".into(),
                    command: vec!["true".into()],
                    ..Default::default()
                },
            );
            config.rooms.insert(
                room.id.clone(),
                tearoom::collab::RoomRoles {
                    roles: vec!["builder".into()],
                    ..Default::default()
                },
            );
            Ok(())
        })
        .unwrap();
        tearoom::collab::state::DispatchState {
            intents: vec![tearoom::collab::state::Intent {
                room: room.id.clone(),
                seq: 1,
                text: "check".into(),
                deliveries: vec![tearoom::collab::state::Delivery {
                    role: "builder".into(),
                    panel: "tr-test".into(),
                    state: tearoom::collab::state::DeliveryState::Unknown,
                    error: "launch failed".into(),
                }],
            }],
            ..Default::default()
        }
        .save(store.root())
        .unwrap();
        let value = room_json(dir.path(), &room.id).unwrap();
        assert_eq!(value["attentionRole"], "builder");
    }

    #[test]
    fn dashboard_ignores_legacy_swept_roots_and_unrelated_projects() {
        let dir = tempfile::tempdir().unwrap();
        let explicit = dir.path().join("explicit");
        let legacy = dir.path().join("legacy-swept");
        let unrelated = dir.path().join("unrelated");
        Store::init(&explicit).unwrap();
        Store::init(&legacy).unwrap();
        Store::init(&unrelated).unwrap();
        let config = dir.path().join("workspace.json");
        std::fs::write(
            &config,
            serde_json::json!({ "explicit": [explicit], "known": [legacy] }).to_string(),
        )
        .unwrap();

        let value = workspaces_json(&config).unwrap();
        let roots: Vec<&str> = value["workspaces"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|workspace| workspace["root"].as_str())
            .collect();
        assert_eq!(roots, vec![explicit.to_str().unwrap()]);
        assert!(!roots.contains(&legacy.to_str().unwrap()));
        assert!(!roots.contains(&unrelated.to_str().unwrap()));
    }

    #[test]
    fn dashboard_does_not_probe_legacy_history_when_no_explicit_roots_exist() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("legacy-swept");
        Store::init(&legacy).unwrap();
        let config = dir.path().join("workspace.json");
        std::fs::write(
            &config,
            serde_json::json!({ "known": [legacy] }).to_string(),
        )
        .unwrap();

        let value = workspaces_json(&config).unwrap();
        assert_eq!(value["workspaces"], serde_json::json!([]));
        assert_eq!(value["recentProjects"][0]["root"], legacy.to_str().unwrap());
    }

    #[test]
    fn dashboard_does_not_follow_a_stale_root_into_a_parent_project() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("parent");
        let stale = parent.join("stale-child");
        Store::init(&parent).unwrap();
        std::fs::create_dir(&stale).unwrap();
        let config = dir.path().join("workspace.json");
        std::fs::write(
            &config,
            serde_json::json!({ "explicit": [stale] }).to_string(),
        )
        .unwrap();

        let value = workspaces_json(&config).unwrap();
        assert_eq!(value["workspaces"], serde_json::json!([]));
    }
}
