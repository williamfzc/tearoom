//! IPC commands: the app's whole contract with the webview.
//! Reads go through the Tearoom Store; sends go through the CLI `send`
//! command so message composition and delivery activation keep one owner.
//! Workspace commands take their root explicitly; every CLI invocation
//! goes through [`crate::cli_runner`].

use crate::cli_runner;
use crate::dashboard;
use crate::workspace;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::State;
use tearoom::store::Store;
/// Shared app state for explicit project registration and relays.
pub struct AppState {
    config_path: PathBuf,
}
impl AppState {
    pub fn load(config_path: PathBuf) -> Self {
        Self { config_path }
    }

    pub fn config_path(&self) -> &Path {
        &self.config_path
    }
}
/// Every explicitly registered Tearoom project, most recently active first.
#[tauri::command]
pub async fn workspaces(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    let state = state.inner().clone();
    let value = tauri::async_runtime::spawn_blocking(move || {
        dashboard::workspaces_json(state.config_path()).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("workspace listing task failed: {e}"))??;
    // Debug-builds log the registration result so an operator can confirm what
    // the window is showing without screen access.
    if cfg!(debug_assertions) {
        let names: Vec<String> = value["workspaces"]
            .as_array()
            .map(|list| {
                list.iter()
                    .map(|w| w["name"].as_str().unwrap_or("?").to_owned())
                    .collect()
            })
            .unwrap_or_default();
        eprintln!("tearoom-app: registered workspaces: {names:?}");
    }
    Ok(value)
}
/// Pick an existing workspace, or a plain folder for the first Room.
#[tauri::command]
pub fn workspace_pick(
    state: State<'_, Arc<AppState>>,
    allow_new: Option<bool>,
) -> Result<Value, String> {
    let Some(dir) = rfd::FileDialog::new()
        .set_title("Choose a Tearoom workspace folder")
        .pick_folder()
    else {
        return Ok(json!({ "root": null }));
    };
    let allow_new = allow_new.unwrap_or(false);
    let root = workspace::pick_candidate(&dir, allow_new).map_err(|e| format!("{e:#}"))?;
    let registered = if allow_new {
        workspace::load_known(state.config_path())
    } else {
        workspace::add_known(state.config_path(), &root).map_err(|e| format!("{e:#}"))?
    };
    let mut result = json!({
        "root": root.display().to_string(),
        "known": registered
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>(),
    });
    if let Ok(details) = dashboard::workspace_json(&root) {
        result["name"] = details["name"].clone();
        result["roleOptions"] = details["roleOptions"].clone();
    }
    Ok(result)
}
/// Open a project only from the serialized recent-project candidates.
#[tauri::command]
pub fn workspace_open(state: State<'_, Arc<AppState>>, root: String) -> Result<Value, String> {
    workspace_open_json(state.config_path(), Path::new(&root)).map_err(|e| format!("{e:#}"))
}
fn workspace_open_json(config_path: &Path, root: &Path) -> Result<Value> {
    let registered = workspace::load_known(config_path);
    let recent = workspace::recent_projects(config_path, &registered);
    if !recent.iter().any(|project| project.root == root) {
        bail!("project is not a recent candidate: {}", root.display());
    }
    let actual_root = workspace::validate_exact_candidate(root)?;
    let details = dashboard::workspace_json(&actual_root)?;
    let registered = workspace::add_known(config_path, &actual_root)?;
    Ok(json!({
        "root": actual_root.display().to_string(),
        "known": registered.iter().map(|path| path.display().to_string()).collect::<Vec<_>>(),
        "name": details["name"],
        "roleOptions": details["roleOptions"],
    }))
}
#[tauri::command]
pub fn room_records(root: String, room: String, after: u64) -> Result<Value, String> {
    records_json(Path::new(&root), &room, after).map_err(|e| format!("{e:#}"))
}
/// Sends run off the main thread because CLI activation can block.
#[tauri::command]
pub async fn send_message(
    root: String,
    room: String,
    text: String,
    to: Vec<String>,
    author: String,
    room_progress: Option<String>,
    idempotency_key: Option<String>,
) -> Result<Value, String> {
    let cli = cli_runner::cli_path().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        send_json(
            Path::new(&root),
            &cli,
            &room,
            &text,
            &to,
            &author,
            (room_progress.as_deref(), idempotency_key.as_deref()),
        )
    })
    .await
    .map_err(|e| format!("send task failed: {e}"))?
    .map_err(|e| format!("{e:#}"))
}
fn records_json(root: &Path, room: &str, after: u64) -> Result<Value> {
    let store = Store::open(root)?;
    let id = store.resolve_room(room)?;
    Ok(json!({ "records": store.read(&id, after)? }))
}

#[tauri::command]
pub async fn delete_room(root: String, room: String, confirm: bool) -> Result<Value, String> {
    let cli = cli_runner::cli_path().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        delete_json(Path::new(&root), &cli, &room, confirm)
    })
    .await
    .map_err(|e| format!("delete task failed: {e}"))?
    .map_err(|e| format!("{e:#}"))
}

fn delete_json(root: &Path, cli: &Path, room: &str, confirm: bool) -> Result<Value> {
    if room.trim().is_empty() {
        bail!("room is required");
    }
    let mut args: Vec<&str> = vec!["room", "delete", "--room", room];
    if confirm {
        args.push("--confirm");
    }
    let output = cli_runner::run(cli, root, &args)?;
    if output.status.success() {
        return cli_runner::last_cli_json(&output.stdout)
            .ok_or_else(|| anyhow!("the tearoom CLI did not return a result"));
    }
    bail!(
        "{}",
        cli_runner::last_stderr_line(&output.stderr, "the tearoom CLI refused the deletion")
    );
}

fn send_json(
    root: &Path,
    cli: &Path,
    room: &str,
    text: &str,
    to: &[String],
    author: &str,
    (room_progress, idempotency_key): (Option<&str>, Option<&str>),
) -> Result<Value> {
    if text.trim().is_empty() {
        bail!("message text is required");
    }
    let mut args: Vec<String> = vec!["send".into(), "--room".into(), room.into()];
    if let Some(progress) = room_progress {
        if !matches!(progress, "delivered" | "reopened") || !to.is_empty() {
            bail!("invalid Room progress record");
        }
        let content = json!({ "room_progress": progress, "text": text }).to_string();
        args.push("--json".into());
        args.push(content);
    } else {
        args.push("--text".into());
        args.push(text.into());
    }
    if let Some(key) = idempotency_key {
        args.push("--idempotency-key".into());
        args.push(key.into());
    }
    let author = author.trim();
    if !author.is_empty() {
        args.push("--as".into());
        args.push(author.into());
    }
    let targets: Vec<String> = to
        .iter()
        .filter_map(|target| {
            let name = target.trim().trim_start_matches('@');
            (!name.is_empty()).then(|| format!("@{name}"))
        })
        .collect();
    if !targets.is_empty() {
        args.push("--to".into());
        args.push(targets.join(","));
    }
    let output = cli_runner::run(cli, root, &args)?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    let record = cli_runner::last_cli_json(&output.stdout);
    if output.status.success() {
        let record = record.ok_or_else(|| anyhow!("the tearoom CLI did not return a record"))?;
        return Ok(json!({ "record": record, "warning": Value::Null }));
    }
    // A saved record whose delivery activation failed is the CLI's own
    // soft-failure contract: the record stands, the warning explains the rest.
    if stderr.contains("record saved") {
        let record = record.unwrap_or(Value::Null);
        return Ok(json!({ "record": record, "warning": stderr.trim() }));
    }
    bail!(
        "{}",
        cli_runner::last_stderr_line(&output.stderr, "the tearoom CLI refused the message")
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli_runner::stub_cli;
    use std::path::PathBuf;

    fn workspace() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::init(dir.path()).unwrap();
        let project = store.create_room("project", "").unwrap();
        let review = store.create_room("review", &project.id).unwrap();
        tearoom::collab::Config::update(store.root(), |config| {
            config.roles.insert(
                "reviewer".into(),
                tearoom::collab::Role {
                    agent_type: "probe".into(),
                    command: vec!["true".into()],
                    ..Default::default()
                },
            );
            config.rooms.insert(
                project.id.clone(),
                tearoom::collab::RoomRoles {
                    roles: vec!["reviewer".into()],
                    ..Default::default()
                },
            );
            Ok(())
        })
        .unwrap();
        let _ = review;
        let root = dir.path().to_path_buf();
        (dir, root)
    }

    #[test]
    fn records_read_from_an_explicit_boundary() {
        let (_dir, root) = workspace();
        let store = Store::open(&root).unwrap();
        let id = store.resolve_room("project").unwrap();
        store
            .append(
                &id,
                "tester",
                tearoom::core::AppendRequest {
                    content: "\"hello\"",
                    idempotency_key: "",
                },
            )
            .unwrap();
        let all = records_json(&root, "project", 0).unwrap();
        assert_eq!(all["records"].as_array().unwrap().len(), 1);
        let after = records_json(&root, "project", 1).unwrap();
        assert_eq!(after["records"].as_array().unwrap().len(), 0);
        assert!(records_json(&root, "missing", 0).is_err());
    }

    #[test]
    fn workspace_open_registers_only_an_allowlisted_recent_project() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        Store::init(&project).unwrap();
        let config = dir.path().join("workspace.json");
        std::fs::write(
            &config,
            serde_json::json!({ "known": [project] }).to_string(),
        )
        .unwrap();

        let result = workspace_open_json(&config, &project).unwrap();
        let expected = std::fs::canonicalize(&project).unwrap();
        assert_eq!(result["root"], expected.to_str().unwrap());
        assert_eq!(workspace::load_known(&config), vec![expected]);
    }

    #[test]
    fn workspace_open_rejects_unlisted_paths_before_store_validation() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("parent");
        let child = parent.join("child");
        Store::init(&parent).unwrap();
        std::fs::create_dir(&child).unwrap();
        let config = dir.path().join("workspace.json");
        std::fs::write(&config, serde_json::json!({ "known": [] }).to_string()).unwrap();

        let error = workspace_open_json(&config, &child).unwrap_err();
        assert!(format!("{error:#}").contains("not a recent candidate"));
        assert!(workspace::load_known(&config).is_empty());
    }

    #[test]
    fn workspace_open_rejects_a_recent_child_without_ascending_to_parent() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("parent");
        let child = parent.join("child");
        Store::init(&parent).unwrap();
        std::fs::create_dir(&child).unwrap();
        let config = dir.path().join("workspace.json");
        std::fs::write(&config, serde_json::json!({ "known": [child] }).to_string()).unwrap();

        let error = workspace_open_json(&config, &child).unwrap_err();
        assert!(format!("{error:#}").contains("no .tearoom marker"));
        assert!(workspace::load_known(&config).is_empty());
    }

    #[test]
    fn send_builds_cli_arguments_and_returns_the_record() {
        let (_dir, root) = workspace();
        let stub_dir = tempfile::tempdir().unwrap();
        let cli = stub_cli(
            stub_dir.path(),
            "tearoom-ok",
            "printf '%s\\n' \"$*\" > args.txt\necho '{\"room\":\"project\",\"seq\":2,\"author\":\"t\",\"at\":\"now\",\"content\":\"hi\"}'",
        );
        let value = send_json(
            &root,
            &cli,
            "project",
            "please review",
            &["reviewer".into()],
            "tester",
            (None, Some("test-key")),
        )
        .unwrap();
        assert_eq!(value["record"]["seq"], 2);
        assert!(value["warning"].is_null());
        // The stub runs with the workspace as its current directory.
        let args = std::fs::read_to_string(root.join("args.txt")).unwrap();
        assert!(args.contains("--room project"));
        assert!(args.contains("--text please review"));
        assert!(args.contains("--as tester"));
        assert!(args.contains("--to @reviewer"));
        assert!(args.contains("--idempotency-key test-key"));
    }

    #[test]
    fn send_progress_appends_readable_json_without_addressing_a_role() {
        let (_dir, root) = workspace();
        let stub_dir = tempfile::tempdir().unwrap();
        let cli = stub_cli(
            stub_dir.path(),
            "tearoom-progress",
            "printf '%s\\n' \"$@\" > args.txt\necho '{\"room\":\"project\",\"seq\":2}'",
        );
        let result = send_json(
            &root,
            &cli,
            "project",
            "Tests passed, commit abc123.",
            &[],
            "reviewer",
            (Some("delivered"), Some("progress-key")),
        )
        .unwrap();
        assert_eq!(result["record"]["seq"], 2);
        let args = std::fs::read_to_string(root.join("args.txt")).unwrap();
        let mut lines = args.lines();
        assert_eq!(lines.find(|line| *line == "--json"), Some("--json"));
        assert_eq!(
            serde_json::from_str::<Value>(lines.next().unwrap()).unwrap(),
            json!({ "text": "Tests passed, commit abc123.", "room_progress": "delivered" })
        );
        assert!(!args.lines().any(|line| line == "--to"));
    }

    #[test]
    fn send_surfaces_a_saved_record_when_activation_fails() {
        let (_dir, root) = workspace();
        let stub_dir = tempfile::tempdir().unwrap();
        let cli = stub_cli(
            stub_dir.path(),
            "tearoom-soft",
            "echo '{\"room\":\"project\",\"seq\":2}'\necho 'record saved, but background collaboration did not start: boom' >&2\nexit 1",
        );
        let value = send_json(&root, &cli, "project", "hi", &[], "", (None, None)).unwrap();
        assert!(!value["record"].is_null());
        assert!(value["warning"].as_str().unwrap().contains("record saved"));
    }

    #[test]
    fn send_reports_cli_failures_and_refuses_empty_text() {
        let (_dir, root) = workspace();
        let stub_dir = tempfile::tempdir().unwrap();
        let cli = stub_cli(
            stub_dir.path(),
            "tearoom-bad",
            "echo 'room \"x\": not found' >&2\nexit 1",
        );
        let error = send_json(&root, &cli, "missing", "hi", &[], "", (None, None)).unwrap_err();
        assert!(format!("{error:#}").contains("not found"));
        assert!(send_json(&root, &cli, "project", "  ", &[], "", (None, None)).is_err());
    }

    #[test]
    fn delete_builds_cli_arguments_and_confirmation_stays_explicit() {
        let (_dir, root) = workspace();
        let stub_dir = tempfile::tempdir().unwrap();
        let cli = stub_cli(
            stub_dir.path(),
            "tearoom-del",
            "printf '%s\\n' \"$*\" > args.txt\necho '{\"name\":\"project\",\"deleted\":true,\"records\":3}'",
        );
        let value = delete_json(&root, &cli, "project", false).unwrap();
        assert_eq!(value["deleted"], true);
        assert!(std::fs::read_to_string(root.join("args.txt"))
            .unwrap()
            .contains("room delete --room project"));
        assert!(!std::fs::read_to_string(root.join("args.txt"))
            .unwrap()
            .contains("--confirm"));
        delete_json(&root, &cli, "project", true).unwrap();
        assert!(std::fs::read_to_string(root.join("args.txt"))
            .unwrap()
            .contains("--confirm"));
    }

    #[test]
    fn delete_surfaces_cli_refusals_and_requires_a_room() {
        let (_dir, root) = workspace();
        let stub_dir = tempfile::tempdir().unwrap();
        let cli = stub_cli(
            stub_dir.path(),
            "tearoom-delfail",
            "echo 'room \"x\": has unresolved deliveries' >&2\nexit 1",
        );
        let error = delete_json(&root, &cli, "x", true).unwrap_err();
        assert!(format!("{error:#}").contains("unresolved deliveries"));
        assert!(delete_json(&root, &cli, "  ", false).is_err());
    }
}
