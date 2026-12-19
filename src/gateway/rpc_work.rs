//! Allowlisted HTTP RPC dispatch for Tasks, Workers, Wakes, Files, and Runtime.
use super::auth::{api_error, ApiError, ApiResult};
use super::rpc::{blocking, map_res, parse_args};
use super::rpc_args::*;
use super::rpc_args_work::*;
use crate::workspace::{
    link_preview, project_commands, runtime_commands, scoped_files, task_commands, terminal_target,
    wake_commands, worker_commands,
};
use axum::http::StatusCode;
use serde_json::Value;

pub async fn dispatch_secondary(command: &str, payload: Value) -> Option<ApiResult> {
    Some(match command {
        "task_create" => {
            let a: TaskCreateArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            map_res(
                task_commands::task_create(
                    a.project,
                    a.title,
                    a.description,
                    a.workspace,
                    a.tags,
                    a.assign_bots,
                    a.handoff,
                )
                .await,
            )
        }
        "task_update" => {
            let a: TaskUpdateArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            map_res(
                task_commands::task_update(
                    a.task,
                    a.title,
                    a.description,
                    a.workspace,
                    a.add_tags,
                    a.remove_tags,
                    a.assign_bots,
                    a.unassign_bots,
                    a.handoff,
                )
                .await,
            )
        }
        "task_status" => {
            let a: TaskStatusArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            map_res(task_commands::task_status(a.task, a.set, a.text, a.idempotency_key).await)
        }
        "task_note" => {
            let a: TaskNoteArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            map_res(
                task_commands::task_note(
                    a.task,
                    a.text,
                    a.to,
                    a.ask_options,
                    a.reply_to,
                    a.quiet,
                    a.ask_action,
                    a.idempotency_key,
                    a.attachments,
                    a.follow_up,
                )
                .await,
            )
        }
        "task_delete" => {
            let a: TaskDeleteArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            map_res(task_commands::task_delete(a.task, a.confirm).await)
        }
        "task_detail" => {
            let a: TaskRefArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            blocking(move || task_commands::task_detail(a.task)).await
        }
        "task_records" => {
            let a: TaskRecordsArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            blocking(move || task_commands::task_records(a.task, a.after, a.tail)).await
        }
        "task_bot_restart" => {
            let a: TaskBotRestartArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            map_res(task_commands::task_bot_restart(a.task, a.bot, a.confirm, a.new_session).await)
        }
        "task_bot_new_session" => {
            let a: TaskBotRestartArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            map_res(task_commands::task_bot_new_session(a.task, a.bot, a.confirm).await)
        }
        "project_compact" => {
            let a: ProjectCompactArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            map_res(project_commands::project_compact(a.project, a.bot, a.text).await)
        }
        "worker_list" => {
            let a: WorkerListArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            blocking(move || worker_commands::worker_list(a.task, a.state)).await
        }
        "worker_spawn" => {
            let a: WorkerSpawnArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            map_res(
                worker_commands::worker_spawn(
                    a.task,
                    a.agent,
                    a.command,
                    a.prompt,
                    a.cwd,
                    a.idempotency_key,
                )
                .await,
            )
        }
        "worker_policy_update" => {
            let a: WorkerPolicyArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            blocking(move || worker_commands::worker_policy_update(a.policy)).await
        }
        "worker_stop" => {
            let a: WorkerStopArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            map_res(worker_commands::worker_stop(a.worker, a.reason).await)
        }
        "project_file_preview" => {
            let a: ProjectPreviewArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            map_res(scoped_files::project_file_preview(a.project, a.file, a.mime).await)
        }
        "task_file_preview" => {
            let a: TaskPreviewArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            map_res(scoped_files::task_file_preview(a.task, a.file, a.mime).await)
        }
        "link_preview" => {
            let a: LinkPreviewArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            map_res(link_preview::link_preview(a.url).await)
        }
        "panel_info" => {
            let a: PanelInfoArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            map_res(
                terminal_target::panel_info(
                    a.project,
                    a.task,
                    a.bot,
                    a.worker,
                    a.wake,
                    a.include_context,
                )
                .await,
            )
        }
        "runtime_status" => map_res(runtime_commands::runtime_status().await),
        "runtime_cleanup_orphan" => {
            let address = match payload.get("address").and_then(Value::as_str) {
                Some(value) => value.to_owned(),
                None => {
                    return Some(Err(api_error(
                        StatusCode::BAD_REQUEST,
                        "address is required",
                    )))
                }
            };
            map_res(runtime_commands::runtime_cleanup_orphan(address).await)
        }
        "runtime_cleanup_finished" => map_res(runtime_commands::runtime_cleanup_finished().await),
        "service_restart" => map_res(runtime_commands::service_restart().await),
        "hc_restart" => {
            let a: ConfirmArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            map_res(runtime_commands::hc_restart(a.confirm).await)
        }
        "wake_create" => {
            let a: WakeCreateArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            map_res(
                wake_commands::wake_create(
                    a.project,
                    a.text,
                    a.task,
                    a.to,
                    a.cron,
                    a.tz,
                    a.every,
                    a.in_secs,
                    a.at,
                    a.until,
                    a.run,
                    a.run_cwd,
                    a.when,
                    a.once,
                    a.timeout_secs,
                    a.worker_agent,
                    a.worker_model,
                    a.worker_prompt,
                    a.worker_cwd,
                    a.notify,
                    a.idempotency_key,
                )
                .await,
            )
        }
        "wake_show" | "wake_pause" | "wake_resume" | "wake_trigger" => {
            let a: WakeSeqArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            dispatch_wake_seq(command, a).await
        }
        "wake_cancel" => {
            let a: WakeCancelArgs = match parse_args(payload) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            map_res(
                wake_commands::wake_cancel(a.project, a.wake_seq, a.reason, a.idempotency_key)
                    .await,
            )
        }
        "project_files_open"
        | "task_files_open"
        | "task_workspace_open"
        | "remote_status"
        | "remote_start"
        | "remote_cancel"
        | "remote_stop" => Err(desktop_only(command)),
        _ => return None,
    })
}

async fn dispatch_wake_seq(command: &str, a: WakeSeqArgs) -> ApiResult {
    match command {
        "wake_show" => map_res(wake_commands::wake_show(a.project, a.wake_seq).await),
        "wake_pause" => map_res(wake_commands::wake_pause(a.project, a.wake_seq).await),
        "wake_resume" => map_res(wake_commands::wake_resume(a.project, a.wake_seq).await),
        _ => map_res(wake_commands::wake_trigger(a.project, a.wake_seq).await),
    }
}

fn desktop_only(command: &str) -> ApiError {
    api_error(
        StatusCode::BAD_REQUEST,
        format!("command `{command}` is only available in the local desktop window"),
    )
}
