//! Resolves scoped live terminals and relays one detachable hc viewer to Tauri.
use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tauri::{ipc::Channel, State};
use tearoom::hc::attach::{PanelEvent, PanelStream};
use tearoom::hc::HcClient;
pub use tearoom_server::workspace::terminal_target::WakeTarget;
use tearoom_server::workspace::terminal_target::{panel_info as ws_panel_info, Target};

#[derive(Default)]
pub struct TerminalState {
    viewer: Mutex<Viewer>,
}

#[derive(Default)]
struct Viewer {
    generation: u32,
    active: Option<(u32, Arc<PanelStream>)>,
}

impl TerminalState {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Viewer> {
        self.viewer.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn begin(&self) -> Result<u32> {
        let mut viewer = self.lock();
        viewer.generation = viewer
            .generation
            .checked_add(1)
            .context("terminal viewer IDs exhausted")?;
        Ok(viewer.generation)
    }

    fn replace(&self, generation: u32, stream: Arc<PanelStream>) -> Result<()> {
        let mut viewer = self.lock();
        if generation != viewer.generation {
            stream.detach();
            bail!("a newer terminal viewer replaced this request");
        }
        if let Some((_, old)) = viewer.active.replace((generation, stream)) {
            old.detach();
        }
        Ok(())
    }

    fn stream(&self, session: u32) -> Option<Arc<PanelStream>> {
        self.lock()
            .active
            .as_ref()
            .filter(|(id, _)| *id == session)
            .map(|(_, stream)| Arc::clone(stream))
    }

    fn detach(&self, session: u32) {
        let mut viewer = self.lock();
        if viewer.active.as_ref().is_some_and(|(id, _)| *id == session) {
            if let Some((_, stream)) = viewer.active.take() {
                stream.detach();
            }
        }
    }
}

#[tauri::command]
pub async fn panel_info(
    project: Option<String>,
    task: Option<String>,
    bot: Option<String>,
    worker: Option<String>,
    wake: Option<WakeTarget>,
    include_context: Option<bool>,
) -> Result<Value, String> {
    ws_panel_info(project, task, bot, worker, wake, include_context).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn attach_panel(
    state: State<'_, Arc<TerminalState>>,
    project: Option<String>,
    task: Option<String>,
    bot: Option<String>,
    worker: Option<String>,
    wake: Option<WakeTarget>,
    cols: u16,
    rows: u16,
    on: Channel<Value>,
) -> Result<Value, String> {
    let state = Arc::clone(state.inner());
    let generation = state.begin().map_err(|error| error.to_string())?;
    tauri::async_runtime::spawn_blocking(move || -> Result<Value> {
        let target = Target::resolve(
            project.as_deref(),
            task.as_deref(),
            bot.as_deref(),
            worker.as_deref(),
            wake,
        )?;
        let client = HcClient::from_env()?;
        let terminal = target.live(&client)?.context("terminal is not running")?;
        let address = terminal["address"]
            .as_str()
            .context("terminal address missing")?;
        let relay = move |event| {
            let value = match event {
                PanelEvent::Data(bytes) => json!({"t": "data", "d": STANDARD.encode(bytes)}),
                PanelEvent::Closed(reason) => json!({"t": "close", "reason": reason}),
            };
            let _ = on.send(value);
        };
        let stream =
            tearoom::hc::attach::attach(client.socket(), address, cols, rows, 1000, relay)?;
        state.replace(generation, Arc::new(stream))?;
        Ok(json!({"session": generation, "panel": target.name}))
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub fn terminal_write(
    state: State<'_, Arc<TerminalState>>,
    session: u32,
    data: String,
) -> Result<(), String> {
    let bytes = STANDARD
        .decode(data)
        .map_err(|error| format!("bad input encoding: {error}"))?;
    state
        .stream(session)
        .ok_or("this panel stream is already closed")?
        .write(&bytes)
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub fn terminal_resize(
    state: State<'_, Arc<TerminalState>>,
    session: u32,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    state
        .stream(session)
        .ok_or("this panel stream is already closed")?
        .resize(cols, rows)
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub fn detach_panel(state: State<'_, Arc<TerminalState>>, session: u32) {
    state.detach(session);
}
