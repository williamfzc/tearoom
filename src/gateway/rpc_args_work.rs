//! Typed JSON request DTOs for Workers, Files, Panels, and Wakes in RPC gateway.
use crate::store::worker_policy::WorkerPolicy;
use crate::workspace::terminal_target::WakeTarget;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkerListArgs {
    pub task: Option<String>,
    pub state: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkerSpawnArgs {
    pub task: String,
    pub agent: Option<String>,
    pub command: Option<Vec<String>>,
    pub prompt: String,
    pub cwd: Option<String>,
    pub idempotency_key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkerPolicyArgs {
    pub policy: WorkerPolicy,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkerStopArgs {
    pub worker: String,
    pub reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProjectUploadArgs {
    pub project: String,
    pub name: String,
    pub mime: String,
    pub data: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TaskUploadArgs {
    pub task: String,
    pub name: String,
    pub mime: String,
    pub data: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProjectPreviewArgs {
    pub project: String,
    pub file: String,
    pub mime: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TaskPreviewArgs {
    pub task: String,
    pub file: String,
    pub mime: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LinkPreviewArgs {
    pub url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PanelInfoArgs {
    pub project: Option<String>,
    pub task: Option<String>,
    pub bot: Option<String>,
    pub worker: Option<String>,
    pub wake: Option<WakeTarget>,
    pub include_context: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ConfirmArgs {
    pub confirm: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WakeCreateArgs {
    pub project: String,
    pub text: String,
    pub task: Option<String>,
    pub to: Option<Vec<String>>,
    pub cron: Option<String>,
    pub tz: Option<String>,
    pub every: Option<u64>,
    pub in_secs: Option<u64>,
    pub at: Option<String>,
    pub until: Option<String>,
    pub run: Option<Vec<String>>,
    pub run_cwd: Option<String>,
    pub when: Option<String>,
    pub once: Option<bool>,
    pub timeout_secs: Option<u64>,
    pub worker_agent: Option<String>,
    pub worker_model: Option<String>,
    pub worker_prompt: Option<String>,
    pub worker_cwd: Option<String>,
    pub notify: Option<String>,
    pub idempotency_key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WakeSeqArgs {
    pub project: String,
    pub wake_seq: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WakeCancelArgs {
    pub project: String,
    pub wake_seq: u64,
    pub reason: Option<String>,
    pub idempotency_key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct QueueEnqueueArgs {
    pub scope_type: String,
    pub scope_id: String,
    pub text: String,
    pub to: Option<Vec<String>>,
    pub reply_to: Option<u64>,
    pub attachments: Option<Vec<Value>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct QueueUpdateArgs {
    pub scope_type: String,
    pub id: String,
    pub text: Option<String>,
    pub to: Option<Vec<String>>,
    pub reply_to: Option<u64>,
    pub clear_reply_to: Option<bool>,
    pub attachments: Option<Vec<Value>>,
    pub clear_attachments: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct QueueItemArgs {
    pub scope_type: String,
    pub id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct QueueScopeArgs {
    pub scope_type: String,
    pub scope_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct QueueInterruptArgs {
    pub scope_type: String,
    pub scope_id: String,
    pub id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct QueueResumeArgs {
    pub scope_type: String,
    pub scope_id: String,
    pub bot: Option<String>,
}
