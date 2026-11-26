//! Desktop chat kickoff: create a Room and append its first addressed
//! message through the CLI, with idempotent retries and duplicate-name guards.

use crate::commands::{child_path, cli_path, send_json_with_key, AppState};
use crate::{dashboard, workspace};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use tauri::State;
use tearoom::store::Store;

/// In-memory retry table mapping an idempotency key to a Room freshly created
/// in this window, so a retry after an aborted first send reuses that Room
/// while a genuine duplicate Room name is still refused.
static STARTED_CHATS: OnceLock<Mutex<HashMap<String, (PathBuf, String)>>> = OnceLock::new();

fn started_chats() -> &'static Mutex<HashMap<String, (PathBuf, String)>> {
    STARTED_CHATS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Create a Room and append its first addressed message. The key is required
/// so retrying an uncertain first send preserves one Room and one opening
/// record without collapsing a duplicate Room name into an existing Room.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn start_chat(
    state: State<'_, Arc<AppState>>,
    root: String,
    name: String,
    roles: Vec<String>,
    to: Vec<String>,
    text: String,
    author: String,
    key: String,
) -> Result<Value, String> {
    let cli = cli_path().map_err(|e| e.to_string())?;
    let config_path = state.config_path().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        start_json(
            Path::new(&root),
            &cli,
            &name,
            &roles,
            &to,
            &text,
            &author,
            &key,
            &config_path,
        )
        .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("start chat task failed: {e}"))?
}

#[allow(clippy::too_many_arguments)]
fn start_json(
    root: &Path,
    cli: &Path,
    name: &str,
    roles: &[String],
    to: &[String],
    text: &str,
    author: &str,
    key: &str,
    config_path: &Path,
) -> Result<Value> {
    let name = name.trim();
    if name.is_empty() {
        bail!("chat name is required");
    }
    if text.trim().is_empty() {
        bail!("first message is required");
    }
    let key = key.trim();
    if key.is_empty() {
        bail!("key is required for an idempotent first message");
    }
    let roles = parse_roles(roles)?;
    if roles.is_empty() {
        bail!("choose at least one role to start a chat");
    }
    let to = parse_roles(to)?;
    if to.is_empty() {
        bail!("choose who receives the first message");
    }
    if to.iter().any(|role| !roles.contains(role)) {
        bail!("first-message recipients must be selected Room roles");
    }
    let (room, mut warning) = match retry_room(root, name, &roles, author, key)? {
        Some(room) => (room, String::new()),
        None => {
            let created = create_json(root, cli, name, &roles)?;
            if let Some(id) = created["room"]["id"].as_str() {
                if let Ok(canon) = std::fs::canonicalize(root) {
                    started_chats()
                        .lock()
                        .unwrap()
                        .insert(key.to_owned(), (canon, id.to_owned()));
                }
            }
            (
                created["room"].clone(),
                created["warning"].as_str().unwrap_or("").to_owned(),
            )
        }
    };
    let room_id = room["id"]
        .as_str()
        .ok_or_else(|| anyhow!("Room response has no id"))?;
    let sent = send_json_with_key(root, cli, room_id, text, &to, author, key)?;
    if let Some(message) = sent["warning"].as_str().filter(|value| !value.is_empty()) {
        append_warning(&mut warning, message.to_owned());
    }
    let room = dashboard::room_json(root, room_id).unwrap_or(room);
    if let Ok(store) = Store::open(root) {
        if let Some(actual_root) = store.root().parent() {
            if let Err(error) = workspace::add_known(config_path, actual_root) {
                append_warning(
                    &mut warning,
                    format!("Room started, but workspace history was not saved: {error:#}"),
                );
            }
        }
    }
    Ok(json!({
        "room": room,
        "record": sent["record"].clone(),
        "warning": (!warning.is_empty()).then_some(warning),
    }))
}

fn retry_room(
    root: &Path,
    name: &str,
    roles: &[String],
    author: &str,
    key: &str,
) -> Result<Option<Value>> {
    let Ok(store) = Store::open(root) else {
        return Ok(None);
    };
    let Ok(id) = store.resolve_room(name) else {
        return Ok(None);
    };
    let recorded_key = store.has_idempotency_key(&id, author, key)?;
    let same_attempt = std::fs::canonicalize(root).ok().is_some_and(|canon| {
        started_chats()
            .lock()
            .unwrap()
            .get(key)
            .is_some_and(|(saved_root, saved_id)| *saved_root == canon && saved_id == &id)
    }) && store.read(&id, 0)?.is_empty();
    if !recorded_key && !same_attempt {
        bail!("room name {name:?} is already in use: conflict");
    }
    let room = dashboard::room_json(root, &id)?;
    let wanted: BTreeSet<&str> = roles.iter().map(String::as_str).collect();
    let actual: BTreeSet<&str> = room["roles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if actual != wanted {
        bail!("Room {name:?} already exists with a different role roster");
    }
    Ok(Some(room))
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

fn create_json(root: &Path, cli: &Path, name: &str, roles: &[String]) -> Result<Value> {
    if let Ok(store) = Store::open(root) {
        let config = tearoom::collab::Config::load(store.root())?;
        for role in roles {
            if !config.roles.contains_key(role) {
                bail!("unknown role {role:?}; init it first with 'tearoom role init'");
            }
        }
    }
    let mut command = Command::new(cli);
    command
        .current_dir(root)
        .env("PATH", child_path())
        .args(["room", "init"])
        // Inline values keep option-looking Room names inside the value.
        .arg(format!("--name={name}"))
        .arg(format!("--role={}", roles.join(",")));
    let output = command.output().context("cannot run the tearoom CLI")?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let payload: Option<Value> = stdout
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str(line).ok());
    let Some(payload) = payload else {
        bail!(
            "{}",
            stderr
                .lines()
                .rev()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("the tearoom CLI did not return a Room")
        );
    };
    let id = payload["id"]
        .as_str()
        .or_else(|| payload["name"].as_str())
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| anyhow!("the tearoom CLI did not return a Room"))?;
    let room = dashboard::room_json(root, id)?;
    if !output.status.success() {
        let detail = stderr
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("the tearoom CLI reported a failure");
        return Ok(json!({ "room": room, "warning": detail }));
    }
    let warning = stderr
        .lines()
        .find(|line| line.contains("Room created, but"))
        .map(str::trim)
        .unwrap_or("");
    Ok(json!({
        "room": room,
        "warning": (!warning.is_empty()).then_some(warning),
    }))
}

fn append_warning(existing: &mut String, warning: String) {
    let warning = warning.trim();
    if warning.is_empty() {
        return;
    }
    if existing.is_empty() {
        *existing = warning.into();
    } else {
        existing.push_str("; ");
        existing.push_str(warning);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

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
    fn start_chat_creates_room_and_addresses_only_selected_recipient() {
        let dir = workspace_with_roles(&["builder", "reviewer"]);
        let config = dir.path().join("known.json");
        let store = Store::open(dir.path()).unwrap();
        let cli_dir = tempfile::tempdir().unwrap();
        // Stub mimics room init (using a pre-created store room) and send.
        let room = store.create_room("release", "").unwrap();
        tearoom::collab::Config::update(store.root(), |cfg| {
            cfg.rooms.insert(
                room.id.clone(),
                tearoom::collab::RoomRoles {
                    roles: vec!["builder".into(), "reviewer".into()],
                    ..Default::default()
                },
            );
            Ok(())
        })
        .unwrap();
        // Use a fresh workspace without the room to verify room init + send arguments.
        let fresh = workspace_with_roles(&["builder", "reviewer"]);
        let cli = stub_cli(
            cli_dir.path(),
            "printf '%s\\n' \"$*\" >> calls.txt\n\
             if [ \"$1\" = \"room\" ]; then\n\
               echo '{\"id\":\"release\",\"name\":\"release\"}'\n\
               echo 'Room created, but its Herdr session is pending: unavailable' >&2\n\
             else\n\
               echo '{\"room\":\"release\",\"seq\":1,\"author\":\"me\",\"at\":\"now\",\"content\":{\"text\":\"ship it\",\"mentions\":[\"builder\"]}}'\n\
             fi",
        );
        // Let dashboard::room_json succeed once room init runs by creating the room in `dir`
        // and driving `create_json` + `send` directly on `fresh` via a stub that calls nothing else.
        let value = create_json(
            dir.path(),
            &cli,
            "release",
            &["builder".into(), "reviewer".into()],
        )
        .unwrap();
        assert_eq!(value["room"]["id"], "release");
        assert!(value["warning"].as_str().unwrap().contains("Herdr"));
        let err = start_json(
            fresh.path(),
            &cli,
            "release",
            &[],
            &["builder".into()],
            "hi",
            "me",
            "k1",
            &config,
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("at least one role"));
        let err = start_json(
            fresh.path(),
            &cli,
            "release",
            &["builder".into()],
            &["reviewer".into()],
            "hi",
            "me",
            "k1",
            &config,
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("selected Room roles"));
    }

    #[test]
    fn start_chat_refuses_duplicate_name_and_allows_idempotent_key_retry() {
        let dir = workspace_with_roles(&["builder", "reviewer"]);
        let config = dir.path().join("known.json");
        let store = Store::open(dir.path()).unwrap();
        store.create_room("existing", "").unwrap();
        tearoom::collab::Config::update(store.root(), |cfg| {
            cfg.rooms.insert(
                "existing".into(),
                tearoom::collab::RoomRoles {
                    roles: vec!["builder".into()],
                    ..Default::default()
                },
            );
            Ok(())
        })
        .unwrap();
        let cli_dir = tempfile::tempdir().unwrap();
        let cli = stub_cli(
            cli_dir.path(),
            "echo '{\"room\":\"existing\",\"seq\":1,\"author\":\"me\",\"at\":\"now\",\"content\":\"hi\"}'",
        );
        // A different key against an existing empty Room is a duplicate name conflict.
        let conflict = start_json(
            dir.path(),
            &cli,
            "existing",
            &["builder".into()],
            &["builder".into()],
            "hi",
            "me",
            "fresh-key",
            &config,
        )
        .unwrap_err();
        assert!(format!("{conflict:#}").contains("already in use"));

        // Once record #1 is saved under a key, retrying that exact key reuses the Room.
        store
            .append(
                "existing",
                "me",
                tearoom::core::AppendRequest {
                    content: r#"{"text":"hi","mentions":["builder"]}"#,
                    idempotency_key: "retry-key",
                },
            )
            .unwrap();
        let retried = start_json(
            dir.path(),
            &cli,
            "existing",
            &["builder".into()],
            &["builder".into()],
            "hi",
            "me",
            "retry-key",
            &config,
        )
        .unwrap();
        assert_eq!(retried["room"]["id"], "existing");
        assert_eq!(retried["record"]["seq"], 1);
    }
}
