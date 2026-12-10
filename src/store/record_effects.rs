//! What a Project Record does besides existing, committed in the Record's own
//! transaction: every Bot it addresses gets an unread inbox row, and a wake
//! moves the Task bound to it — parking on registration, released when the
//! wake is canceled or replaced, resumed when it fires.
use super::bots::resolve_bot_tx;
use super::inbox::{enqueue_bot_direct_tx, enqueue_tx, Source};
use super::task_events::TaskStatusMeta;
use super::task_status::transition_task_tx;
use super::tasks::resolve_task_tx;
use crate::core::{Project, Record, TaskStatus, RUNTIME_AUTHOR, WAKE_EVENT_TYPE};
use anyhow::{bail, Result};
use rusqlite::{params, OptionalExtension, Transaction};
use serde_json::Value;

/// The text a Record says, whichever of the two wire shapes carries it.
pub(super) fn said(value: &Value) -> &str {
    value
        .as_str()
        .or_else(|| value["text"].as_str())
        .unwrap_or("")
}

/// Every Bot a Record addresses gets one unread inbox row. `owner` is not a
/// mailbox: asking the owner raises `Needs you` instead. Task-bound wake
/// firings on decoupled Projects route to the Bot's Direct Project mailbox.
pub(super) fn enqueue_mentions(
    tx: &Transaction<'_>,
    project: &Project,
    rec: &Record,
    value: &Value,
) -> Result<()> {
    let Some(targets) = value["mentions"].as_array() else {
        return Ok(());
    };
    let firing = value["type"].as_str() == Some(WAKE_EVENT_TYPE);
    let wake_task_id = firing
        .then(|| value["wake_event"]["task"].as_str())
        .flatten();
    let wake_seq = value["source_seq"].as_u64().unwrap_or(rec.seq);
    let occurrence = value["wake_event"]["occurrence"].as_u64().unwrap_or(1);
    let summary = said(value);
    for bot in targets
        .iter()
        .filter_map(Value::as_str)
        .filter(|id| *id != "owner")
    {
        let on_project = project.bots.iter().any(|member| member == bot);
        if !on_project && wake_task_id.is_none() {
            continue;
        }
        let source = if firing {
            Source::Wake {
                project: &project.id,
                wake_seq,
                occurrence,
            }
        } else {
            Source::Message {
                project: &project.id,
                seq: rec.seq,
            }
        };
        if on_project {
            enqueue_tx(tx, &project.id, bot, source, summary)?;
        } else if let Some(task_id) = wake_task_id {
            if let Ok(task) = resolve_task_tx(tx, task_id) {
                if !task.status.is_closed() {
                    if let Ok(resolved) = resolve_bot_tx(tx, bot) {
                        let trimmed = summary.trim();
                        let task_summary = if trimmed.is_empty() {
                            format!("Task #{} {}", task.number, task.title)
                        } else {
                            format!("Task #{} {}: {trimmed}", task.number, task.title)
                        };
                        enqueue_bot_direct_tx(tx, &resolved.id, source, &task_summary)?;
                    }
                }
            }
        }
    }
    Ok(())
}

/// A wake firing resumes the Task that waits on it, and only that Task: a
/// late or replaced wake finds no binding of its own and changes nothing.
pub(super) fn apply_wake_firing(
    tx: &Transaction<'_>,
    project: &Project,
    value: &Value,
) -> Result<()> {
    if value["type"].as_str() != Some(WAKE_EVENT_TYPE) {
        return Ok(());
    }
    let Some(source) = value["source_seq"].as_u64() else {
        return Ok(());
    };
    let waiting = wake_at_tx(tx, &project.id, source)?
        .and_then(|wake| wake["task"].as_str().map(str::to_owned));
    let Some(task_id) = waiting else {
        return Ok(());
    };
    let task = resolve_task_tx(tx, &task_id)?;
    if task.waiting_wake_seq != Some(source) {
        return Ok(());
    }
    let task_wake = value["wake_event"]["task"].as_str().is_some();
    let woke: Vec<String> = value["mentions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|id| {
            *id != "owner"
                && (project.bots.iter().any(|m| m == id)
                    || (task_wake && resolve_bot_tx(tx, id).is_ok()))
        })
        .map(str::to_owned)
        .collect();
    let meta = TaskStatusMeta {
        trigger: "wake_fired",
        wake_seq: Some(source),
        wake_occurrence: value["wake_event"]["occurrence"].as_u64(),
        woke: &woke,
        ..Default::default()
    };
    transition_task_tx(
        tx,
        &task,
        TaskStatus::InProgress,
        said(value),
        None,
        Some(source),
        RUNTIME_AUTHOR,
        "",
        &meta,
    )
}

/// A wake Record moves the Task it names. A cancel — alone or carrying its
/// replacement — releases whichever Task still waits on the wake it ends; the
/// new wake then parks its own Task, which must be in progress and unbound.
pub(super) fn apply_wake_effects(
    tx: &Transaction<'_>,
    project_id: &str,
    rec: &Record,
    value: &Value,
) -> Result<()> {
    if value["cancel"].as_bool() == Some(true) {
        let Some(ended) = value["reply_to"].as_u64() else {
            bail!("a cancel needs reply_to naming the wake it ends");
        };
        let Some(old) = wake_at_tx(tx, project_id, ended)? else {
            bail!("reply_to does not name a wake of this Project");
        };
        if let Some(task_id) = old["task"].as_str() {
            let task = resolve_task_tx(tx, task_id)?;
            if task.waiting_wake_seq == Some(ended) {
                let meta = TaskStatusMeta {
                    trigger: "wake_canceled",
                    wake_seq: Some(ended),
                    ..Default::default()
                };
                transition_task_tx(
                    tx,
                    &task,
                    TaskStatus::InProgress,
                    "Wake canceled",
                    None,
                    Some(ended),
                    RUNTIME_AUTHOR,
                    "",
                    &meta,
                )?;
            }
        }
    }
    let Some(wake) = value.get("wake") else {
        return Ok(());
    };
    let Some(task_id) = wake["task"].as_str() else {
        return Ok(());
    };
    let task = resolve_task_tx(tx, task_id)?;
    if task.project_id != project_id {
        bail!("the wake's Task must belong to this Project");
    }
    let recurring = wake.get("every").is_some() || wake.get("cron").is_some();
    if recurring && wake["once"].as_bool() != Some(true) {
        if wake.get("worker").is_some() {
            return Ok(());
        }
        bail!("a Task may only wait on a one-shot wake: add \"once\": true or drop \"task\"");
    }
    let meta = TaskStatusMeta {
        trigger: "wake_registered",
        wake_seq: Some(rec.seq),
        ..Default::default()
    };
    transition_task_tx(
        tx,
        &task,
        TaskStatus::Waiting,
        said(value),
        Some(rec.seq),
        None,
        RUNTIME_AUTHOR,
        "",
        &meta,
    )
}

/// The wake clause of the Project Record at `seq`, or `None` when no such
/// wake exists — a missing Record and a Record that is not a wake alike.
fn wake_at_tx(tx: &Transaction<'_>, project_id: &str, seq: u64) -> Result<Option<Value>> {
    let content: Option<String> = tx
        .query_row(
            "SELECT content FROM project_records WHERE project_id=?1 AND seq=?2",
            params![project_id, seq as i64],
            |r| r.get(0),
        )
        .optional()?;
    let Some(content) = content else {
        return Ok(None);
    };
    let value: Value = serde_json::from_str(&content)?;
    Ok(value.get("wake").cloned())
}
