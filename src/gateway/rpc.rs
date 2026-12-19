//! Allowlisted HTTP JSON RPC dispatch over Tauri-free workspace handlers.
use super::auth::{api_error, ApiError, ApiResult};
use super::rpc_args::*;
use super::rpc_args_work::{
    ProjectUploadArgs, QueueEnqueueArgs, QueueInterruptArgs, QueueItemArgs, QueueResumeArgs,
    QueueScopeArgs, QueueUpdateArgs, TaskUploadArgs,
};
use super::rpc_work::dispatch_secondary;
use crate::workspace::{
    agent_discovery, bot_commands, dashboard, project_commands, queue_commands, scoped_files,
};
use axum::body::Bytes;
use axum::extract::Path;
use axum::http::StatusCode;
use axum::Json;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Desktop remote is restricted to workspace operations, not local process control.
pub async fn desktop_dispatch(Path(command): Path<String>, body: Bytes) -> ApiResult {
    if !matches!(
        command.as_str(),
        "workspace_snapshot"
            | "theme_update"
            | "available_agents"
            | "bot_thread_create"
            | "bot_thread_close"
            | "project_create"
            | "project_update"
            | "project_delete"
            | "project_restart"
            | "project_new_session"
            | "project_compact"
            | "project_detail"
            | "project_records"
            | "project_send"
            | "reset_knock"
            | "queue_enqueue"
            | "queue_update"
            | "queue_cancel"
            | "queue_send_now"
            | "queue_steer_all"
            | "queue_interrupt_and_send"
            | "queue_resume"
            | "task_create"
            | "task_update"
            | "task_status"
            | "task_note"
            | "task_delete"
            | "task_detail"
            | "task_records"
            | "task_bot_restart"
            | "task_bot_new_session"
            | "worker_list"
            | "worker_stop"
            | "project_file_preview"
            | "task_file_preview"
            | "link_preview"
            | "panel_info"
            | "runtime_status"
            | "runtime_cleanup_orphan"
            | "runtime_cleanup_finished"
            | "wake_show"
            | "wake_pause"
            | "wake_resume"
            | "wake_trigger"
            | "wake_cancel"
    ) {
        return Err(api_error(
            StatusCode::FORBIDDEN,
            "Command is unavailable to remote clients.",
        ));
    }
    if matches!(command.as_str(), "task_create" | "task_update")
        && parse_body(&body)?
            .get("workspace")
            .is_some_and(|v| !v.is_null())
    {
        return Err(api_error(
            StatusCode::FORBIDDEN,
            "Setting a local workspace is unavailable to remote clients.",
        ));
    }
    dispatch(Path(command), body).await
}

pub async fn dispatch_upload(Path(command): Path<String>, body: Bytes) -> ApiResult {
    let payload = parse_body(&body)?;
    match command.as_str() {
        "project_attachment_upload" => {
            let a: ProjectUploadArgs = parse_args(payload)?;
            map_res(
                scoped_files::project_attachment_upload(a.project, a.name, a.mime, a.data).await,
            )
        }
        "task_attachment_upload" => {
            let a: TaskUploadArgs = parse_args(payload)?;
            map_res(scoped_files::task_attachment_upload(a.task, a.name, a.mime, a.data).await)
        }
        _ => Err(api_error(StatusCode::NOT_FOUND, "unknown upload command")),
    }
}

pub async fn dispatch(Path(command): Path<String>, body: Bytes) -> ApiResult {
    let payload = parse_body(&body)?;
    match command.as_str() {
        "workspace_snapshot" => map_res(dashboard::workspace_snapshot().await),
        "theme_update" => {
            let a: ThemeUpdateArgs = parse_args(payload)?;
            map_res(dashboard::theme_update(a.appearance, a.theme).await)
        }
        "available_agents" => map_res(agent_discovery::available_agents().await),
        "agent_probe" => {
            let a: AgentProbeArgs = parse_args(payload)?;
            map_res(agent_discovery::agent_probe(a.command, a.timeout_secs, a.cwd).await)
        }
        "hc_template_save" => {
            let a: HcTemplateSaveArgs = parse_args(payload)?;
            map_res(
                agent_discovery::hc_template_save(a.name, a.command, a.description, a.ready_quiet)
                    .await,
            )
        }
        "bot_create" => {
            let a: BotCreateArgs = parse_args(payload)?;
            map_res(bot_commands::bot_create(a.name, a.command, a.soul).await)
        }
        "bot_update" => {
            let a: BotUpdateArgs = parse_args(payload)?;
            map_res(bot_commands::bot_update(a.bot, a.name, a.command, a.soul).await)
        }
        "bot_delete" => {
            let a: BotDeleteArgs = parse_args(payload)?;
            map_res(bot_commands::bot_delete(a.bot, a.confirm).await)
        }
        "bot_thread_create" => {
            let a: BotThreadCreateArgs = parse_args(payload)?;
            map_res(bot_commands::bot_thread_create(a.bot, a.title).await)
        }
        "bot_thread_close" => {
            let a: BotThreadCloseArgs = parse_args(payload)?;
            map_res(bot_commands::bot_thread_close(a.project, a.confirm).await)
        }
        "bot_files_list" => {
            let a: BotFilesListArgs = parse_args(payload)?;
            blocking(move || bot_commands::bot_files_list(a.bot)).await
        }
        "bot_file_read" => {
            let a: BotFileReadArgs = parse_args(payload)?;
            blocking(move || bot_commands::bot_file_read(a.bot, a.path)).await
        }
        "bot_file_write" => {
            let a: BotFileWriteArgs = parse_args(payload)?;
            blocking(move || bot_commands::bot_file_write(a.bot, a.path, a.content)).await
        }
        "project_create" => {
            let a: ProjectCreateArgs = parse_args(payload)?;
            map_res(project_commands::project_create(a.title, a.description, a.bots).await)
        }
        "project_update" => {
            let a: ProjectUpdateArgs = parse_args(payload)?;
            map_res(
                project_commands::project_update(
                    a.project,
                    a.title,
                    a.description,
                    a.add_bots,
                    a.remove_bots,
                )
                .await,
            )
        }
        "project_delete" => {
            let a: ProjectDeleteArgs = parse_args(payload)?;
            map_res(project_commands::project_delete(a.project, a.confirm).await)
        }
        "project_restart" => {
            let a: ProjectRestartArgs = parse_args(payload)?;
            map_res(
                project_commands::project_restart(
                    a.project,
                    a.bot,
                    a.confirm,
                    a.new_session,
                    a.stop,
                )
                .await,
            )
        }
        "project_new_session" => {
            let a: ProjectRestartArgs = parse_args(payload)?;
            map_res(project_commands::project_new_session(a.project, a.bot, a.confirm).await)
        }
        "project_detail" => {
            let a: ProjectRefArgs = parse_args(payload)?;
            blocking(move || project_commands::project_detail(a.project)).await
        }
        "project_records" => {
            let a: ProjectRecordsArgs = parse_args(payload)?;
            blocking(move || project_commands::project_records(a.project, a.after, a.tail)).await
        }
        "project_send" => {
            let a: ProjectSendArgs = parse_args(payload)?;
            map_res(
                project_commands::project_send(
                    a.project,
                    a.text,
                    a.to,
                    a.quiet,
                    a.reply_to,
                    a.cancel,
                    a.idempotency_key,
                    a.json,
                    a.attachments,
                    a.follow_up,
                )
                .await,
            )
        }
        "reset_knock" => {
            let a: ResetKnockArgs = parse_args(payload)?;
            map_res(project_commands::reset_knock(a.project, a.bot).await)
        }
        "queue_enqueue" => {
            let a: QueueEnqueueArgs = parse_args(payload)?;
            map_res(queue_commands::queue_enqueue(a.scope_type, a.scope_id, a.text, a.to, a.reply_to, a.attachments).await)
        }
        "queue_update" => {
            let a: QueueUpdateArgs = parse_args(payload)?;
            map_res(queue_commands::queue_update(a.scope_type, a.id, a.text, a.to, a.reply_to, a.clear_reply_to, a.attachments, a.clear_attachments).await)
        }
        "queue_cancel" => {
            let a: QueueItemArgs = parse_args(payload)?;
            map_res(queue_commands::queue_cancel(a.scope_type, a.id).await)
        }
        "queue_send_now" => {
            let a: QueueItemArgs = parse_args(payload)?;
            map_res(queue_commands::queue_send_now(a.scope_type, a.id).await)
        }
        "queue_steer_all" => {
            let a: QueueScopeArgs = parse_args(payload)?;
            map_res(queue_commands::queue_steer_all(a.scope_type, a.scope_id).await)
        }
        "queue_interrupt_and_send" => {
            let a: QueueInterruptArgs = parse_args(payload)?;
            map_res(queue_commands::queue_interrupt_and_send(a.scope_type, a.scope_id, a.id).await)
        }
        "queue_resume" => {
            let a: QueueResumeArgs = parse_args(payload)?;
            map_res(queue_commands::queue_resume(a.scope_type, a.scope_id, a.bot).await)
        }
        other => match dispatch_secondary(other, payload).await {
            Some(result) => result,
            None => Err(api_error(
                StatusCode::NOT_FOUND,
                format!("unknown workspace command `{command}`"),
            )),
        },
    }
}

fn parse_body(body: &Bytes) -> Result<Value, ApiError> {
    if body.is_empty() {
        return Ok(Value::Object(serde_json::Map::new()));
    }
    serde_json::from_slice(body)
        .map_err(|e| api_error(StatusCode::BAD_REQUEST, format!("invalid JSON: {e}")))
}

pub fn parse_args<T: DeserializeOwned>(value: Value) -> Result<T, ApiError> {
    serde_json::from_value(value)
        .map_err(|e| api_error(StatusCode::BAD_REQUEST, format!("invalid arguments: {e}")))
}

pub async fn blocking<F>(work: F) -> ApiResult
where
    F: FnOnce() -> Result<Value, String> + Send + 'static,
{
    let res = tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    map_res(res)
}

pub fn map_res(res: Result<Value, String>) -> ApiResult {
    res.map(Json)
        .map_err(|msg| api_error(StatusCode::BAD_REQUEST, msg))
}

#[cfg(test)]
mod desktop_tests {
    use super::*;

    #[tokio::test]
    async fn rejects_process_control_and_local_workspace() {
        for (command, body) in [
            ("agent_probe", "{}"),
            ("worker_spawn", "{}"),
            ("wake_create", "{}"),
            ("bot_create", "{}"),
            ("bot_update", "{}"),
            ("bot_files_list", "{}"),
            ("bot_file_read", "{}"),
            ("bot_file_write", "{}"),
            ("project_files_open", "{}"),
            ("task_create", r#"{"workspace":"/tmp"}"#),
            ("task_update", r#"{"workspace":"/tmp"}"#),
        ] {
            let result = desktop_dispatch(Path(command.to_owned()), Bytes::from(body)).await;
            assert_eq!(result.unwrap_err().0, StatusCode::FORBIDDEN, "{command}");
        }
    }
}
