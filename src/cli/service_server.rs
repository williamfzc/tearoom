//! Runs the per-user socket and the Format-6 workspace pump.

use super::hc_recovery::{advance_recovery_gate, enter_recovering_on_unreachable, HcHealth};
use super::keep_awake::KeepAwake;
use super::{identity, read_state, DesiredState, Identity, Request, ServiceState};
use crate::collab::dispatch::{worker_needs_pump, Dispatcher, WakeScheduler};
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
use super::shutdown::{hc_runtime_strict, report_cleanup, stop};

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
    if state.workspace.is_some() {
        state.pid = Some(std::process::id());
        let _ = super::write_state(&state);
    }
    let idle_seconds = parse_idle_seconds(std::env::var("TEAROOM_IDLE_SECS").ok().as_deref());
    let idle_label = idle_seconds.map_or_else(|| "disabled".to_owned(), |secs| secs.to_string());
    super::append_log(
        "INFO",
        &format!(
            "service started (pid={}, socket={}, idle_secs={idle_label})",
            std::process::id(),
            socket.display()
        ),
    );
    let mut pump = None;
    let mut hc_health = HcHealth::Healthy;
    let mut last_pump_error: Option<String> = None;
    loop {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let result = (|| -> Result<Value> {
                    let input = super::read_line(&mut stream, Duration::from_secs(2))?;
                    let request: Request = serde_json::from_str(&input)?;
                    actions::handle(request, &mut state, &mut hc_health)
                })();
                let response = match result {
                    Ok(value) => json!({"ok": true, "result": value}),
                    Err(error) => {
                        let detail = format!("{error:#}");
                        super::append_log("WARN", &format!("request failed: {detail}"));
                        json!({"ok": false, "error": detail})
                    }
                };
                if response["result"]["exited"] == true {
                    let errors: Vec<String> =
                        serde_json::from_value(response["result"]["cleanup_errors"].clone())
                            .unwrap_or_default();
                    let _ = fs::remove_file(&socket);
                    drop(listener);
                    if let Err(error) =
                        stream.write_all(serde_json::to_string(&response)?.as_bytes())
                    {
                        super::append_log("WARN", &format!("write response failed: {error}"));
                    }
                    return report_cleanup(errors);
                }
                if let Err(error) = stream.write_all(serde_json::to_string(&response)?.as_bytes()) {
                    super::append_log("WARN", &format!("write response failed: {error}"));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(error) => super::append_log("WARN", &format!("accept failed: {error}")),
        }

        if !state.stopping {
            match pulse(&mut state, &mut pump, &mut hc_health, idle_seconds) {
                Ok(Pulse::Stop(reason)) => match super::try_operation_lock() {
                    Ok(Some(_operation)) => {
                        super::append_log("INFO", &format!("{reason}; stopping service"));
                        state.desired_state = DesiredState::Stopped;
                        state.pid = None;
                        let errors = stop(&mut state)?;
                        if !errors.is_empty() {
                            super::append_log(
                                "ERROR",
                                &format!("stop cleanup errors: {}", errors.join("; ")),
                            );
                        }
                        let _ = fs::remove_file(&socket);
                        drop(listener);
                        return report_cleanup(errors);
                    }
                    Ok(None) => {}
                    Err(error) => super::append_log(
                        "WARN",
                        &format!("could not acquire operation lock for stop: {error:#}"),
                    ),
                },
                Ok(Pulse::Continue) => {
                    if last_pump_error.take().is_some() {
                        super::append_log("INFO", "workspace pump recovered");
                        let _ = super::write_state(&state);
                    }
                }
                Err(error) => {
                    let detail = format!("workspace pump delayed: {error:#}");
                    if let Some(ws) = &mut state.workspace {
                        ws.error = detail.clone();
                    }
                    if last_pump_error.as_deref() != Some(detail.as_str()) {
                        super::append_log("ERROR", &detail);
                        last_pump_error = Some(detail);
                        let _ = super::write_state(&state);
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
    keep_awake: KeepAwake,
    quiet_since: Option<Instant>,
}

fn parse_idle_seconds(raw: Option<&str>) -> Option<u64> {
    match raw.and_then(|s| s.trim().parse::<u64>().ok()) {
        Some(0) => None,
        Some(secs) => Some(secs),
        None => Some(1800),
    }
}

enum Pulse {
    Continue,
    Stop(String),
}

fn pulse(
    state: &mut ServiceState,
    current: &mut Option<WorkspacePump>,
    hc_health: &mut HcHealth,
    idle_seconds: Option<u64>,
) -> Result<Pulse> {
    let Some(ws) = state.workspace.as_mut() else {
        *current = None;
        return Ok(Pulse::Continue);
    };
    if super::workspace_stale(ws) {
        let root = ws.root.display().to_string();
        *current = None;
        return Ok(Pulse::Stop(format!(
            "registered workspace {root} was removed or replaced"
        )));
    }
    if identity(&ws.root)? != ws.identity {
        bail!("workspace identity changed at {}", ws.root.display());
    }
    if current
        .as_ref()
        .is_none_or(|pump| pump.identity != ws.identity)
    {
        let runtime = hc_runtime_strict(ws)?;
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
            keep_awake: KeepAwake::system(),
            quiet_since: None,
        });
    }
    let pump = current.as_mut().expect("initialized workspace pump");
    if !advance_recovery_gate(
        state,
        hc_health,
        &pump.dispatcher.runtime,
        &pump.dispatcher.store,
        &mut pump.workers,
        &mut pump.wakes,
        &mut pump.inbox,
    )? {
        pump.keep_awake.set(false);
        pump.quiet_since = None;
        return Ok(Pulse::Continue);
    }

    let ws = state.workspace.as_mut().expect("checked workspace");
    let now = chrono::Utc::now();
    let dispatcher = &mut pump.dispatcher;
    let worker_result = dispatcher.pump(&mut pump.workers);
    if let Some(note) = pump.workers.take_disconnect_note() {
        super::append_log("WARN", &format!("worker event stream reset: {note}"));
    }
    if let Err(ref error) = worker_result {
        if enter_recovering_on_unreachable(hc_health, ws, error) {
            let _ = super::write_state(state);
            pump.quiet_since = None;
            return Ok(Pulse::Continue);
        }
    }
    let wake_result = pump.wakes.tick(&dispatcher.store, &dispatcher.runtime, now);
    if let Err(ref error) = wake_result {
        if enter_recovering_on_unreachable(hc_health, ws, error) {
            let _ = super::write_state(state);
            pump.quiet_since = None;
            return Ok(Pulse::Continue);
        }
    }
    let bot_idle_ms = idle_seconds.unwrap_or(1800).saturating_mul(1000);
    let inbox_result = pump.inbox.tick(
        &dispatcher.store,
        &dispatcher.runtime,
        now.timestamp_millis().max(0) as u64,
        bot_idle_ms,
    );
    if let Err(ref error) = inbox_result {
        if enter_recovering_on_unreachable(hc_health, ws, error) {
            let _ = super::write_state(state);
            pump.quiet_since = None;
            return Ok(Pulse::Continue);
        }
    }
    let mut errors = Vec::new();
    if let Err(error) = worker_result {
        errors.push(format!("worker: {error:#}"));
    }
    if let Err(error) = wake_result {
        errors.push(format!("wake: {error:#}"));
    }
    let has_inbox = match inbox_result {
        Ok(active) => active,
        Err(error) => {
            errors.push(format!("inbox: {error:#}"));
            false
        }
    };
    if !errors.is_empty() {
        bail!("{}", errors.join("; "));
    }
    let has_workers = dispatcher
        .store
        .list_workers(None)?
        .iter()
        .any(worker_needs_pump);
    pump.keep_awake
        .sync(&dispatcher.store, has_workers, pump.wakes.has_running())?;
    ws.error.clear();
    if has_inbox || has_workers || pump.wakes.has_open() {
        pump.quiet_since = None;
        return Ok(Pulse::Continue);
    }
    let Some(limit) = idle_seconds else {
        pump.quiet_since = None;
        return Ok(Pulse::Continue);
    };
    if pump.quiet_since.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(limit) {
        Ok(Pulse::Stop("idle timeout reached".into()))
    } else {
        Ok(Pulse::Continue)
    }
}

#[cfg(test)]
mod tests {
    use super::parse_idle_seconds;

    #[test]
    fn idle_seconds_zero_disables_auto_exit() {
        assert_eq!(parse_idle_seconds(None), Some(1800));
        assert_eq!(parse_idle_seconds(Some("bad")), Some(1800));
        assert_eq!(parse_idle_seconds(Some("0")), None);
        assert_eq!(parse_idle_seconds(Some(" 0 ")), None);
        assert_eq!(parse_idle_seconds(Some("42")), Some(42));
    }
}
