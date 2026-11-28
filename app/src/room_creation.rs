//! Desktop Room creation for the task list and explicitly opened projects.
//! The shared task API owns intake; legacy project chats still use the CLI.

use crate::cli_runner::{cli_path, last_stderr_line, run};
use crate::commands::AppState;
use crate::{dashboard, workspace};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use tauri::State;
use tearoom::store::Store;
use tearoom::tasks;

/// Add an unstaffed task to the same Store as the external CLI intake.
#[tauri::command]
pub async fn create_task(
    title: String,
    note: Option<String>,
    author: Option<String>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        create_task_json(&title, note.as_deref(), author.as_deref().unwrap_or("me"))
            .map_err(|error| format!("{error:#}"))
    })
    .await
    .map_err(|error| format!("task creation failed: {error}"))?
}

fn create_task_json(title: &str, note: Option<&str>, author: &str) -> Result<Value> {
    let room = tasks::create(title, note, author)?;
    Ok(json!({ "room": dashboard::room_json(&tasks::root()?, &room.id)? }))
}

/// Create an ordinary empty chat from reusable project Roles.
#[tauri::command]
pub async fn create_chat(
    state: State<'_, Arc<AppState>>,
    root: String,
    roles: Vec<String>,
    name: Option<String>,
) -> Result<Value, String> {
    let cli = cli_path().map_err(|error| error.to_string())?;
    let config_path = state.config_path().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        create_chat_json(
            Path::new(&root),
            &cli,
            &roles,
            name.as_deref(),
            &config_path,
        )
        .map_err(|error| format!("{error:#}"))
    })
    .await
    .map_err(|error| format!("create chat task failed: {error}"))?
}

fn create_chat_json(
    root: &Path,
    cli: &Path,
    requested_roles: &[String],
    requested_name: Option<&str>,
    config_path: &Path,
) -> Result<Value> {
    let roles = crate::cli_runner::parse_role_values(requested_roles)?;
    if roles.is_empty() {
        bail!("choose at least one role to start a chat");
    }
    let store = Store::open(root).context("selected folder is not a Tearoom workspace")?;
    let config = tearoom::collab::Config::load(store.root())?;
    for role in &roles {
        if !config.roles.contains_key(role) {
            bail!("unknown role {role:?}; init it first with 'tearoom role init'");
        }
    }

    let name = requested_name
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let (room_id, mut warning) = create_room(root, cli, &roles, name)?;
    let room = dashboard::room_json(root, &room_id)?;
    if let Some(actual_root) = store.root().parent() {
        if let Err(error) = workspace::add_known(config_path, actual_root) {
            append_warning(
                &mut warning,
                format!("Room created, but workspace history was not saved: {error:#}"),
            );
        }
    }
    Ok(json!({
        "room": room,
        "warning": (!warning.is_empty()).then_some(warning),
    }))
}

fn create_room(
    root: &Path,
    cli: &Path,
    roles: &[String],
    preferred: Option<&str>,
) -> Result<(String, String)> {
    let base = preferred.map_or_else(|| display_name(roles), str::to_owned);
    for suffix in 1..=1000 {
        let name = if suffix == 1 {
            base.to_owned()
        } else {
            format!("{base} {suffix}")
        };
        // Inline values keep generated names and role values out of the
        // CLI parser's option-looking path.
        let output = run(
            cli,
            root,
            &[
                "room",
                "init",
                &format!("--name={name}"),
                &format!("--role={}", roles.join(",")),
            ],
        )?;
        if output.status.success() {
            let warning = String::from_utf8_lossy(&output.stderr)
                .lines()
                .find(|line| line.contains("Room created, but"))
                .map(str::trim)
                .unwrap_or("")
                .to_owned();
            return Ok((cli_room_id(&output.stdout)?, warning));
        }
        let detail = last_stderr_line(&output.stderr, "the tearoom CLI reported a failure");
        if preferred.is_none() && is_name_conflict(&detail) {
            continue;
        }
        bail!("{detail}");
    }
    bail!("could not choose a unique chat name")
}

fn cli_room_id(stdout: &[u8]) -> Result<String> {
    let payload = crate::cli_runner::last_cli_json(stdout)
        .ok_or_else(|| anyhow!("the tearoom CLI did not return a Room"))?;
    payload["id"]
        .as_str()
        .or_else(|| payload["name"].as_str())
        .filter(|id| !id.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("the tearoom CLI did not return a Room"))
}

fn is_name_conflict(detail: &str) -> bool {
    detail.contains("already in use") || detail.contains(": conflict")
}

fn append_warning(existing: &mut String, warning: String) {
    let warning = warning.trim();
    if warning.is_empty() {
        return;
    }
    if existing.is_empty() {
        existing.push_str(warning);
    } else {
        existing.push_str("; ");
        existing.push_str(warning);
    }
}

fn display_name(roles: &[String]) -> String {
    let joined = roles.join(" + ");
    let mut name: String = joined.chars().take(64).collect();
    while name.ends_with(' ') || name.ends_with('+') {
        name.pop();
    }
    if name.is_empty() {
        "Chat".into()
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli_runner::stub_cli;

    fn workspace_with_roles(names: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::init(dir.path()).unwrap();
        tearoom::collab::Config::update(store.root(), |config| {
            for name in names {
                config.roles.insert(
                    (*name).into(),
                    tearoom::collab::Role {
                        description: format!("{name} job"),
                        agent_type: "probe".into(),
                        command: vec!["true".into()],
                        ..Default::default()
                    },
                );
            }
            Ok(())
        })
        .unwrap();
        dir
    }

    #[test]
    fn retries_name_conflict_and_returns_complete_empty_room() {
        let dir = workspace_with_roles(&["builder", "reviewer"]);
        let store = Store::open(dir.path()).unwrap();
        store.create_room("builder + reviewer", "").unwrap();
        store.create_room("builder + reviewer 2", "").unwrap();
        tearoom::collab::Config::update(store.root(), |config| {
            for name in ["builder + reviewer", "builder + reviewer 2"] {
                config.rooms.insert(
                    name.into(),
                    tearoom::collab::RoomRoles {
                        roles: vec!["builder".into(), "reviewer".into()],
                        ..Default::default()
                    },
                );
            }
            Ok(())
        })
        .unwrap();
        let cli_dir = tempfile::tempdir().unwrap();
        let cli = stub_cli(
            cli_dir.path(),
            "tearoom-stub",
            "n=$(cat count 2>/dev/null || echo 0)\n\
             n=$((n + 1)); echo $n > count\n\
             if [ $n -eq 1 ]; then echo 'room name \"builder + reviewer\" is already in use: conflict' >&2; exit 1; fi\n\
             echo '{\"id\":\"builder + reviewer 2\",\"name\":\"builder + reviewer 2\"}'\n\
             echo 'Room created, but its Herdr session is pending: unavailable' >&2",
        );
        let result = create_chat_json(
            dir.path(),
            &cli,
            &["builder".into(), "reviewer".into()],
            None,
            &dir.path().join("known.json"),
        )
        .unwrap();
        assert_eq!(result["room"]["name"], "builder + reviewer 2");
        assert_eq!(result["room"]["roles"], json!(["builder", "reviewer"]));
        assert!(result["room"]["last"].is_null());
        assert!(result["warning"].as_str().unwrap().contains("Herdr"));
        assert_eq!(
            Store::open(dir.path())
                .unwrap()
                .read("builder + reviewer 2", 0)
                .unwrap()
                .len(),
            0
        );
    }

    #[test]
    fn rejects_empty_or_unsaved_roles_before_running_cli() {
        let dir = workspace_with_roles(&["builder"]);
        let cli_dir = tempfile::tempdir().unwrap();
        let cli = stub_cli(cli_dir.path(), "tearoom-stub", "echo ran > ran");
        for roles in [Vec::new(), vec!["missing".into()]] {
            let error = create_chat_json(
                dir.path(),
                &cli,
                &roles,
                None,
                &dir.path().join("known.json"),
            )
            .unwrap_err();
            assert!(!dir.path().join("ran").exists());
            assert!(format!("{error:#}").contains("role"));
        }
    }
}
