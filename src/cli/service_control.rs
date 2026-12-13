//! Short-lived commands for activating and controlling the per-user service.
use super::server;
use super::{
    call, call_timeout, canonical_hc_socket, dir, identity, operation_lock, read_state,
    secure_state_dir, socket,
};
use crate::cli::{open_store, parse, print_json};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::fs;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

pub(in crate::cli) fn activate(root: &Path) -> Result<()> {
    let _operation = operation_lock()?;
    ensure_running()?;
    register(root)
}

pub(in crate::cli) fn register(root: &Path) -> Result<()> {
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

pub(in crate::cli) fn ensure_running() -> Result<()> {
    ensure_running_mode(false)
}

/// Explicit restart/recovery may start the service even when automatic
/// activation is disabled for ordinary writes.
pub(in crate::cli) fn ensure_running_explicit() -> Result<()> {
    ensure_running_mode(true)
}

fn ensure_running_mode(explicit: bool) -> Result<()> {
    if UnixStream::connect(socket()?).is_ok() {
        return Ok(());
    }
    if !explicit && std::env::var("TEAROOM_HC_AUTOSTART").ok().as_deref() == Some("0") {
        bail!("local Tearoom service is not running and TEAROOM_HC_AUTOSTART=0; workspace records remain saved");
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

/// Restart through a running service without starting one merely for this
/// operation. `None` means no service socket answered; the caller may then
/// stop the panel directly.
pub(in crate::cli) fn restart_if_running(
    root: &Path,
    project: &str,
    bot: &str,
    confirm: bool,
) -> Result<Option<Value>> {
    restart_scope_if_running(root, Some(project), None, bot, confirm)
}

pub(in crate::cli) fn restart_task_if_running(
    root: &Path,
    task: &str,
    bot: &str,
    confirm: bool,
) -> Result<Option<Value>> {
    restart_scope_if_running(root, None, Some(task), bot, confirm)
}

fn restart_scope_if_running(
    root: &Path,
    project: Option<&str>,
    task: Option<&str>,
    bot: &str,
    confirm: bool,
) -> Result<Option<Value>> {
    if UnixStream::connect(socket()?).is_err() {
        return Ok(None);
    }
    let _operation = operation_lock()?;
    if UnixStream::connect(socket()?).is_err() {
        return Ok(None);
    }
    register(root)?;
    call(&json!({
        "action": "restart",
        "root": fs::canonicalize(root)?,
        "project": project,
        "task": task,
        "bot": bot,
        "confirm": confirm,
    }))
    .map(Some)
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
    let usage = "Usage: tearoom service <start|status|stop|restart|restart-hc|cleanup-orphan|cleanup-finished|inbox|reset-knock>\n       \
         tearoom service restart-hc --confirm\n       \
         tearoom service cleanup-orphan --address <address>\n       \
         tearoom service cleanup-finished\n       \
         tearoom service inbox [--project <project> | --task <task>] [--bot <bot>]\n       \
         tearoom service reset-knock (--project <project> | --task <task>) --bot <bot>";
    let Some((action, rest)) = args.split_first() else {
        bail!("{usage}")
    };
    if action == "--help" || action == "-h" {
        println!("{usage}");
        return Ok(());
    }
    let parsed = match action.as_str() {
        "start" | "status" | "stop" | "restart" => parse(rest, &[], &[])?,
        "restart-hc" => parse(rest, &[], &["confirm"])?,
        "cleanup-orphan" => parse(rest, &["address"], &[])?,
        "cleanup-finished" => parse(rest, &[], &[])?,
        "inbox" | "reset-knock" => parse(rest, &["project", "task", "bot"], &[])?,
        _ => bail!("unknown service command {action:?}"),
    };
    if parsed.help(usage) {
        return Ok(());
    }
    parsed.no_positional()?;
    match action.as_str() {
        "start" => {
            activate(open_store()?.root())?;
            println!("local collaboration service is running");
            Ok(())
        }
        "status" => {
            let status = match call(&json!({"action": "status"})) {
                Ok(status) => status,
                Err(_) => {
                    let state = read_state()?;
                    json!({
                        "running": false,
                        "stopping": state.stopping,
                        "workspace": state.workspace,
                    })
                }
            };
            print_json(&super::recovery::status_with_hc(status))
        }
        "stop" => {
            let result = super::recovery::stop()?;
            let stopped = result["stopped"] == true;
            print_json(&result)?;
            if !stopped {
                bail!("service stop did not finish cleanly; retry 'tearoom service stop'");
            }
            Ok(())
        }
        "restart" => print_json(&super::recovery::restart(open_store()?.root())?),
        "restart-hc" => {
            let confirm = parsed.switches.contains("confirm");
            print_json(&super::recovery::restart_hc(open_store()?.root(), confirm)?)
        }
        "cleanup-orphan" => print_json(&super::sessions::kill_orphan(parsed.get("address"))?),
        "cleanup-finished" => print_json(&super::sessions::clean_finished()?),
        "inbox" => {
            let (project, task) = (parsed.get("project"), parsed.get("task"));
            if !project.is_empty() && !task.is_empty() {
                bail!("pass at most one of --project or --task");
            }
            let store = open_store()?;
            let actor = parsed.values.get("bot").cloned();
            let actor = actor.or_else(|| std::env::var("TEAROOM_ACTOR").ok());
            let show = |bot: &str| actor.as_deref().is_none_or(|want| want == bot);
            if !task.is_empty() {
                let id = store.resolve_task(task)?.id;
                for m in store.task_bot_mailboxes(Some(&id))? {
                    if show(&m.bot_id) {
                        print_json(&m)?;
                    }
                }
            } else {
                let scope = (!project.is_empty()).then_some(project);
                for m in store.bot_mailboxes(scope)? {
                    if show(&m.bot_id) {
                        print_json(&m)?;
                    }
                }
            }
            Ok(())
        }
        "reset-knock" => {
            let (p, t, b) = (parsed.get("project"), parsed.get("task"), parsed.get("bot"));
            if b.is_empty() || p.is_empty() == t.is_empty() {
                bail!("pass --bot with exactly one of --project or --task");
            }
            let store = open_store()?;
            let bot = store.resolve_bot(b)?;
            let (unread, out) = if !t.is_empty() {
                let id = store.resolve_task(t)?.id;
                store.reset_task_knock(&id, &bot.id)?;
                let m = store.task_bot_mailboxes(Some(&id))?;
                let has = m.iter().any(|x| x.bot_id == bot.id && x.unread > 0);
                (has, json!({"task": id, "bot": bot.id, "reset": true}))
            } else {
                let id = store.resolve_project(p)?.id;
                store.reset_knock(&id, &bot.id)?;
                let m = store.bot_mailboxes(Some(&id))?;
                let has = m.iter().any(|x| x.bot_id == bot.id && x.unread > 0);
                (has, json!({"project": id, "bot": bot.id, "reset": true}))
            };
            if unread {
                let msg = "knock reset saved but the local service did not start";
                activate(store.root()).context(msg)?;
            }
            print_json(&out)
        }
        _ => bail!("unknown service command {action:?}"),
    }
}

pub(in crate::cli) fn run_service() -> Result<()> {
    server::serve()
}
