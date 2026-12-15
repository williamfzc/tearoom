//! The four product entities — Bot, Project, Task, Worker — and the lifecycle
//! states a Task or a Worker moves through. They carry values and state
//! rules only; persistence and runtime behavior live above this module.
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Bot {
    pub id: String,
    pub name: String,
    pub command: Vec<String>,
    pub created: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Project {
    pub id: String,
    pub number: u64,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub bots: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direct_bot_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_bot_id: Option<String>,
    pub created: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Todo,
    InProgress,
    Waiting,
    Delivered,
    Canceled,
}
impl TaskStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::InProgress => "in_progress",
            Self::Waiting => "waiting",
            Self::Delivered => "delivered",
            Self::Canceled => "canceled",
        }
    }
    pub fn parse(raw: &str) -> Result<Self> {
        match raw {
            "todo" => Ok(Self::Todo),
            "in_progress" => Ok(Self::InProgress),
            "waiting" => Ok(Self::Waiting),
            "delivered" => Ok(Self::Delivered),
            "canceled" => Ok(Self::Canceled),
            _ => bail!("unknown task status {raw:?}"),
        }
    }
    pub fn is_closed(self) -> bool {
        matches!(self, Self::Delivered | Self::Canceled)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Task {
    pub id: String,
    pub number: u64,
    pub project_id: String,
    pub title: String,
    pub description: String,
    pub status: TaskStatus,
    pub status_note: String,
    pub waiting_wake_seq: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    pub tags: Vec<String>,
    pub assignees: Vec<String>,
    pub created: String,
    pub updated: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkerState {
    Pending,
    Launching,
    Running,
    Done,
    Empty,
    Failed,
    Canceled,
    Lost,
    Unconfirmed,
}
impl WorkerState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Launching => "launching",
            Self::Running => "running",
            Self::Done => "done",
            Self::Empty => "empty",
            Self::Failed => "failed",
            Self::Canceled => "canceled",
            Self::Lost => "lost",
            Self::Unconfirmed => "unconfirmed",
        }
    }
    pub fn parse(raw: &str) -> Result<Self> {
        match raw {
            "pending" => Ok(Self::Pending),
            "launching" => Ok(Self::Launching),
            "running" => Ok(Self::Running),
            "done" => Ok(Self::Done),
            "empty" => Ok(Self::Empty),
            "failed" => Ok(Self::Failed),
            "canceled" => Ok(Self::Canceled),
            "lost" => Ok(Self::Lost),
            "unconfirmed" => Ok(Self::Unconfirmed),
            _ => bail!("unknown worker state {raw:?}"),
        }
    }
    pub fn active(self) -> bool {
        matches!(self, Self::Pending | Self::Launching | Self::Running)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Worker {
    pub id: String,
    pub task_id: String,
    pub caller_project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caller_task_id: Option<String>,
    pub caller_bot_id: Option<String>,
    pub command: Vec<String>,
    pub cwd: String,
    pub panel: String,
    pub hc_address: Option<String>,
    pub baseline_turn: Option<u64>,
    pub state: WorkerState,
    pub stop_requested: bool,
    pub prompt_seq: u64,
    pub result_seq: Option<u64>,
    pub diagnostic_tail: Option<String>,
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    pub error: String,
    pub created: String,
    pub started_ms: Option<i64>,
    pub finished_ms: Option<i64>,
    pub cleaned_up: bool,
}

impl Worker {
    /// Whether the command receives its execution brief in argv and starts
    /// running immediately, without waiting for an interactive prompt submit.
    pub fn uses_inline_prompt(&self) -> bool {
        self.command.iter().any(|arg| arg.contains("{prompt}"))
    }
}
