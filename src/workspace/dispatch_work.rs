//! Transport-neutral RPC dispatch for Tasks, Workers, Files, and Runtime.
use super::dispatch::{
    blocking, map_res, parse_args, DispatchError, DispatchPolicy, DispatchResult,
};
use super::dispatch_ops::dispatch_ops;
use super::rpc_args::*;
use super::rpc_args_work::*;
use super::{
    link_preview, project_commands, runtime_commands, scoped_files, task_commands, terminal_target,
    worker_commands,
};
use serde_json::Value;

pub(super) async fn dispatch_secondary(
    command: &str,
    payload: Value,
    policy: DispatchPolicy,
) -> DispatchResult {
    match command {
        "task_create" => {
            let a: TaskCreateArgs = parse_args(payload)?;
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
            let a: TaskUpdateArgs = parse_args(payload)?;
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
            let a: TaskStatusArgs = parse_args(payload)?;
            map_res(task_commands::task_status(a.task, a.set, a.text, a.idempotency_key).await)
        }
        "task_note" => {
            let a: TaskNoteArgs = parse_args(payload)?;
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
            let a: TaskDeleteArgs = parse_args(payload)?;
            map_res(task_commands::task_delete(a.task, a.confirm).await)
        }
        "task_detail" => {
            let a: TaskRefArgs = parse_args(payload)?;
            blocking(move || task_commands::task_detail(a.task)).await
        }
        "task_records" => {
            let a: TaskRecordsArgs = parse_args(payload)?;
            blocking(move || task_commands::task_records(a.task, a.after, a.tail)).await
        }
        "task_bot_restart" => {
            let a: TaskBotRestartArgs = parse_args(payload)?;
            map_res(task_commands::task_bot_restart(a.task, a.bot, a.confirm, a.new_session).await)
        }
        "task_bot_new_session" => {
            let a: TaskBotRestartArgs = parse_args(payload)?;
            map_res(task_commands::task_bot_new_session(a.task, a.bot, a.confirm).await)
        }
        "project_compact" => {
            let a: ProjectCompactArgs = parse_args(payload)?;
            map_res(project_commands::project_compact(a.project, a.bot, a.text).await)
        }
        "worker_list" => {
            let a: WorkerListArgs = parse_args(payload)?;
            blocking(move || worker_commands::worker_list(a.task, a.state)).await
        }
        "worker_spawn" => {
            let a: WorkerSpawnArgs = parse_args(payload)?;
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
            let a: WorkerPolicyArgs = parse_args(payload)?;
            blocking(move || worker_commands::worker_policy_update(a.policy)).await
        }
        "worker_stop" => {
            let a: WorkerStopArgs = parse_args(payload)?;
            map_res(worker_commands::worker_stop(a.worker, a.reason).await)
        }
        "project_file_preview" => {
            let a: ProjectPreviewArgs = parse_args(payload)?;
            map_res(scoped_files::project_file_preview(a.project, a.file, a.mime).await)
        }
        "task_file_preview" => {
            let a: TaskPreviewArgs = parse_args(payload)?;
            map_res(scoped_files::task_file_preview(a.task, a.file, a.mime).await)
        }
        "link_preview" => {
            let a: LinkPreviewArgs = parse_args(payload)?;
            map_res(link_preview::link_preview(a.url).await)
        }
        "panel_info" => {
            let a: PanelInfoArgs = parse_args(payload)?;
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
            let address = payload
                .get("address")
                .and_then(Value::as_str)
                .ok_or_else(|| DispatchError::bad_request("address is required"))?;
            map_res(runtime_commands::runtime_cleanup_orphan(address.to_owned()).await)
        }
        "runtime_cleanup_finished" => map_res(runtime_commands::runtime_cleanup_finished().await),
        "service_restart" => map_res(runtime_commands::service_restart().await),
        "hc_restart" => {
            let a: ConfirmArgs = parse_args(payload)?;
            map_res(runtime_commands::hc_restart(a.confirm).await)
        }
        "project_files_open" => open_local(command, policy, payload, OpenKind::Project).await,
        "task_files_open" => open_local(command, policy, payload, OpenKind::TaskFiles).await,
        "task_workspace_open" => {
            open_local(command, policy, payload, OpenKind::TaskWorkspace).await
        }
        "remote_status" | "remote_start" | "remote_cancel" | "remote_stop" => {
            Err(desktop_only(command))
        }
        other => dispatch_ops(other, payload).await,
    }
}

enum OpenKind {
    Project,
    TaskFiles,
    TaskWorkspace,
}

async fn open_local(
    command: &str,
    policy: DispatchPolicy,
    payload: Value,
    kind: OpenKind,
) -> DispatchResult {
    if policy != DispatchPolicy::Local {
        return Err(desktop_only(command));
    }
    let res = match kind {
        OpenKind::Project => {
            let a: ProjectRefArgs = parse_args(payload)?;
            scoped_files::project_files_open(a.project).await
        }
        OpenKind::TaskFiles => {
            let a: TaskRefArgs = parse_args(payload)?;
            scoped_files::task_files_open(a.task).await
        }
        OpenKind::TaskWorkspace => {
            let a: TaskRefArgs = parse_args(payload)?;
            scoped_files::task_workspace_open(a.task).await
        }
    };
    res.map(|()| Value::Null)
        .map_err(DispatchError::bad_request)
}

fn desktop_only(command: &str) -> DispatchError {
    DispatchError::bad_request(format!(
        "command `{command}` is only available in the local desktop window"
    ))
}
