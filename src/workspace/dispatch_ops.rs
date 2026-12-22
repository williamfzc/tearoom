//! Transport-neutral RPC dispatch for staged message queues and Project Wakes.
use super::dispatch::{map_res, parse_args, DispatchError, DispatchResult};
use super::rpc_args_work::{
    QueueEnqueueArgs, QueueInterruptArgs, QueueItemArgs, QueueResumeArgs, QueueScopeArgs,
    QueueUpdateArgs, WakeCancelArgs, WakeCreateArgs, WakeSeqArgs,
};
use super::{queue_commands, wake_commands};
use serde_json::Value;

pub(super) async fn dispatch_ops(command: &str, payload: Value) -> DispatchResult {
    match command {
        "queue_enqueue" => {
            let a: QueueEnqueueArgs = parse_args(payload)?;
            map_res(
                queue_commands::queue_enqueue(
                    a.scope_type,
                    a.scope_id,
                    a.text,
                    a.to,
                    a.reply_to,
                    a.attachments,
                )
                .await,
            )
        }
        "queue_update" => {
            let a: QueueUpdateArgs = parse_args(payload)?;
            map_res(
                queue_commands::queue_update(
                    a.scope_type,
                    a.id,
                    a.text,
                    a.to,
                    a.reply_to,
                    a.clear_reply_to,
                    a.attachments,
                    a.clear_attachments,
                )
                .await,
            )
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
        "wake_create" => {
            let a: WakeCreateArgs = parse_args(payload)?;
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
            let a: WakeSeqArgs = parse_args(payload)?;
            match command {
                "wake_show" => map_res(wake_commands::wake_show(a.project, a.wake_seq).await),
                "wake_pause" => map_res(wake_commands::wake_pause(a.project, a.wake_seq).await),
                "wake_resume" => map_res(wake_commands::wake_resume(a.project, a.wake_seq).await),
                _ => map_res(wake_commands::wake_trigger(a.project, a.wake_seq).await),
            }
        }
        "wake_cancel" => {
            let a: WakeCancelArgs = parse_args(payload)?;
            map_res(
                wake_commands::wake_cancel(a.project, a.wake_seq, a.reason, a.idempotency_key)
                    .await,
            )
        }
        _ => Err(DispatchError::not_found(format!(
            "unknown workspace command `{command}`"
        ))),
    }
}
