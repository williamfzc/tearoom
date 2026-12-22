//! Typed JSON request DTOs for Bots, Projects, and Tasks in the HTTP RPC gateway.
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ThemeUpdateArgs {
    pub appearance: Option<String>,
    pub theme: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AgentProbeArgs {
    pub command: Vec<String>,
    pub timeout_secs: Option<u64>,
    pub cwd: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HcTemplateSaveArgs {
    pub name: String,
    pub command: String,
    pub description: Option<String>,
    pub ready_quiet: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BotCreateArgs {
    pub name: String,
    pub command: Vec<String>,
    pub soul: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BotUpdateArgs {
    pub bot: String,
    pub name: Option<String>,
    pub command: Option<Vec<String>>,
    pub soul: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BotDeleteArgs {
    pub bot: String,
    pub confirm: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BotThreadCreateArgs {
    pub bot: String,
    pub title: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BotThreadCloseArgs {
    pub project: String,
    pub confirm: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BotFilesListArgs {
    pub bot: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BotFileReadArgs {
    pub bot: String,
    pub path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BotFileWriteArgs {
    pub bot: String,
    pub path: String,
    pub content: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProjectCreateArgs {
    pub title: String,
    pub description: Option<String>,
    pub bots: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProjectUpdateArgs {
    pub project: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub add_bots: Option<Vec<String>>,
    pub remove_bots: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProjectDeleteArgs {
    pub project: String,
    pub confirm: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProjectRestartArgs {
    pub project: String,
    pub bot: String,
    pub confirm: Option<bool>,
    pub new_session: Option<bool>,
    pub stop: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProjectCompactArgs {
    pub project: String,
    pub bot: String,
    pub text: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProjectRefArgs {
    pub project: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProjectRecordsArgs {
    pub project: String,
    pub after: Option<u64>,
    pub tail: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProjectSendArgs {
    pub project: String,
    pub text: Option<String>,
    pub to: Option<Vec<String>>,
    pub quiet: Option<bool>,
    pub reply_to: Option<u64>,
    pub cancel: Option<bool>,
    pub idempotency_key: Option<String>,
    pub json: Option<String>,
    pub attachments: Option<Vec<Value>>,
    pub follow_up: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ResetKnockArgs {
    pub project: String,
    pub bot: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TaskCreateArgs {
    pub project: String,
    pub title: String,
    pub description: Option<String>,
    pub workspace: Option<String>,
    pub tags: Option<Vec<String>>,
    pub assign_bots: Option<Vec<String>>,
    pub handoff: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TaskUpdateArgs {
    pub task: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub workspace: Option<String>,
    pub add_tags: Option<Vec<String>>,
    pub remove_tags: Option<Vec<String>>,
    pub assign_bots: Option<Vec<String>>,
    pub unassign_bots: Option<Vec<String>>,
    pub handoff: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TaskStatusArgs {
    pub task: String,
    pub set: String,
    pub text: String,
    pub idempotency_key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TaskNoteArgs {
    pub task: String,
    pub text: String,
    pub to: Option<Vec<String>>,
    pub ask_options: Option<Vec<String>>,
    pub reply_to: Option<u64>,
    pub quiet: Option<bool>,
    pub ask_action: Option<String>,
    pub idempotency_key: Option<String>,
    pub attachments: Option<Vec<Value>>,
    pub follow_up: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TaskDeleteArgs {
    pub task: String,
    pub confirm: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TaskBotRestartArgs {
    pub task: String,
    pub bot: String,
    pub confirm: Option<bool>,
    pub new_session: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TaskRefArgs {
    pub task: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TaskRecordsArgs {
    pub task: String,
    pub after: Option<u64>,
    pub tail: Option<usize>,
}
