//! Workspace staged-queue mutations backed by the `tearoom` CLI.
use super::cli_runner::{cli_json, parse_send_values, push_opt};
use serde_json::Value;

fn scope_noun(scope_type: &str) -> Result<&'static str, String> {
    match scope_type {
        "project" => Ok("project"),
        "task" => Ok("task"),
        other => Err(format!(
            "unknown scopeType {other:?}; expected \"project\" or \"task\""
        )),
    }
}

fn push_to(args: &mut Vec<String>, scope: &str, to: Option<Vec<String>>) -> Result<(), String> {
    let Some(to) = to.filter(|v| !v.is_empty()) else {
        return Ok(());
    };
    if scope == "project" {
        let parsed = parse_send_values(&to).map_err(|e| e.to_string())?;
        if !parsed.is_empty() {
            args.extend([
                "--to".into(),
                parsed
                    .iter()
                    .map(|x| format!("@{x}"))
                    .collect::<Vec<_>>()
                    .join(","),
            ]);
        }
    } else {
        let refs: Vec<String> = to.into_iter().filter(|s| !s.trim().is_empty()).collect();
        if !refs.is_empty() {
            args.extend(["--to".into(), refs.join(",")]);
        }
    }
    Ok(())
}

pub async fn queue_enqueue(
    scope_type: String,
    scope_id: String,
    text: String,
    to: Option<Vec<String>>,
    reply_to: Option<u64>,
    attachments: Option<Vec<Value>>,
) -> Result<Value, String> {
    let scope = scope_noun(&scope_type)?;
    let mut args = vec![
        scope.into(),
        "queue".into(),
        "add".into(),
        format!("--{scope}"),
        scope_id,
        "--text".into(),
        text,
    ];
    push_to(&mut args, scope, to)?;
    if let Some(seq) = reply_to {
        args.extend(["--reply-to".into(), seq.to_string()]);
    }
    for attachment in attachments.unwrap_or_default() {
        args.extend([
            "--attachment".into(),
            serde_json::to_string(&attachment).map_err(|e| e.to_string())?,
        ]);
    }
    cli_json(args).await
}

#[allow(clippy::too_many_arguments)]
pub async fn queue_update(
    scope_type: String,
    id: String,
    text: Option<String>,
    to: Option<Vec<String>>,
    reply_to: Option<u64>,
    clear_reply_to: Option<bool>,
    attachments: Option<Vec<Value>>,
    clear_attachments: Option<bool>,
) -> Result<Value, String> {
    let scope = scope_noun(&scope_type)?;
    let mut args = vec![
        scope.into(),
        "queue".into(),
        "edit".into(),
        "--id".into(),
        id,
    ];
    if let Some(text) = text {
        args.extend(["--text".into(), text]);
    }
    push_to(&mut args, scope, to)?;
    if clear_reply_to == Some(true) {
        args.push("--clear-reply-to".into());
    } else if let Some(seq) = reply_to {
        args.extend(["--reply-to".into(), seq.to_string()]);
    }
    if clear_attachments == Some(true) {
        args.push("--clear-attachments".into());
    } else if let Some(list) = attachments {
        if list.is_empty() {
            args.push("--clear-attachments".into());
        } else {
            for attachment in list {
                args.extend([
                    "--attachment".into(),
                    serde_json::to_string(&attachment).map_err(|e| e.to_string())?,
                ]);
            }
        }
    }
    cli_json(args).await
}

pub async fn queue_cancel(scope_type: String, id: String) -> Result<Value, String> {
    let scope = scope_noun(&scope_type)?;
    cli_json(vec![
        scope.into(),
        "queue".into(),
        "remove".into(),
        "--id".into(),
        id,
    ])
    .await
}

pub async fn queue_send_now(scope_type: String, id: String) -> Result<Value, String> {
    let scope = scope_noun(&scope_type)?;
    cli_json(vec![
        scope.into(),
        "queue".into(),
        "send-now".into(),
        "--id".into(),
        id,
    ])
    .await
}

pub async fn queue_steer_all(scope_type: String, scope_id: String) -> Result<Value, String> {
    let scope = scope_noun(&scope_type)?;
    cli_json(vec![
        scope.into(),
        "queue".into(),
        "steer".into(),
        format!("--{scope}"),
        scope_id,
    ])
    .await
}

pub async fn queue_interrupt_and_send(
    scope_type: String,
    scope_id: String,
    id: Option<String>,
) -> Result<Value, String> {
    let scope = scope_noun(&scope_type)?;
    let mut args = vec![scope.into(), "queue".into(), "interrupt-send".into()];
    if let Some(id) = id.filter(|s| !s.trim().is_empty()) {
        args.extend(["--id".into(), id]);
    } else {
        args.extend([format!("--{scope}"), scope_id]);
    }
    cli_json(args).await
}

pub async fn queue_resume(
    scope_type: String,
    scope_id: String,
    bot: Option<String>,
) -> Result<Value, String> {
    let scope = scope_noun(&scope_type)?;
    let mut args = vec![
        scope.into(),
        "queue".into(),
        "resume".into(),
        format!("--{scope}"),
        scope_id,
    ];
    push_opt(&mut args, "--bot", bot);
    cli_json(args).await
}
