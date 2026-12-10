//! Workspace Worker lifecycle through the CLI and Store reads.
use super::blocked_panels::{panel_activities, panel_activity_trails, panel_states};
use super::cli_runner::{cli_json, push_opt};
use super::dashboard::cached_store;
use serde_json::{json, Value};
use tearoom::store::worker_policy::WorkerPolicy;
use tearoom::store::Store;

pub async fn worker_spawn(
    task: String,
    agent: Option<String>,
    command: Option<Vec<String>>,
    prompt: String,
    cwd: Option<String>,
    idempotency_key: Option<String>,
) -> Result<Value, String> {
    let mut args = vec![
        "worker".into(),
        "spawn".into(),
        "--task".into(),
        task,
        "--prompt".into(),
        prompt,
    ];
    match (agent, command) {
        (Some(agent), None) => args.extend(["--agent".into(), agent]),
        (None, Some(command)) if !command.is_empty() => {
            args.extend(["--command".into(), command[0].clone()]);
            for arg in command.into_iter().skip(1) {
                args.extend(["--arg".into(), arg]);
            }
        }
        (None, None) => {}
        _ => {
            return Err(
                "provide exactly one Agent or command, or omit both for the default Agent".into(),
            )
        }
    }
    push_opt(&mut args, "--cwd", cwd);
    push_opt(&mut args, "--idempotency-key", idempotency_key);
    cli_json(args).await
}

pub fn worker_policy_update(policy: WorkerPolicy) -> Result<Value, String> {
    let root = Store::workspace_root().map_err(|e| format!("{e:#}"))?;
    let store = cached_store(&root).map_err(|e| format!("{e:#}"))?;
    let mut policy = policy;
    store
        .save_worker_policy(&mut policy, "owner")
        .map_err(|e| format!("{e:#}"))?;
    Ok(json!({"policy": policy}))
}

pub async fn worker_stop(worker: String, reason: Option<String>) -> Result<Value, String> {
    let mut args = vec!["worker".into(), "stop".into(), "--worker".into(), worker];
    push_opt(&mut args, "--reason", reason);
    cli_json(args).await
}

pub fn worker_list(task: Option<String>, state: Option<String>) -> Result<Value, String> {
    let store = cached_store(&Store::workspace_root().map_err(|e| format!("{e:#}"))?)
        .map_err(|e| format!("{e:#}"))?;
    let task_id = task
        .as_deref()
        .map(|r| store.resolve_task(r).map(|t| t.id))
        .transpose()
        .map_err(|e| format!("{e:#}"))?;
    let rows = store
        .list_workers(task_id.as_deref())
        .map_err(|e| format!("{e:#}"))?;
    let rows = rows
        .into_iter()
        .filter(|w| {
            state
                .as_deref()
                .is_none_or(|s| s == w.state.as_str() || (s == "active" && w.state.active()))
        })
        .collect::<Vec<_>>();
    let states = panel_states();
    let activities = panel_activities();
    let trails = panel_activity_trails();
    let rows = rows
        .into_iter()
        .map(|worker| {
            let status = worker
                .state
                .active()
                .then(|| states.get(&worker.panel))
                .flatten();
            let activity = worker
                .state
                .active()
                .then(|| activities.get(&worker.panel))
                .flatten();
            let trail = worker
                .state
                .active()
                .then(|| trails.get(&worker.panel))
                .flatten();
            let mut value = json!(worker);
            value["panelStatus"] = json!(status);
            value["panelActivity"] = json!(activity);
            value["panelActivityTrail"] = json!(trail);
            value
        })
        .collect::<Vec<_>>();
    Ok(json!({"workers": rows}))
}
