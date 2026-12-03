//! Live Bot-panel drawer: Tauri commands over framed `terminal.attach` (`tearoom::hc::attach`).
use anyhow::Result;
use base64::Engine as _;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use tauri::ipc::Channel;
use tauri::State;
use tearoom::collab::{panel_name, terminal_report};
use tearoom::hc;
use tearoom::hc::attach::{PanelEvent, PanelStream};
use tearoom::store::dispatch_db::DeliveryState;
use tearoom::store::Store;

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

#[tauri::command]
pub async fn panel_info(
    room: String,
    bot: String,
    include_context: Option<bool>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let client = hc::HcClient::from_env().map_err(|e| e.to_string())?;
        panel_info_json(&room, &bot, include_context.unwrap_or(false), &client)
            .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("panel lookup failed: {e}"))?
}

pub(crate) fn panel_info_json(
    room_ref: &str,
    bot_ref: &str,
    include_context: bool,
    client: &hc::HcClient,
) -> Result<Value> {
    let store = crate::room_commands::cached_store(&Store::workspace_root()?)?;
    let room = store.resolve_room(room_ref)?;
    let bot = store.resolve_bot(bot_ref)?;
    let panel = panel_name(store.root(), &room.id, &bot.id)?;
    let details = match client.call_existing(
        "terminal.get",
        json!({ "terminal": panel }),
        std::time::Duration::from_millis(800),
    ) {
        Ok(term) if term["state"] == "live" => Some(term),
        Ok(_) => None,
        Err(err) if err.is_not_found() => None,
        Err(hc::HcError::Connect(e))
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) =>
        {
            None
        }
        Err(err) => return Err(err.into()),
    };
    let delivery = unresolved_delivery(&store, &room.id, &bot.id);
    let mut value = match details {
        Some(term) => {
            let report = terminal_report(&term);
            let cwd = term["cwd"].as_str().filter(|p| !p.is_empty());
            let status = report.state.unwrap_or(if report.reported {
                "unknown"
            } else {
                "unreported"
            });
            json!({
                "panel": panel,
                "live": true,
                "status": status,
                "activity": report.msg.filter(|t| !t.trim().is_empty()),
                "reason": report.kind.filter(|k| !k.trim().is_empty()),
                "progress": report.progress,
                "title": term["title"],
                "directory": cwd,
                "branch": cwd.filter(|_| include_context).and_then(|p| git_branch_at(Path::new(p))),
            })
        }
        None => {
            let launch_error = delivery
                .as_ref()
                .filter(|(kind, _, err)| !err.trim().is_empty() && *kind == "unknown")
                .map(|(_, _, err)| err.trim().to_owned());
            json!({ "panel": panel, "live": false, "launchError": launch_error })
        }
    };
    if let Some((kind, seq, err)) = delivery {
        value["deliveryState"] = json!(kind);
        value["deliverySeq"] = json!(seq);
        if !err.trim().is_empty() {
            value["deliveryError"] = json!(err);
        }
    }
    value["command"] = json!(bot.command);
    Ok(value)
}

fn unresolved_delivery(
    store: &Store,
    room_id: &str,
    bot_id: &str,
) -> Option<(&'static str, u64, String)> {
    let rows = store.list_deliveries(Some(room_id)).ok()?;
    rows.into_iter().find_map(|d| {
        if d.bot_id != bot_id {
            return None;
        }
        let kind = match d.state {
            DeliveryState::Pending => "pending",
            DeliveryState::Submitting => "submitting",
            DeliveryState::Unknown => "unknown",
            DeliveryState::Submitted | DeliveryState::Completed | DeliveryState::Skipped => {
                return None
            }
        };
        Some((kind, d.seq, d.error))
    })
}

fn git_branch_at(path: &Path) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .filter(|b| !b.is_empty())
}

#[tauri::command]
pub async fn attach_panel(
    state: State<'_, Arc<TerminalState>>,
    room: String,
    bot: String,
    cols: u16,
    rows: u16,
    on: Channel<Value>,
) -> Result<Value, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || attach_json(&state, &room, &bot, cols, rows, on))
        .await
        .map_err(|e| format!("attach task failed: {e}"))?
        .map_err(|e| format!("{e:#}"))
}

fn attach_json(
    state: &TerminalState,
    room_ref: &str,
    bot_ref: &str,
    cols: u16,
    rows: u16,
    on: Channel<Value>,
) -> Result<Value> {
    let store = crate::room_commands::cached_store(&Store::workspace_root()?)?;
    let room = store.resolve_room(room_ref)?;
    let bot = store.resolve_bot(bot_ref)?;
    let panel = panel_name(store.root(), &room.id, &bot.id)?;
    let socket = hc::HcClient::from_env()?.socket().to_path_buf();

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
    let session = state.replace(stream);
    Ok(json!({ "session": session, "panel": panel }))
}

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
