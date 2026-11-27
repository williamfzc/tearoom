//! Desktop chat creation: turn saved project Roles into an empty Room.
//! The CLI remains the owner of Room creation and Herdr setup; this module
//! adapts its result to the dashboard and remembers the workspace.

use crate::commands::{child_path, cli_path, AppState};
use crate::{dashboard, workspace};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use tauri::State;
use tearoom::store::Store;

/// Create an ordinary empty chat from reusable project Roles.
#[tauri::command]
pub async fn create_chat(
    state: State<'_, Arc<AppState>>,
    root: String,
    roles: Vec<String>,
) -> Result<Value, String> {
    let cli = cli_path().map_err(|error| error.to_string())?;
    let config_path = state.config_path().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        create_chat_json(Path::new(&root), &cli, &roles, &config_path)
            .map_err(|error| format!("{error:#}"))
    })
    .await
    .map_err(|error| format!("create chat task failed: {error}"))?
}

fn create_chat_json(
    root: &Path,
    cli: &Path,
    requested_roles: &[String],
    config_path: &Path,
) -> Result<Value> {
    let roles = parse_roles(requested_roles)?;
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

    let base = display_name(&roles);
    let (room_id, mut warning) = create_with_unique_name(root, cli, &roles, &base)?;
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

fn create_with_unique_name(
    root: &Path,
    cli: &Path,
    roles: &[String],
    base: &str,
) -> Result<(String, String)> {
    for suffix in 1..=1000 {
        let name = if suffix == 1 {
            base.to_owned()
        } else {
            format!("{base} {suffix}")
        };
        let output = Command::new(cli)
            .current_dir(root)
            .env("PATH", child_path())
            .args(["room", "init"])
            // Inline values keep generated names and role values out of the
            // CLI parser's option-looking path.
            .arg(format!("--name={name}"))
            .arg(format!("--role={}", roles.join(",")))
            .output()
            .context("cannot run the tearoom CLI")?;
        if output.status.success() {
            let warning = String::from_utf8_lossy(&output.stderr)
                .lines()
                .find(|line| line.contains("Room created, but"))
                .map(str::trim)
                .unwrap_or("")
                .to_owned();
            return Ok((cli_room_id(&output.stdout)?, warning));
        }
        let detail = cli_error(&output.stderr);
        if is_name_conflict(&detail) {
            continue;
        }
        bail!("{detail}");
    }
    bail!("could not choose a unique chat name")
}

fn cli_room_id(stdout: &[u8]) -> Result<String> {
    let payload: Value = String::from_utf8_lossy(stdout)
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str(line).ok())
        .ok_or_else(|| anyhow!("the tearoom CLI did not return a Room"))?;
    payload["id"]
        .as_str()
        .or_else(|| payload["name"].as_str())
        .filter(|id| !id.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("the tearoom CLI did not return a Room"))
}

fn cli_error(stderr: &[u8]) -> String {
    String::from_utf8_lossy(stderr)
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("the tearoom CLI reported a failure")
        .trim()
        .to_owned()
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

fn parse_roles(values: &[String]) -> Result<Vec<String>> {
    let mut parsed = Vec::new();
    for value in values {
        parsed.extend(tearoom::mentions::parse_explicit(value).map_err(|error| anyhow!(error))?);
    }
    let mut seen = BTreeSet::new();
    if parsed.iter().any(|role| !seen.insert(role.as_str())) {
        bail!("a role cannot be listed more than once");
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    fn stub_cli(dir: &Path, body: &str) -> PathBuf {
        let path = dir.join("tearoom-stub");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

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
        let cli = stub_cli(cli_dir.path(), "echo ran > ran");
        for roles in [Vec::new(), vec!["missing".into()]] {
            let error = create_chat_json(dir.path(), &cli, &roles, &dir.path().join("known.json"))
                .unwrap_err();
            assert!(!dir.path().join("ran").exists());
            assert!(format!("{error:#}").contains("role"));
        }
    }
}
