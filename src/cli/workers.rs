//! Worker command surface; lifecycle transitions stay in Store/runtime.
use super::views::{worker_summary, Live};
use super::{open_store, parse, print_json, refuse_worker, require};
use crate::store::workers::WorkerSpawn;
use anyhow::{anyhow, bail, Result};
use serde_json::json;

pub(super) fn worker_command(args: &[String]) -> Result<()> {
    let Some((action, rest)) = args.split_first() else {
        bail!("Usage: tearoom worker <spawn|report|list|show|stop>")
    };
    match action.as_str() {
        "spawn" => spawn(rest),
        "report" => report(rest),
        "list" => list(rest),
        "show" => show(rest),
        "stop" => stop(rest),
        _ => bail!("unknown worker command {action:?}"),
    }
}

fn spawn(raw: &[String]) -> Result<()> {
    let a = parse(
        raw,
        &[
            "task",
            "agent",
            "command",
            "arg",
            "prompt",
            "cwd",
            "idempotency-key",
        ],
        &[],
    )?;
    if a.help("Usage: tearoom worker spawn --task <task> (--agent <preset> | --command <program> [--arg <arg>...]) --prompt <text> [--cwd <dir>] [--idempotency-key <key>]") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("spawn child Workers")?;
    require(a.get("task"), "--task")?;
    require(a.get("prompt"), "--prompt")?;
    if !a.get("agent").is_empty() && !a.get("command").is_empty() {
        bail!("exactly one of --agent or --command is allowed")
    }
    if !a.get("agent").is_empty() && a.repeated.contains_key("arg") {
        bail!("--arg requires --command")
    }
    let command = if !a.get("agent").is_empty() {
        agent_command(a.get("agent"))?
    } else if !a.get("command").is_empty() {
        let mut c = vec![a.get("command").to_owned()];
        c.extend(a.repeated.get("arg").cloned().unwrap_or_default());
        c
    } else {
        bail!("exactly one of --agent or --command is required")
    };
    let store = open_store()?;
    let task = store.resolve_task(a.get("task"))?;
    let cwd = a
        .values
        .get("cwd")
        .cloned()
        .unwrap_or_else(|| store.task_files_dir(&task.id).display().to_string());
    let env_nonempty = |name: &str| {
        std::env::var(name)
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    let req = WorkerSpawn {
        task: task.id,
        command,
        cwd,
        prompt: a.get("prompt").to_owned(),
        caller_project_id: env_nonempty("TEAROOM_PROJECT"),
        caller_bot_id: env_nonempty("TEAROOM_ACTOR"),
        idempotency_key: a.get("idempotency-key").to_owned(),
    };
    let worker = store.spawn_worker(&req)?;
    if let Err(error) = super::service::activate(store.root()) {
        eprintln!("saved Worker but service activation failed: {error:#}");
    }
    print_json(&worker)
}

fn report(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["worker", "text", "idempotency-key"], &[])?;
    if a.help(
        "Usage: tearoom worker report [--worker <worker>] --text <text> [--idempotency-key <key>]",
    ) {
        return Ok(());
    }
    a.no_positional()?;
    require(a.get("text"), "--text")?;
    let env_wid = std::env::var("TEAROOM_WORKER")
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    let id = match (a.get("worker").trim(), env_wid) {
        ("", Some(wid)) => wid,
        ("", None) => bail!("--worker or TEAROOM_WORKER is required"),
        (flag, Some(wid)) if flag != wid => {
            bail!("Worker {wid} may not report for another Worker {flag:?}")
        }
        (flag, _) => flag.to_owned(),
    };
    let seq = open_store()?.report_worker(&id, a.get("text"), a.get("idempotency-key"))?;
    print_json(&json!({"worker": id, "result_seq": seq}))
}

fn list(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["task", "state"], &[])?;
    if a.help("Usage: tearoom worker list [--task <task>] [--state <state>]") {
        return Ok(());
    }
    a.no_positional()?;
    let store = open_store()?;
    let task_id = if a.get("task").is_empty() {
        None
    } else {
        Some(store.resolve_task(a.get("task"))?.id)
    };
    let state = a.get("state");
    for row in store.list_workers(task_id.as_deref())? {
        let matches = state.is_empty()
            || (state == "active" && row.state.active())
            || row.state.as_str() == state;
        if matches {
            print_json(&row)?;
        }
    }
    Ok(())
}

fn show(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["worker"], &["observe"])?;
    if a.help("Usage: tearoom worker show --worker <worker> [--observe]") {
        return Ok(());
    }
    a.no_positional()?;
    require(a.get("worker"), "--worker")?;
    let store = open_store()?;
    let row = store
        .get_worker(a.get("worker"))?
        .ok_or_else(|| anyhow!("unknown Worker {:?}", a.get("worker")))?;
    let live = if a.switches.contains("observe") {
        Live::observe(&store)?
    } else {
        Live::off()
    };
    print_json(&worker_summary(&row, &live)?)
}

fn stop(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["worker", "reason"], &[])?;
    if a.help("Usage: tearoom worker stop --worker <worker> [--reason <text>]") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("stop Workers")?;
    require(a.get("worker"), "--worker")?;
    open_store()?.stop_worker(a.get("worker"), a.get("reason"))?;
    print_json(&json!({"worker": a.get("worker"), "stopped": true}))
}

fn agent_command(preset: &str) -> Result<Vec<String>> {
    let name = preset.trim();
    if name.is_empty() {
        bail!("--agent cannot be empty")
    }
    let mut command = vec![name.to_owned()];
    match name {
        "codex" => command.extend(
            ["--no-daemon", "--dangerously-bypass-approvals-and-sandbox"].map(str::to_owned),
        ),
        "claude" | "agy" => command.push("--dangerously-skip-permissions".into()),
        "pi" if command_available("pi-real") => command[0] = "pi-real".into(),
        _ if name.contains('/') || command_available(name) => {}
        _ => bail!("Agent preset {name:?} is not installed"),
    }
    Ok(command)
}

fn command_available(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .any(|path| path.is_file())
}
