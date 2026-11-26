//! Room roster mutation command. It edits bindings through the CLI and
//! returns the same Room dashboard shape used by the desktop view.

use crate::commands::{child_path, cli_path};
use crate::dashboard;
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

#[tauri::command]
pub async fn update_room_roles(
    root: String,
    room: String,
    add: Vec<String>,
    remove: Vec<String>,
    coordinator: Option<String>,
) -> Result<Value, String> {
    let cli = cli_path().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        update_json(
            Path::new(&root),
            &cli,
            &room,
            &add,
            &remove,
            coordinator.as_deref(),
        )
        .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("role update task failed: {e}"))?
}

fn update_json(
    root: &Path,
    cli: &Path,
    room: &str,
    add: &[String],
    remove: &[String],
    coordinator: Option<&str>,
) -> Result<Value> {
    if room.trim().is_empty() {
        bail!("room is required");
    }
    let add = parse_roles(add)?;
    let remove = parse_roles(remove)?;
    let store = tearoom::store::Store::open(root)?;
    let id = store.resolve_room(room)?;
    let current = dashboard::room_json(root, &id)?;
    let current_roles = current["roles"]
        .as_array()
        .ok_or_else(|| anyhow!("Room dashboard has no roles"))?;
    let mut final_roles: std::collections::BTreeSet<&str> =
        current_roles.iter().filter_map(Value::as_str).collect();
    for role in &add {
        final_roles.insert(role);
    }
    for role in &remove {
        final_roles.remove(role.as_str());
    }
    if !current_roles.is_empty() && final_roles.is_empty() {
        bail!("a Room must keep at least one role");
    }
    if add.is_empty() && remove.is_empty() && coordinator.is_none() {
        return Ok(json!({ "room": current }));
    }

    let mut command = Command::new(cli);
    command
        .current_dir(root)
        .env("PATH", child_path())
        .args(["room", "roles", "--room"])
        .arg(&id);
    if !add.is_empty() {
        command.arg("--add").arg(add.join(","));
    }
    if !remove.is_empty() {
        command.arg("--remove").arg(remove.join(","));
    }
    if let Some(coordinator) = coordinator {
        command.arg("--mediator").arg(coordinator);
    }
    let output = command.output().context("cannot run the tearoom CLI")?;
    if !output.status.success() {
        bail!("{}", cli_error(&output));
    }
    Ok(json!({ "room": dashboard::room_json(root, &id)? }))
}

fn parse_roles(values: &[String]) -> Result<Vec<String>> {
    let mut parsed = Vec::new();
    for value in values {
        parsed.extend(tearoom::mentions::parse_explicit(value).map_err(|error| anyhow!(error))?);
    }
    let mut seen = std::collections::BTreeSet::new();
    if parsed.iter().any(|role| !seen.insert(role.as_str())) {
        bail!("a role cannot be listed more than once");
    }
    Ok(parsed)
}

fn cli_error(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("the tearoom CLI refused the Room roster update")
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use tearoom::store::Store;

    fn stub_cli(dir: &Path, body: &str) -> PathBuf {
        let path = dir.join("tearoom-stub");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn update_refuses_removing_last_role_and_forwards_roster_and_mediator() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::init(dir.path()).unwrap();
        store.create_room("project", "").unwrap();
        tearoom::collab::Config::update(store.root(), |config| {
            for name in ["builder", "reviewer"] {
                config.roles.insert(
                    name.into(),
                    tearoom::collab::Role {
                        agent_type: "probe".into(),
                        command: vec!["true".into()],
                        ..Default::default()
                    },
                );
            }
            config.rooms.insert(
                "project".into(),
                tearoom::collab::RoomRoles {
                    roles: vec!["builder".into()],
                    ..Default::default()
                },
            );
            Ok(())
        })
        .unwrap();

        let err = update_json(
            dir.path(),
            Path::new("/does/not/run"),
            "project",
            &[],
            &["builder".into()],
            None,
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("at least one role"));

        let cli_dir = tempfile::tempdir().unwrap();
        let cli = stub_cli(cli_dir.path(), "printf '%s\\n' \"$*\" > args.txt");
        update_json(
            dir.path(),
            &cli,
            "project",
            &["reviewer".into()],
            &[],
            Some("reviewer"),
        )
        .unwrap();
        let args = std::fs::read_to_string(dir.path().join("args.txt")).unwrap();
        assert!(args.contains("room roles --room project"), "{args}");
        assert!(args.contains("--add reviewer"), "{args}");
        assert!(args.contains("--mediator reviewer"), "{args}");
    }
}
