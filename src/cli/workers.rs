//! Worker command surface; lifecycle transitions stay in Store/runtime.
use super::views::{worker_summary, Live};
use super::{author, open_store, parse, print_json, refuse_worker, require};
use crate::core::OWNER_AUTHOR;
use crate::store::workers::WorkerSpawn;
use anyhow::{anyhow, bail, Result};
use serde_json::json;

pub(super) fn worker_command(args: &[String]) -> Result<()> {
    let Some((action, rest)) = args.split_first() else {
        bail!("Usage: tearoom worker <spawn|report|list|show|stop>")
    };
    match action.as_str() {
        "spawn" => spawn(rest),
        "policy" => policy(rest),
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
            "model",
            "command",
            "arg",
            "prompt",
            "cwd",
            "idempotency-key",
        ],
        &[],
    )?;
    if a.help("Usage: tearoom worker spawn --task <task> (--agent <preset> [--model <model>] | --command <program> [--arg <arg>...]) --prompt <text> [--cwd <dir>] [--idempotency-key <key>]") {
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
    if !a.get("model").is_empty() && a.get("agent").is_empty() {
        bail!("--model requires --agent (pass model flags via --arg with --command)")
    }
    let store = open_store()?;
    let policy = store.worker_policy()?;
    let actor = author(&store, None)?;
    let enforced = actor != OWNER_AUTHOR;
    let default_agent = a.get("agent").is_empty() && a.get("command").is_empty();
    let selected_agent = if default_agent {
        policy.default_agent.as_str()
    } else {
        a.get("agent")
    };
    let command = if !selected_agent.is_empty() {
        let model = policy.effective_model(selected_agent, a.get("model"), enforced);
        resolve_agent_command(selected_agent, &model)?
    } else if !a.get("command").is_empty() {
        let mut c = vec![a.get("command").to_owned()];
        c.extend(a.repeated.get("arg").cloned().unwrap_or_default());
        c
    } else {
        bail!("provide one --agent or --command, or omit both to use the default Agent")
    };
    let task = store.resolve_task(a.get("task"))?;
    let cwd = a
        .values
        .get("cwd")
        .cloned()
        .unwrap_or_else(|| store.task_files_dir(&task.id).display().to_string());
    let caller_bot_id = (actor != OWNER_AUTHOR).then_some(actor);
    let (caller_project_id, caller_task_id) = match &caller_bot_id {
        Some(bot) => match super::env("TEAROOM_TASK") {
            Some(env_task) => (None, Some(store.resolve_task(&env_task)?.id)),
            None => match super::env("TEAROOM_PROJECT") {
                Some(project) => (Some(project), None),
                None => (
                    Some(
                        store
                            .bot_direct_project(bot)?
                            .ok_or_else(|| anyhow!("caller Bot has no direct Project"))?,
                    ),
                    None,
                ),
            },
        },
        None => (None, None),
    };
    let req = WorkerSpawn {
        task: task.id,
        command,
        cwd,
        prompt: a.get("prompt").to_owned(),
        caller_project_id,
        caller_task_id,
        caller_bot_id,
        idempotency_key: a.get("idempotency-key").to_owned(),
    };
    let worker = store.spawn_worker(&req)?;
    if let Err(error) = super::service::activate(store.root()) {
        eprintln!("saved Worker but service activation failed: {error:#}");
    }
    print_json(&worker)
}

fn policy(raw: &[String]) -> Result<()> {
    let Some((action, rest)) = raw.split_first() else {
        let store = open_store()?;
        return print_json(&store.worker_policy()?);
    };
    match action.as_str() {
        "show" if rest.is_empty() => {
            let store = open_store()?;
            print_json(&store.worker_policy()?)
        }
        "set" => {
            let a = parse(rest, &["json", "as"], &[])?;
            if a.help("Usage: tearoom worker policy set --json '<worker-policy-json>' [--as owner]")
            {
                return Ok(());
            }
            a.no_positional()?;
            require(a.get("json"), "--json")?;
            let store = open_store()?;
            let actor = author(&store, a.values.get("as").map(String::as_str))?;
            if actor != OWNER_AUTHOR {
                bail!("only owner can change the Worker policy");
            }
            let mut policy: crate::store::worker_policy::WorkerPolicy =
                serde_json::from_str(a.get("json"))?;
            store.save_worker_policy(&mut policy, &actor)?;
            print_json(&policy)
        }
        _ => bail!("Usage: tearoom worker policy [show|set --json <json>]"),
    }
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
    let a = parse(raw, &["worker", "reason", "as"], &[])?;
    if a.help("Usage: tearoom worker stop --worker <worker> [--reason <text>] [--as <author>]") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("stop Workers")?;
    require(a.get("worker"), "--worker")?;
    let store = open_store()?;
    let actor = author(&store, a.values.get("as").map(String::as_str))?;
    store.stop_worker_as(a.get("worker"), a.get("reason"), &actor)?;
    print_json(&json!({"worker": a.get("worker"), "stopped": true}))
}

pub(super) fn resolve_wake_worker_command(
    agent: &str,
    model: &str,
    command: &str,
    args: &[String],
) -> Result<Vec<String>> {
    let store = open_store()?;
    let policy = store.worker_policy()?;
    let resolved = if !agent.is_empty() {
        let model = policy.effective_model(agent, model, true);
        resolve_agent_command(agent, &model)?
    } else {
        let mut resolved = vec![command.to_owned()];
        resolved.extend(args.iter().cloned());
        resolved
    };
    policy.validate_command(&resolved, true)?;
    Ok(resolved)
}

pub(super) fn resolve_agent_command(preset: &str, model: &str) -> Result<Vec<String>> {
    let name = preset.trim();
    if name.is_empty() {
        bail!("--agent cannot be empty")
    }
    let mut command = vec![name.to_owned()];
    match name {
        "codex" => command.extend(
            [
                "--no-daemon",
                "--dangerously-bypass-approvals-and-sandbox",
                "-c",
                "shell_environment_policy.inherit=all",
            ]
            .map(str::to_owned),
        ),
        "trae" | "traecli" | "traex" => {
            if name == "trae" && command_available("traecli") {
                command[0] = "traecli".into();
            }
            command.extend(["--permission-mode", "bypass_permissions"].map(str::to_owned));
        }
        "claude" | "agy" => command.push("--dangerously-skip-permissions".into()),
        "pi" => {
            if command_available("pi-real") {
                command[0] = "pi-real".into();
            }
        }
        "opencode" => {}
        _ if name.contains('/') || command_available(name) => {}
        _ => bail!("Agent preset {name:?} is not installed"),
    }
    let model = model.trim();
    if !model.is_empty() {
        command.extend(["--model".to_owned(), model.to_owned()]);
    }
    crate::collab::ensure_pi_lifecycle(&command)
}

fn command_available(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .any(|path| path.is_file())
}
