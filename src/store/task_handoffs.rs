//! Task creation and edit Records, with assignment handoffs committed atomically.
use super::bots::resolve_bot_tx;
use super::inbox::Source;
use super::streams::{append_tx, Stream};
use super::task_mail::enqueue_task_tx;
use crate::core::{AppendRequest, Task};
use anyhow::Result;
use rusqlite::Transaction;
use serde_json::{json, Map, Value};

/// Exact field-level diffs applied by a Task update transaction.
#[derive(Clone, Debug, Default)]
pub(crate) struct TaskChanges {
    pub title: Option<(String, String)>,
    pub description_changed: bool,
    pub workspace: Option<(Option<String>, Option<String>)>,
    pub tags_added: Vec<String>,
    pub tags_removed: Vec<String>,
    pub assigned: Vec<String>,
    pub unassigned: Vec<String>,
}

impl TaskChanges {
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && !self.description_changed
            && self.workspace.is_none()
            && self.tags_added.is_empty()
            && self.tags_removed.is_empty()
            && self.assigned.is_empty()
            && self.unassigned.is_empty()
    }
}

pub(crate) fn append_task_created_tx(
    tx: &Transaction<'_>,
    task: &Task,
    author: &str,
    handoff: bool,
) -> Result<()> {
    let mut obj = Map::new();
    obj.insert("type".into(), json!("task_created"));
    obj.insert("title".into(), json!(task.title));
    if !task.description.trim().is_empty() {
        obj.insert("description".into(), json!(task.description));
    }
    if let Some(workspace) = &task.workspace {
        obj.insert("workspace".into(), json!(workspace));
    }
    if !task.tags.is_empty() {
        obj.insert("tags".into(), json!(task.tags));
    }
    if !task.assignees.is_empty() {
        obj.insert("assignees".into(), json!(task.assignees));
    }
    let handoff_bots = if handoff {
        task.assignees.as_slice()
    } else {
        &[]
    };
    append_assignment_event(tx, task, author, obj, handoff_bots)
}

pub(crate) fn append_task_updated_tx(
    tx: &Transaction<'_>,
    task: &Task,
    author: &str,
    changes: &TaskChanges,
    handoff_bots: &[String],
) -> Result<()> {
    if changes.is_empty() && handoff_bots.is_empty() {
        return Ok(());
    }
    let mut obj = Map::new();
    obj.insert("type".into(), json!("task_updated"));
    if let Some((from, to)) = &changes.title {
        obj.insert("title".into(), json!({"from": from, "to": to}));
    }
    if changes.description_changed {
        obj.insert("description_changed".into(), json!(true));
    }
    if let Some((from, to)) = &changes.workspace {
        obj.insert("workspace".into(), json!({"from": from, "to": to}));
    }
    if !changes.tags_added.is_empty() {
        obj.insert("tags_added".into(), json!(changes.tags_added));
    }
    if !changes.tags_removed.is_empty() {
        obj.insert("tags_removed".into(), json!(changes.tags_removed));
    }
    if !changes.assigned.is_empty() {
        obj.insert("assigned".into(), json!(changes.assigned));
    }
    if !changes.unassigned.is_empty() {
        obj.insert("unassigned".into(), json!(changes.unassigned));
    }
    append_assignment_event(tx, task, author, obj, handoff_bots)
}

fn append_assignment_event(
    tx: &Transaction<'_>,
    task: &Task,
    author: &str,
    mut obj: Map<String, Value>,
    assigned: &[String],
) -> Result<()> {
    if !assigned.is_empty() {
        obj.insert("handoff".into(), json!(assigned));
    }
    let woke: Vec<_> = assigned
        .iter()
        .filter(|id| {
            !task.status.is_closed() && id.as_str() != author && task.assignees.contains(id)
        })
        .collect();
    if !woke.is_empty() {
        obj.insert("woke".into(), json!(woke));
    }
    let record = append_tx(
        tx,
        Stream::Task,
        &task.id,
        AppendRequest {
            author,
            content: &Value::Object(obj).to_string(),
            idempotency_key: "",
            allow_runtime_author: true,
        },
    )?
    .record;
    let source = Source::TaskAssignment {
        task: &task.id,
        seq: record.seq,
    };
    for id in woke {
        let bot = resolve_bot_tx(tx, id)?;
        enqueue_task_tx(
            tx,
            &task.id,
            &bot.id,
            source,
            &format!("Task #{} assigned to you: {}", task.number, task.title),
        )?;
    }
    Ok(())
}
