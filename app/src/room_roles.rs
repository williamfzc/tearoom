//! Room roster mutation command. It edits bindings through the CLI — the
//! single owner of the roster-minimum refusal — and returns the same Room
//! dashboard shape used by the desktop view.

use crate::cli_runner::{cli_path, last_stderr_line, parse_role_values, run};
use crate::dashboard;
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::path::Path;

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
    let add = parse_role_values(add)?;
    let remove = parse_role_values(remove)?;
    let store = tearoom::store::Store::open(root)?;
    let id = store.resolve_room(room)?;
    let current = dashboard::room_json(root, &id)?;
    if add.is_empty() && remove.is_empty() && coordinator.is_none() {
        return Ok(json!({ "room": current }));
    }

    let added = add.join(",");
    let removed = remove.join(",");
    let mut args: Vec<&str> = vec!["room", "roles", "--room", id.as_str()];
    if !add.is_empty() {
        args.push("--add");
        args.push(&added);
    }
    if !remove.is_empty() {
        args.push("--remove");
        args.push(&removed);
    }
    if let Some(coordinator) = coordinator {
        args.push("--mediator");
        args.push(coordinator);
    }
    let output = run(cli, root, &args)?;
    if !output.status.success() {
        bail!(
            "{}",
            last_stderr_line(
                &output.stderr,
                "the tearoom CLI refused the Room roster update"
            )
        );
    }
    Ok(json!({ "room": dashboard::room_json(root, &id)? }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli_runner::stub_cli;
    use tearoom::store::Store;

    #[test]
    fn surfaces_the_cli_refusal_on_the_last_role_and_forwards_roster_and_mediator() {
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

        // The CLI owns the roster-minimum rule; the app surfaces its refusal
        // verbatim instead of keeping a pre-check copy of the rule.
        let cli_dir = tempfile::tempdir().unwrap();
        let refusing = stub_cli(
            cli_dir.path(),
            "tearoom-refusing",
            "echo 'a Room must keep at least one reusable role; add a replacement before removing the last role' >&2\nexit 1",
        );
        let err = update_json(
            dir.path(),
            &refusing,
            "project",
            &[],
            &["builder".into()],
            None,
        )
        .unwrap_err();
        assert_eq!(
            format!("{err:#}"),
            "a Room must keep at least one reusable role; add a replacement before removing the last role"
        );

        let cli = stub_cli(
            cli_dir.path(),
            "tearoom-stub",
            "printf '%s\\n' \"$*\" > args.txt",
        );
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
