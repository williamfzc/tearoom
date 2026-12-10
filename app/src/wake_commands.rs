//! Desktop Wake IPC: create, inspect, pause, resume, trigger, and cancel Wakes.
//! Delegates invariant checks and side effects to the `tearoom wake` CLI.
use crate::cli_runner::{cli_json, push_opt};
use serde_json::Value;

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn wake_create(
    project: String,
    text: String,
    task: Option<String>,
    to: Option<Vec<String>>,
    cron: Option<String>,
    tz: Option<String>,
    every: Option<u64>,
    in_secs: Option<u64>,
    at: Option<String>,
    until: Option<String>,
    run: Option<Vec<String>>,
    run_cwd: Option<String>,
    when: Option<String>,
    once: Option<bool>,
    timeout_secs: Option<u64>,
    worker_agent: Option<String>,
    worker_model: Option<String>,
    worker_prompt: Option<String>,
    worker_cwd: Option<String>,
    notify: Option<String>,
    idempotency_key: Option<String>,
) -> Result<Value, String> {
    let mut args = vec![
        "wake".into(),
        "create".into(),
        "--project".into(),
        project,
        "--text".into(),
        text,
    ];
    push_opt(&mut args, "--task", task);
    if let Some(recipients) = to {
        let refs: Vec<String> = recipients
            .into_iter()
            .map(|item| item.trim().to_owned())
            .filter(|item| !item.is_empty())
            .collect();
        if !refs.is_empty() {
            args.extend(["--to".into(), refs.join(",")]);
        }
    }
    push_opt(&mut args, "--cron", cron);
    push_opt(&mut args, "--tz", tz);
    if let Some(secs) = every {
        args.extend(["--every".into(), secs.to_string()]);
    }
    if let Some(secs) = in_secs {
        args.extend(["--in".into(), secs.to_string()]);
    }
    push_opt(&mut args, "--at", at);
    push_opt(&mut args, "--until", until);
    if let Some(cmd) = run {
        let cleaned: Vec<String> = cmd
            .into_iter()
            .filter(|part| !part.trim().is_empty())
            .collect();
        if let Some((program, rest)) = cleaned.split_first() {
            args.extend(["--run".into(), program.clone()]);
            for arg in rest {
                args.extend(["--run-arg".into(), arg.clone()]);
            }
        }
    }
    push_opt(&mut args, "--run-cwd", run_cwd);
    push_opt(&mut args, "--when", when);
    if once == Some(true) {
        args.push("--once".into());
    }
    if let Some(secs) = timeout_secs {
        args.extend(["--timeout-secs".into(), secs.to_string()]);
    }
    push_opt(&mut args, "--worker-agent", worker_agent);
    push_opt(&mut args, "--worker-model", worker_model);
    push_opt(&mut args, "--worker-prompt", worker_prompt);
    push_opt(&mut args, "--worker-cwd", worker_cwd);
    push_opt(&mut args, "--notify", notify);
    push_opt(&mut args, "--idempotency-key", idempotency_key);
    cli_json(args).await
}

#[tauri::command]
pub async fn wake_show(project: String, wake_seq: u64) -> Result<Value, String> {
    wake_seq_command(project, wake_seq, "show").await
}

#[tauri::command]
pub async fn wake_pause(project: String, wake_seq: u64) -> Result<Value, String> {
    wake_seq_command(project, wake_seq, "pause").await
}

#[tauri::command]
pub async fn wake_resume(project: String, wake_seq: u64) -> Result<Value, String> {
    wake_seq_command(project, wake_seq, "resume").await
}

#[tauri::command]
pub async fn wake_trigger(project: String, wake_seq: u64) -> Result<Value, String> {
    wake_seq_command(project, wake_seq, "trigger").await
}

async fn wake_seq_command(project: String, wake_seq: u64, action: &str) -> Result<Value, String> {
    cli_json(vec![
        "wake".into(),
        action.into(),
        "--project".into(),
        project,
        "--seq".into(),
        wake_seq.to_string(),
    ])
    .await
}

/// Cancel one standing Wake while preserving the CLI's validation and
/// idempotency behavior.
#[tauri::command]
pub async fn wake_cancel(
    project: String,
    wake_seq: u64,
    reason: Option<String>,
    idempotency_key: Option<String>,
) -> Result<Value, String> {
    let mut args = vec![
        "project".into(),
        "send".into(),
        "--project".into(),
        project,
        "--text".into(),
        reason.unwrap_or_else(|| "Wake canceled".into()),
        "--reply-to".into(),
        wake_seq.to_string(),
        "--cancel".into(),
    ];
    push_opt(&mut args, "--idempotency-key", idempotency_key);
    cli_json(args).await
}
