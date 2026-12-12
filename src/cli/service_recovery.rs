//! Explicit service and hc recovery: restart the current workspace service,
//! or stop it, restart the embedded core through its own RPC, and re-register.
use super::control::{ensure_running_explicit, register};
use super::shutdown::stop as shutdown_stop;
use super::{call, operation_lock, read_state, socket};
use crate::hc::HcClient;
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

pub(super) fn stop() -> Result<Value> {
    let _operation = operation_lock()?;
    stop_locked()
}

pub(super) fn restart(root: &Path) -> Result<Value> {
    let _operation = operation_lock()?;
    let stopped = stop_locked()?;
    if stopped["stopped"] != true {
        bail!("service restart stopped with cleanup errors; retry 'tearoom service stop'");
    }
    ensure_running_explicit()?;
    register(root)?;
    let service = call(&json!({"action": "status"}))?;
    Ok(json!({"restarted": true, "service": service}))
}

pub(super) fn restart_hc(root: &Path, confirm: bool) -> Result<Value> {
    if !confirm {
        bail!("repeat with --confirm; restarting hc closes its terminals");
    }
    let _operation = operation_lock()?;
    let stopped = stop_locked()?;
    let client = HcClient::from_env()?;
    let socket = client.socket().to_path_buf();
    // A restart may close the connection before its reply. Polling proves the
    // core came back; a definite startup/connect refusal is not uncertain.
    if let Err(error) = client.call("server.restart", json!({}), Duration::from_secs(30)) {
        let definite_refusal = match &error {
            crate::hc::HcError::Configuration(_)
            | crate::hc::HcError::Startup(_)
            | crate::hc::HcError::Remote(_)
            | crate::hc::HcError::Unsupported => true,
            crate::hc::HcError::Connect(connect) => !matches!(
                connect.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ),
            _ => false,
        };
        if definite_refusal {
            return Err(error.into());
        }
    }
    let hc = wait_until_ready(&client)?;

    if stopped["stopped"] != true {
        let mut state = read_state()?;
        let errors = shutdown_stop(&mut state)?;
        if !errors.is_empty() {
            bail!(
                "hc restarted but service cleanup still fails: {}",
                errors.join("; ")
            );
        }
    }
    ensure_running_explicit()?;
    register(root)?;
    let service = call(&json!({"action": "status"}))?;
    Ok(json!({
        "restarted": true,
        "service": service,
        "hc": {"reachable": true, "socket": socket, "status": hc},
    }))
}

pub(super) fn status_with_hc(mut status: Value) -> Value {
    status["service"] = json!({
        "running": status["running"].clone(),
        "stopping": status["stopping"].clone(),
        "workspace": status["workspace"].clone(),
    });
    status["hc"] = hc_status();
    if status["hc"]["reachable"] == true {
        match super::sessions::sessions() {
            Ok(sessions) => status["hc"]["sessions"] = json!(sessions),
            Err(error) => status["hc"]["sessions_error"] = json!(error.to_string()),
        }
    }
    let last_error = status["workspace"]["error"]
        .as_str()
        .map(str::trim)
        .filter(|error| !error.is_empty());
    if let Some(error) = last_error {
        status["last_error"] = json!(error);
    }
    status
}

fn hc_status() -> Value {
    let client = match HcClient::from_env() {
        Ok(client) => client,
        Err(error) => {
            return json!({
                "reachable": false,
                "socket": Value::Null,
                "error": error.to_string(),
            })
        }
    };
    let socket = client.socket().to_string_lossy().to_string();
    match client.call_existing("server.status", json!({}), Duration::from_millis(800)) {
        Ok(status) => json!({"reachable": true, "socket": socket, "status": status}),
        Err(error) => json!({
            "reachable": false,
            "socket": socket,
            "error": error.to_string(),
        }),
    }
}

fn wait_until_ready(client: &HcClient) -> Result<Value> {
    let deadline = Instant::now() + Duration::from_secs(45);
    let mut last_error = None;
    while Instant::now() < deadline {
        match client.call_existing("server.status", json!({}), Duration::from_secs(2)) {
            Ok(status) => return Ok(status),
            Err(error) => {
                if matches!(
                    &error,
                    crate::hc::HcError::Connect(connect)
                        if matches!(connect.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused)
                ) {
                    // With no holder left to hand over to, restart can leave
                    // the socket absent. Explicit recovery starts the core.
                    let _ = client.start(Duration::from_secs(5));
                }
                last_error = Some(error.to_string());
            }
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    bail!(
        "hc did not become ready at {}: {}",
        client.socket().display(),
        last_error.unwrap_or_else(|| "timed out".into())
    )
}

fn stop_locked() -> Result<Value> {
    let workspace_label = read_state()
        .ok()
        .and_then(|s| s.workspace.map(|w| w.owner_label))
        .filter(|label| !label.is_empty())
        .or_else(|| {
            crate::store::Store::workspace_root()
                .ok()
                .and_then(|root| crate::collab::workspace_label(&root).ok())
        });
    if UnixStream::connect(socket()?).is_err() {
        let mut state = read_state()?;
        if state.workspace.is_none() && !state.stopping {
            super::sessions::clean_finished_tearoom(workspace_label.as_deref(), false);
            return Ok(json!({"running": false, "stopped": true}));
        }
        let errors = shutdown_stop(&mut state)?;
        super::sessions::clean_finished_tearoom(workspace_label.as_deref(), false);
        return Ok(json!({
            "running": false,
            "stopping": !errors.is_empty(),
            "stopped": errors.is_empty(),
            "cleanup_errors": errors,
        }));
    }
    let result = call(&json!({"action": "stop"}))?;
    super::sessions::clean_finished_tearoom(workspace_label.as_deref(), true);
    Ok(result)
}
