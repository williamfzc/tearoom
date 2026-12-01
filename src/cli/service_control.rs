//! Short-lived commands for activating and controlling the per-user service.
use super::server;
use super::{
    call, call_timeout, canonical_hc_socket, dir, identity, operation_lock, read_state,
    secure_state_dir, socket,
};
use crate::cli::{parse, print_json};
use anyhow::{bail, Result};
use serde_json::json;
use std::fs;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

pub(in crate::cli) fn activate(root: &Path) -> Result<()> {
    let _operation = operation_lock()?;
    ensure_running()?;
    register(root)
}

pub(in crate::cli) fn restart(root: &Path, room: &str, bot: &str, confirm: bool) -> Result<()> {
    let _operation = operation_lock()?;
    ensure_running()?;
    register(root)?;
    let result = call(&json!({
        "action": "restart",
        "root": fs::canonicalize(root)?,
        "room": room,
        "bot": bot,
        "confirm": confirm,
    }))?;
    println!(
        "restarted {} ({})",
        result["panel"].as_str().unwrap_or("panel"),
        result["status"].as_str().unwrap_or("unknown")
    );
    Ok(())
}

fn register(root: &Path) -> Result<()> {
    let root = fs::canonicalize(root)?;
    let identity = identity(&root)?;
    let client = crate::hc::HcClient::from_env()?;
    let hc_socket = canonical_hc_socket(client.socket())?;
    call(&json!({
        "action": "register",
        "root": root,
        "identity": identity,
        "hc_socket": hc_socket,
    }))?;
    Ok(())
}

fn ensure_running() -> Result<()> {
    if UnixStream::connect(socket()?).is_ok() {
        return Ok(());
    }
    secure_state_dir()?;
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let mut start_error = None;
    for _ in 0..100 {
        if call_timeout(&json!({"action": "status"}), Duration::from_secs(1)).is_ok() {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            break;
        }
        if let Err(error) = start_hc_service_terminal() {
            start_error = Some(error);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    match start_error {
        Some(error) => {
            Err(error
                .context("local Tearoom service did not start; workspace records remain saved"))
        }
        None => bail!("local Tearoom service did not start; workspace records remain saved"),
    }
}

fn start_hc_service_terminal() -> Result<bool> {
    let client = crate::hc::HcClient::from_env()?;
    let listed = client.call(
        "terminal.list",
        json!({"all": false}),
        Duration::from_secs(3),
    )?;
    if let Some(terminal) = listed["terminals"]
        .as_array()
        .and_then(|list| list.iter().find(|t| t["name"] == "tearoom-service"))
    {
        if terminal["labels"]["tearoom.service"] == "global" {
            return Ok(false);
        }
        bail!("an unverified hc terminal already uses the name tearoom-service; refusing to replace it");
    }
    let executable = std::env::current_exe()?;
    let mut argv = vec!["/usr/bin/env".to_owned()];
    for name in [
        "HOME",
        "PATH",
        "HC_SESSION",
        "HC_SOCKET",
        "TEAROOM_HOME",
        "XDG_CONFIG_HOME",
        "XDG_RUNTIME_DIR",
        "XDG_STATE_HOME",
    ] {
        if let Some(value) = std::env::var_os(name) {
            argv.push(format!("{name}={}", value.to_string_lossy()));
        }
    }
    argv.push(format!("TEAROOM_SERVICE_DIR={}", dir()?.to_string_lossy()));
    argv.extend([
        executable.to_string_lossy().into_owned(),
        "__service".into(),
    ]);
    client
        .call(
            "terminal.run",
            json!({
                "argv": argv,
                "name": "tearoom-service",
                "cwd": std::env::current_dir()?,
                "no_parent": true,
                "labels": {"tearoom.service": "global"},
            }),
            Duration::from_secs(10),
        )
        .map_err(|e| anyhow::anyhow!("start the Tearoom service terminal through hc: {e}"))?;
    Ok(true)
}

pub(in crate::cli) fn service_command(args: &[String]) -> Result<()> {
    let Some((action, rest)) = args.split_first() else {
        bail!("Usage: tearoom service <status|stop>")
    };
    if action == "--help" || action == "-h" {
        println!("Usage: tearoom service <status|stop>");
        return Ok(());
    }
    let parsed = parse(rest, &[], &[])?;
    if parsed.help("Usage: tearoom service <status|stop>") {
        return Ok(());
    }
    parsed.no_positional()?;
    let _operation = if action == "stop" {
        Some(operation_lock()?)
    } else {
        None
    };
    match action.as_str() {
        "status" => match call(&json!({"action": "status"})) {
            Ok(status) => print_json(&status),
            Err(_) => {
                let state = read_state()?;
                print_json(&json!({
                    "running": false,
                    "stopping": state.stopping,
                    "workspace": state.workspace,
                }))
            }
        },
        "stop" => {
            if UnixStream::connect(socket()?).is_err() {
                let state = read_state()?;
                if state.workspace.is_none() && !state.stopping {
                    return print_json(&json!({"running": false, "stopped": true}));
                }
            }
            let result = call(&json!({"action": "stop"}))?;
            print_json(&result)?;
            if result["stopped"] != true {
                bail!("service stop did not finish cleanly; retry 'tearoom service stop'");
            }
            Ok(())
        }
        _ => bail!("unknown service command {action:?}"),
    }
}

pub(in crate::cli) fn run_service() -> Result<()> {
    server::serve()
}
