//! Runs the per-user socket and the Format-6 workspace pump.

use super::{identity, read_state, Identity, Request, ServiceState};
use crate::collab::dispatch::{Dispatcher, WakeScheduler};
use crate::collab::inbox::InboxPump;
use crate::collab::runtime::HcRuntime;
use crate::collab::worker_pump::WorkerPump;
use crate::store::Store;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::os::unix::net::UnixListener;
use std::time::{Duration, Instant};

#[path = "service_actions.rs"]
pub(super) mod actions;
use super::shutdown::{hc_runtime_for, report_cleanup, stop};

pub(super) fn serve() -> Result<()> {
    use fs2::FileExt;

    let state_dir = super::secure_state_dir()?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(state_dir.join("service.lock"))?;
    if lock.try_lock_exclusive().is_err() {
        return Ok(());
    }
    let socket = super::socket()?;
    if socket.exists() {
        fs::remove_file(&socket)?;
    }
    unsafe { libc::umask(0o077) };
    let listener = UnixListener::bind(&socket).context("bind local service socket")?;
    listener.set_nonblocking(true)?;

    let mut state = read_state()?;
    let idle_seconds = std::env::var("TEAROOM_IDLE_SECS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .unwrap_or(1800);
    let mut pump = None;
    loop {
        if let Ok((mut stream, _)) = listener.accept() {
            let result = (|| -> Result<Value> {
                let input = super::read_line(&mut stream, Duration::from_secs(2))?;
                let request: Request = serde_json::from_str(&input)?;
                actions::handle(request, &mut state)
            })();
            let response = match result {
                Ok(value) => json!({"ok": true, "result": value}),
                Err(error) => json!({"ok": false, "error": error.to_string()}),
            };
            let _ = stream.write_all(serde_json::to_string(&response)?.as_bytes());
            if response["result"]["exited"] == true {
                let errors: Vec<String> =
                    serde_json::from_value(response["result"]["cleanup_errors"].clone())
                        .unwrap_or_default();
                let _ = fs::remove_file(&socket);
                return report_cleanup(errors);
            }
        }

        if !state.stopping {
            match pulse(&mut state, &mut pump, idle_seconds) {
                Ok(true) => {
                    let errors = stop(&mut state)?;
                    let _ = fs::remove_file(&socket);
                    return report_cleanup(errors);
                }
                Ok(false) => {}
                Err(error) => {
                    if let Some(ws) = &mut state.workspace {
                        ws.error = format!("workspace pump delayed: {error:#}");
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

struct WorkspacePump {
    identity: Identity,
    dispatcher: Dispatcher<HcRuntime>,
    inbox: InboxPump,
    workers: WorkerPump,
    wakes: WakeScheduler,
    quiet_since: Option<Instant>,
}

fn pulse(
    state: &mut ServiceState,
    current: &mut Option<WorkspacePump>,
    idle_seconds: u64,
) -> Result<bool> {
    let Some(ws) = &mut state.workspace else {
        *current = None;
        return Ok(false);
    };
    if identity(&ws.root)? != ws.identity {
        bail!("workspace identity changed at {}", ws.root.display());
    }
    if current
        .as_ref()
        .is_none_or(|pump| pump.identity != ws.identity)
    {
        let runtime = hc_runtime_for(ws)?;
        if runtime.caller.is_none() {
            bail!("hc did not provide the service terminal's identity");
        }
        let store = Store::open(&ws.root)?;
        if identity(store.root())? != ws.identity {
            bail!("workspace identity changed while opening the Store");
        }
        *current = Some(WorkspacePump {
            identity: ws.identity.clone(),
            dispatcher: Dispatcher { store, runtime },
            inbox: InboxPump::default(),
            workers: WorkerPump::default(),
            wakes: WakeScheduler::default(),
            quiet_since: None,
        });
    }
    let pump = current.as_mut().expect("initialized workspace pump");
    let now = chrono::Utc::now();
    let dispatcher = &mut pump.dispatcher;
    let worker_result = dispatcher.pump(&mut pump.workers);
    let wake_result = pump.wakes.tick(&dispatcher.store, &dispatcher.runtime, now);
    let inbox_result = pump.inbox.tick(
        &dispatcher.store,
        &dispatcher.runtime,
        now.timestamp_millis().max(0) as u64,
        idle_seconds.saturating_mul(1000),
    );
    worker_result?;
    wake_result?;
    let has_inbox = inbox_result?;
    let has_workers = dispatcher
        .store
        .list_workers(None)?
        .iter()
        .any(|worker| worker.state.active() || !worker.cleaned_up);
    ws.error.clear();
    if has_inbox || has_workers || pump.wakes.has_open() {
        pump.quiet_since = None;
        return Ok(false);
    }
    Ok(pump.quiet_since.get_or_insert_with(Instant::now).elapsed()
        >= Duration::from_secs(idle_seconds))
}
