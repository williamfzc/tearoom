//! Transport-neutral workspace RPC dispatch shared by the HTTP gateway and MCP server.
//! Maps allowlisted workspace command names onto Tauri-free handlers under an explicit policy.
use super::dispatch_work::dispatch_secondary;
use super::rpc_args::*;
use super::rpc_args_work::{ProjectUploadArgs, TaskUploadArgs};
use super::{agent_discovery, bot_commands, dashboard, project_commands, scoped_files};
use serde::de::DeserializeOwned;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchPolicy {
    /// Full local process authority (used by `tearoom mcp`).
    Local,
    /// Headless HTTP gateway (`tearoom server`): rejects desktop-only open/remote commands.
    RemoteGateway,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchErrorKind {
    BadRequest,
    Forbidden,
    NotFound,
    Internal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DispatchError {
    pub kind: DispatchErrorKind,
    pub message: String,
}

impl DispatchError {
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self {
            kind: DispatchErrorKind::BadRequest,
            message: message.into(),
        }
    }
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self {
            kind: DispatchErrorKind::Forbidden,
            message: message.into(),
        }
    }
    pub fn not_found(message: impl Into<String>) -> Self {
        Self {
            kind: DispatchErrorKind::NotFound,
            message: message.into(),
        }
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self {
            kind: DispatchErrorKind::Internal,
            message: message.into(),
        }
    }
}

pub type DispatchResult = Result<Value, DispatchError>;

pub async fn dispatch_upload(command: &str, payload: Value) -> DispatchResult {
    match command {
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
        _ => Err(DispatchError::not_found("unknown upload command")),
    }
}

pub async fn dispatch(command: &str, payload: Value, policy: DispatchPolicy) -> DispatchResult {
    if policy == DispatchPolicy::Local
        && matches!(
            command,
            "project_attachment_upload" | "task_attachment_upload"
        )
    {
        return dispatch_upload(command, payload).await;
    }
    match command {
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
        other => dispatch_secondary(other, payload, policy).await,
    }
}

pub fn parse_args<T: DeserializeOwned>(value: Value) -> Result<T, DispatchError> {
    serde_json::from_value(value)
        .map_err(|e| DispatchError::bad_request(format!("invalid arguments: {e}")))
}

pub async fn blocking<F>(work: F) -> DispatchResult
where
    F: FnOnce() -> Result<Value, String> + Send + 'static,
{
    let res = tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| DispatchError::internal(e.to_string()))?;
    map_res(res)
}

pub fn map_res(res: Result<Value, String>) -> DispatchResult {
    res.map_err(DispatchError::bad_request)
}

/// Returns true for commands that mutate workspace state and should bump change revisions.
pub fn is_mutating_command(command: &str) -> bool {
    !matches!(
        command,
        "workspace_snapshot"
            | "available_agents"
            | "bot_files_list"
            | "bot_file_read"
            | "project_detail"
            | "project_records"
            | "task_detail"
            | "task_records"
            | "worker_list"
            | "project_file_preview"
            | "task_file_preview"
            | "link_preview"
            | "panel_info"
            | "runtime_status"
            | "wake_show"
            | "project_files_open"
            | "task_files_open"
            | "task_workspace_open"
    )
}
