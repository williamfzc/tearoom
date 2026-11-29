//! The role-panel terminal drawer: tauri commands over the framed
//! `terminal.attach` client in `tearoom::hc::attach`. The PTY lives in
//! herdr-core; this app is just another viewer, as Herdr's panes are.

use anyhow::Result;
use base64::Engine as _;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tauri::ipc::Channel;
use tauri::State;
use tearoom::collab::panel_name;
use tearoom::hc;
use tearoom::hc::attach::{PanelEvent, PanelStream};
use tearoom::store::Store;

use crate::task_directory::branch_at;

/// Live role-panel streams, one per open drawer. Managed as an `Arc` so the
/// attach relay can run off the main thread.
pub struct TerminalState {
    sessions: Mutex<HashMap<u32, Arc<PanelStream>>>,
}

impl Default for TerminalState {
    fn default() -> Self {
        Self::new()
    }
}

impl TerminalState {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
        }
    }

    /// Keeps at most one live drawer: opening a new panel detaches the old.
    fn replace(&self, stream: Arc<PanelStream>) -> u32 {
        let mut sessions = self.sessions.lock().unwrap();
        let id = (sessions.keys().max().copied().unwrap_or(0) + 1).max(1);
        for old in sessions.values() {
            old.detach();
        }
        sessions.clear();
        sessions.insert(id, stream);
        id
    }

    fn take(&self, id: u32) -> Option<Arc<PanelStream>> {
        self.sessions.lock().unwrap().remove(&id)
    }
}

/// Whether a role has a live panel, and its health if so.
#[tauri::command]
pub async fn panel_info(
    root: String,
    room: String,
    role: String,
    include_context: Option<bool>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let client = hc::HcClient::from_env().map_err(|error| error.to_string())?;
        panel_info_json(
            Path::new(&root),
            &room,
            &role,
            include_context.unwrap_or(false),
            &client,
        )
        .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("panel lookup failed: {e}"))?
}

fn panel_info_json(
    root: &Path,
    room: &str,
    role: &str,
    include_context: bool,
    client: &hc::HcClient,
) -> Result<Value> {
    let store = Store::open(root)?;
    let id = store.resolve_room(room)?;
    let panel = panel_name(store.root(), &id, role)?;
    let details = match client.call_existing(
        "terminal.get",
        json!({ "terminal": panel }),
        std::time::Duration::from_secs(5),
    ) {
        Ok(terminal) if terminal["state"] == "live" => Some(terminal),
        Ok(_) => None,
        Err(error) if error.is_not_found() => None,
        Err(hc::HcError::Connect(error))
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) =>
        {
            None
        }
        Err(error) => return Err(error.into()),
    };
    let definition = tearoom::collab::Config::load(store.root())?
        .roles
        .get(role)
        .map(|role| role.model.clone())
        .unwrap_or_default();
    let delivery = unresolved_delivery(store.root(), &id, role);
    let mut value = match details {
        Some(terminal) => {
            let report = tearoom::collab::terminal_report(&terminal);
            let cwd = terminal["cwd"].as_str().filter(|path| !path.is_empty());
            let status = report.state.unwrap_or(if report.reported {
                "unknown"
            } else {
                "unreported"
            });
            json!({
                "panel": panel,
                "live": true,
                "status": status,
                "activity": report.msg.filter(|text| !text.trim().is_empty()),
                "reason": report.kind.filter(|kind| !kind.trim().is_empty()),
                "progress": report.progress,
                "title": terminal["title"],
                "directory": cwd,
                "branch": cwd.filter(|_| include_context).and_then(|path| branch_at(Path::new(path))),
            })
        }
        None => {
            let binding_error = (include_context && tearoom::tasks::is_catalog(&store))
                .then(|| tearoom::tasks::launch_binding(&store, &id).err())
                .flatten()
                .map(|error| format!("{error:#}"));
            let delivery_error = delivery
                .as_ref()
                .filter(|(kind, _, error)| {
                    !error.trim().is_empty()
                        && (*kind == "unknown" || !error.trim().ends_with("remains queued"))
                })
                .map(|(_, _, error)| error.trim().to_owned());
            let launch_error = binding_error.or(delivery_error);
            json!({ "panel": panel, "live": false, "launchError": launch_error })
        }
    };
    if let Some((kind, seq, error)) = delivery {
        value["deliveryState"] = json!(kind);
        value["deliverySeq"] = json!(seq);
        if !error.trim().is_empty() {
            value["deliveryError"] = json!(error);
        }
    }
    if !definition.is_empty() {
        value["model"] = json!(definition);
    }
    Ok(value)
}

fn unresolved_delivery(root: &Path, room: &str, role: &str) -> Option<(&'static str, u64, String)> {
    let state = tearoom::collab::state::DispatchState::load(root).ok()?;
    state
        .intents
        .iter()
        .filter(|intent| intent.room == room)
        .flat_map(|intent| {
            intent
                .deliveries
                .iter()
                .map(|delivery| (intent.seq, delivery))
        })
        .find_map(|(seq, delivery)| {
            if delivery.role != role {
                return None;
            }
            let kind = match delivery.state {
                tearoom::collab::state::DeliveryState::Pending => "pending",
                tearoom::collab::state::DeliveryState::Submitting => "submitting",
                tearoom::collab::state::DeliveryState::Unknown => "unknown",
                tearoom::collab::state::DeliveryState::Submitted
                | tearoom::collab::state::DeliveryState::Completed
                | tearoom::collab::state::DeliveryState::Skipped => return None,
            };
            Some((kind, seq, delivery.error.clone()))
        })
}

/// Opens a viewer stream on a role's panel and relays frames to `on`.
#[tauri::command]
pub async fn attach_panel(
    state: State<'_, Arc<TerminalState>>,
    root: String,
    room: String,
    role: String,
    cols: u16,
    rows: u16,
    on: Channel<Value>,
) -> Result<Value, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        attach_json(&state, Path::new(&root), &room, &role, cols, rows, on)
    })
    .await
    .map_err(|e| format!("attach task failed: {e}"))?
    .map_err(|e| format!("{e:#}"))
}

fn attach_json(
    state: &TerminalState,
    root: &Path,
    room: &str,
    role: &str,
    cols: u16,
    rows: u16,
    on: Channel<Value>,
) -> Result<Value> {
    let store = Store::open(root)?;
    let id = store.resolve_room(room)?;
    let panel = panel_name(store.root(), &id, role)?;
    let client = hc::HcClient::from_env()?;
    let socket = client.socket().to_path_buf();

    let relay = move |event: PanelEvent| match event {
        PanelEvent::Data(bytes) => {
            let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
            let _ = on.send(json!({ "t": "data", "d": encoded }));
        }
        PanelEvent::Closed(reason) => {
            let _ = on.send(json!({ "t": "close", "reason": reason }));
        }
    };
    let stream = Arc::new(hc::attach::attach(
        &socket, &panel, cols, rows, 1000, relay,
    )?);
    let session = state.replace(stream.clone());

    Ok(json!({ "session": session, "panel": panel }))
}

/// Types bytes into the panel (DATA frames), as a Herdr pane would.
#[tauri::command]
pub fn terminal_write(
    state: State<'_, Arc<TerminalState>>,
    session: u32,
    data: String,
) -> Result<(), String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| format!("bad input encoding: {e}"))?;
    stream(&state, session)?
        .write(&bytes)
        .map_err(|e| format!("{e:#}"))
}

/// Resizes this viewer, which the core forwards to the panel.
#[tauri::command]
pub fn terminal_resize(
    state: State<'_, Arc<TerminalState>>,
    session: u32,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    stream(&state, session)?
        .resize(cols, rows)
        .map_err(|e| format!("{e:#}"))
}

/// Closes the drawer's stream; the panel itself keeps running.
#[tauri::command]
pub fn detach_panel(state: State<'_, Arc<TerminalState>>, session: u32) -> Result<(), String> {
    if let Some(stream) = state.take(session) {
        stream.detach();
    }
    Ok(())
}

fn stream(state: &TerminalState, session: u32) -> Result<Arc<PanelStream>, String> {
    state
        .sessions
        .lock()
        .unwrap()
        .get(&session)
        .cloned()
        .ok_or_else(|| "this panel stream is already closed".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    /// A stub hc socket that refuses every request the way a core without
    /// that terminal does, so the not-live branch is exercised.
    fn stub_hc_without_terminals(socket: &Path) -> hc::HcClient {
        let listener = UnixListener::bind(socket).unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut writer = stream.try_clone().unwrap();
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    let request: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
                    let reply = json!({
                        "jsonrpc": "2.0",
                        "id": request["id"],
                        "error": {"code": -32601, "data": {"kind": "not_found"}},
                    });
                    let _ = writeln!(writer, "{reply}");
                }
            }
        });
        hc::HcClient::new(socket)
    }

    #[test]
    fn panel_info_carries_the_role_model_only_when_set() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::init(dir.path()).unwrap();
        let room = store.create_room("solo", "").unwrap();
        tearoom::collab::Config::update(store.root(), |config| {
            config.roles.insert(
                "builder".into(),
                tearoom::collab::Role {
                    agent_type: "probe".into(),
                    command: vec!["true".into()],
                    model: "example-model".into(),
                    ..Default::default()
                },
            );
            config.roles.insert(
                "reviewer".into(),
                tearoom::collab::Role {
                    agent_type: "probe".into(),
                    command: vec!["true".into()],
                    ..Default::default()
                },
            );
            config.rooms.insert(
                room.id.clone(),
                tearoom::collab::RoomRoles {
                    roles: vec!["builder".into(), "reviewer".into()],
                    ..Default::default()
                },
            );
            Ok(())
        })
        .unwrap();
        let client = hc::HcClient::new(dir.path().join("absent.sock"));
        // A fresh Store without a running hc core can still report the model.
        let builder = panel_info_json(dir.path(), &room.id, "builder", false, &client).unwrap();
        assert_eq!(builder["live"], false);
        assert_eq!(builder["model"], "example-model");
        let reviewer = panel_info_json(dir.path(), &room.id, "reviewer", false, &client).unwrap();
        assert!(reviewer.get("model").is_none(), "{reviewer}");
    }

    #[test]
    fn panel_info_surfaces_pending_and_unknown_delivery_states() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::init(dir.path()).unwrap();
        let room = store.create_room("solo", "").unwrap();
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
                room.id.clone(),
                tearoom::collab::RoomRoles {
                    roles: vec!["builder".into(), "reviewer".into()],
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
                text: "start".into(),
                deliveries: vec![
                    tearoom::collab::state::Delivery {
                        role: "builder".into(),
                        panel: "tr-b".into(),
                        state: tearoom::collab::state::DeliveryState::Pending,
                        error: "panel not ready; task remains queued".into(),
                    },
                    tearoom::collab::state::Delivery {
                        role: "reviewer".into(),
                        panel: "tr-r".into(),
                        state: tearoom::collab::state::DeliveryState::Unknown,
                        error: "hc did not confirm that the task started".into(),
                    },
                ],
            }],
            ..Default::default()
        }
        .save(store.root())
        .unwrap();
        let client = stub_hc_without_terminals(&dir.path().join("hc.sock"));
        let builder = panel_info_json(dir.path(), &room.id, "builder", false, &client).unwrap();
        assert_eq!(builder["deliveryState"], "pending");
        assert!(builder["launchError"].is_null(), "{builder}");
        let reviewer = panel_info_json(dir.path(), &room.id, "reviewer", false, &client).unwrap();
        assert_eq!(reviewer["deliveryState"], "unknown");
        assert_eq!(
            reviewer["launchError"],
            "hc did not confirm that the task started"
        );
    }

    #[test]
    fn panel_info_keeps_unknown_delivery_visible_for_a_reported_live_panel() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::init(dir.path()).unwrap();
        let room = store.create_room("solo", "").unwrap();
        let panel = panel_name(store.root(), &room.id, "builder").unwrap();
        tearoom::collab::Config::update(store.root(), |config| {
            config.roles.insert(
                "builder".into(),
                tearoom::collab::Role {
                    agent_type: "codex".into(),
                    command: vec!["codex".into(), "--no-daemon".into()],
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
                text: "start".into(),
                deliveries: vec![tearoom::collab::state::Delivery {
                    role: "builder".into(),
                    panel: panel.clone(),
                    state: tearoom::collab::state::DeliveryState::Unknown,
                    error: "hc did not confirm that the task started".into(),
                }],
            }],
            ..Default::default()
        }
        .save(store.root())
        .unwrap();

        let socket = dir.path().join("hc-live.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut writer = stream.try_clone().unwrap();
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    let request: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
                    let reply = json!({
                        "jsonrpc": "2.0",
                        "id": request["id"],
                        "result": {
                            "name": panel,
                            "state": "live",
                            "reported": true,
                            "status": { "state": "idle", "kind": "ready", "msg": "ready" },
                            "cwd": "/tmp"
                        },
                    });
                    let _ = writeln!(writer, "{reply}");
                }
            }
        });

        let client = hc::HcClient::new(socket);
        let info = panel_info_json(dir.path(), &room.id, "builder", false, &client).unwrap();
        assert_eq!(info["live"], true);
        assert_eq!(info["status"], "idle");
        assert_eq!(info["reason"], "ready");
        assert_eq!(info["deliveryState"], "unknown");
        assert_eq!(info["deliverySeq"], 1);
        assert_eq!(
            info["deliveryError"],
            "hc did not confirm that the task started"
        );
    }
}
