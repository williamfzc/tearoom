//! Background service loop: serves the Unix socket, pumps the single workspace,
//! and exits once the workspace has been idle for the configured limit.
use super::{identity, read_state, write_state, Request, ServiceState};
use crate::collab::dispatch::{idle_limit, Dispatcher, IdleClock};
use crate::store::Store;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::os::unix::net::UnixListener;
use std::time::Duration;

#[path = "service_actions.rs"]
pub(super) mod actions;
use super::shutdown::{cleanup, hc_runtime_for, mark_uncertain, report_cleanup};
use actions::handle;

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
    listener
        .set_nonblocking(true)
        .context("set local service socket nonblocking")?;

    let mut state = read_state()?;
    if let Some(ws) = &mut state.workspace {
        match identity(&ws.root) {
            Ok(now) if now == ws.identity => match mark_uncertain(&ws.root) {
                Ok(()) if !ws.error.starts_with("cleanup failed:") => ws.error.clear(),
                Ok(()) => {}
                Err(error) => ws.error = format!("recovery paused: {error:#}"),
            },
            Ok(_) => ws.error = format!("workspace identity changed at {}", ws.root.display()),
            Err(error) => {
                ws.error = format!("workspace unavailable at {}: {error}", ws.root.display())
            }
        }
    }
    write_state(&state)?;

    let mut idle = IdleClock::new(idle_limit());
    loop {
        if let Ok((mut stream, _)) = listener.accept() {
            let result = (|| -> Result<Value> {
                let input = super::read_line(&mut stream, Duration::from_secs(2))?;
                let request: Request = serde_json::from_str(&input)?;
                handle(request, &mut state)
            })();
            let response = match result {
                Ok(value) => json!({"ok": true, "result": value}),
                Err(error) => json!({"ok": false, "error": error.to_string()}),
            };
            let _ = stream.write_all(serde_json::to_string(&response)?.as_bytes());
            if response["result"]["exited"] == true {
                let errors = response["result"]["cleanup_errors"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect();
                let _ = fs::remove_file(socket);
                return report_cleanup(errors);
            }
        }
        if !state.stopping {
            if let Some(errors) = pump_workspace(&mut state, &mut idle) {
                let _ = fs::remove_file(socket);
                return report_cleanup(errors);
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Pumps the workspace; `Some(cleanup errors)` means it has been idle for the
/// whole limit and the service should exit now.
fn pump_workspace(state: &mut ServiceState, idle: &mut IdleClock) -> Option<Vec<String>> {
    let Some(ws) = &mut state.workspace else {
        return None;
    };
    if ws.error.starts_with("workspace identity") || ws.error.starts_with("workspace unavailable") {
        return None;
    }
    if !matches!(identity(&ws.root), Ok(found) if found == ws.identity) {
        ws.error = format!("workspace identity changed at {}", ws.root.display());
        return None;
    }
    if ws.error.starts_with("recovery paused") {
        if let Err(error) = mark_uncertain(&ws.root) {
            ws.error = format!("recovery paused: {error:#}");
            return None;
        }
        ws.error.clear();
    }
    let mut idle_exit = false;
    let result = (|| -> Result<()> {
        let store = Store::open(&ws.root)?;
        if !matches!(identity(store.root()), Ok(found) if found == ws.identity) {
            bail!("workspace identity changed while opening the dispatcher");
        }
        if std::env::var_os("HC_TERMINAL_ID").is_none() {
            bail!("hc did not provide a parent terminal ID; refusing to launch unmanaged Agents");
        }
        let dispatcher = Dispatcher {
            store: store.clone(),
            runtime: hc_runtime_for(ws)?,
        };
        dispatcher.pump()?;
        dispatcher.release_idle(idle)?;
        if matches!(
            idle.workspace_idle_for(&store)?,
            Some(idle_for) if idle_for >= idle.limit()
        ) {
            idle_exit = true;
        }
        Ok(())
    })();
    ws.error = result
        .err()
        .map_or_else(String::new, |e| format!("dispatch delayed: {e:#}"));
    if !idle_exit {
        return None;
    }
    // The same cleanup as an explicit stop; a failure only delays the exit.
    let errors = cleanup(state);
    if let Some(error) = errors.first() {
        if let Some(ws) = &mut state.workspace {
            ws.error = format!("idle exit delayed: {error}");
        }
        return None;
    }
    state.workspace = None;
    let _ = write_state(state);
    Some(Vec::new())
}
