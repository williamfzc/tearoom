//! Short-lived commands for activating and controlling the per-user service.
use super::server;
use super::{
    call, call_timeout, canonical_hc_socket, dir, identity, operation_lock, read_state,
    secure_state_dir, socket,
};
use crate::cli::{hc_runtime, open_store, parse, print_json};
use crate::collab::dispatch::Dispatcher;
use anyhow::{anyhow, bail, Result};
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
    println!("restarted {}", result["panel"].as_str().unwrap_or("panel"));
    println!("the next message starts a fresh conversation");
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
        "TEAROOM_IDLE_SECS",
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
    let usage = "Usage: tearoom service <start|status|stop|deliveries|resolve>";
    let Some((action, rest)) = args.split_first() else {
        bail!("{usage}")
    };
    if action == "--help" || action == "-h" {
        println!("{usage}");
        return Ok(());
    }
    let parsed = match action.as_str() {
        "start" | "status" | "stop" => parse(rest, &[], &[])?,
        "deliveries" => parse(rest, &["room"], &[])?,
        "resolve" => parse(rest, &["room", "seq", "bot", "outcome"], &["confirm"])?,
        _ => bail!("unknown service command {action:?}"),
    };
    if parsed.help(
        "Usage: tearoom service <start|status|stop|deliveries|resolve>\n       \
         tearoom service deliveries [--room <room>]\n       \
         tearoom service resolve --room <room> --seq <seq> --bot <bot> --outcome <delivered|skip|retry> [--confirm]",
    ) {
        return Ok(());
    }
    parsed.no_positional()?;
    let _operation = if action == "stop" {
        Some(operation_lock()?)
    } else {
        None
    };
    match action.as_str() {
        "start" => {
            let store = open_store()?;
            activate(store.root())?;
            println!("local collaboration service is running");
            Ok(())
        }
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
                let mut state = read_state()?;
                if state.workspace.is_none() && !state.stopping {
                    return print_json(&json!({"running": false, "stopped": true}));
                }
                // No service answers: finish its cleanup from here, so a dead
                // service is never started just to be stopped.
                let errors = super::shutdown::stop(&mut state)?;
                let stopped = errors.is_empty();
                print_json(&json!({
                    "stopping": !stopped,
                    "stopped": stopped,
                    "cleanup_errors": errors,
                }))?;
                if !stopped {
                    bail!("service stop did not finish cleanly; retry 'tearoom service stop'");
                }
                return Ok(());
            }
            let result = call(&json!({"action": "stop"}))?;
            print_json(&result)?;
            if result["stopped"] != true {
                bail!("service stop did not finish cleanly; retry 'tearoom service stop'");
            }
            Ok(())
        }
        "deliveries" => {
            let store = open_store()?;
            let dispatcher = Dispatcher {
                runtime: hc_runtime(&store)?,
                store,
            };
            let room_opt = parsed.values.get("room").map(String::as_str);
            print_json(&dispatcher.deliveries(room_opt)?)
        }
        "resolve" => {
            let seq: u64 = parsed.get("seq").parse().map_err(|_| {
                anyhow!("--room, positive --seq, --bot, and --outcome are required")
            })?;
            let (room_ref, bot_ref, outcome) =
                (parsed.get("room"), parsed.get("bot"), parsed.get("outcome"));
            if room_ref.is_empty() || seq == 0 || bot_ref.is_empty() || outcome.is_empty() {
                bail!("--room, positive --seq, --bot, and --outcome are required");
            }
            let confirm = parsed.switches.contains("confirm");
            if confirm && outcome != "retry" {
                bail!("--confirm is only valid with --outcome retry");
            }
            let store = open_store()?;
            let room = store.resolve_room(room_ref)?;
            let bot = store.resolve_bot(bot_ref)?;
            let root = store.root().to_path_buf();
            let dispatcher = Dispatcher {
                runtime: hc_runtime(&store)?,
                store,
            };
            dispatcher.resolve(&room.id, seq, &bot.id, outcome, confirm)?;
            if outcome == "retry" {
                // A retry only happens when the service delivers it again, so
                // activate it the way send does; queued is queued even if the
                // activation fails.
                if let Err(error) = activate(&root) {
                    bail!("retry queued; it starts when the service next runs: {error:#}");
                }
            }
            println!("resolved {}#{seq} @{} as {outcome}", room.id, bot.id);
            Ok(())
        }
        _ => bail!("unknown service command {action:?}"),
    }
}

pub(in crate::cli) fn run_service() -> Result<()> {
    server::serve()
}
