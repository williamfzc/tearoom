//! The one place `tasks.status` changes. Every path — an explicit
//! `task status --set`, a Worker spawn, a linked wake registering, ending, or
//! firing — commits the new status together with its `task_status` audit
//! Record, and a closing Task also stops its live Workers and ends the wake
//! it waited on.
use super::streams::{append_tx, content_tx, used_key_tx, Stream};
use super::task_events::{task_status_json, TaskStatusMeta};
use super::task_mail::close_task_mailboxes_tx;
use super::tasks::resolve_task_tx;
use super::Store;
use crate::core::{AppendRequest, Task, TaskStatus, RUNTIME_AUTHOR};
use anyhow::{bail, Context, Result};
use chrono::Utc;
use rusqlite::{params, Transaction, TransactionBehavior};
use serde_json::Value;

impl Store {
    /// An explicit transition by `author`. A retry carrying the key of a
    /// transition that already landed returns the Task as it stands; the same
    /// key naming a different transition is refused.
    pub fn transition_task(
        &self,
        task_ref: &str,
        to: TaskStatus,
        note: &str,
        author: &str,
        idempotency_key: &str,
    ) -> Result<Task> {
        let note = note.trim();
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = resolve_task_tx(&tx, task_ref)?;
        let used = used_key_tx(&tx, Stream::Task, &task.id, author, idempotency_key)?;
        if let Some(seq) = used {
            let first = content_tx(&tx, Stream::Task, &task.id, seq)?;
            if !same_transition(&first, to, note)? {
                bail!("idempotency conflict for key {idempotency_key:?}");
            }
        } else {
            transition_task_tx(
                &tx,
                &task,
                to,
                note,
                None,
                None,
                author,
                idempotency_key,
                &TaskStatusMeta::default(),
            )?;
        }
        let task = resolve_task_tx(&tx, &task.id)?;
        tx.commit()?;
        Ok(task)
    }
}

/// The transition guard. A closed Task only moves back to `in_progress`
/// (reopening). A Task bound to a wake leaves `waiting` only through that
/// wake — `wake` names it when the wake itself fires or ends — or by closing,
/// so a stale wake can never resume a Task that stopped waiting on it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn transition_task_tx(
    tx: &Transaction<'_>,
    task: &Task,
    to: TaskStatus,
    note: &str,
    waiting_wake_seq: Option<u64>,
    wake: Option<u64>,
    author: &str,
    idempotency_key: &str,
    meta: &TaskStatusMeta<'_>,
) -> Result<()> {
    let reopening = task.status.is_closed();
    if reopening && to != TaskStatus::InProgress {
        bail!(
            "Task {:?} is {}; reopen it to change it",
            task.id,
            task.status.as_str()
        );
    }
    if reopening && note.is_empty() {
        bail!("a reason is required to reopen a Task");
    }
    if matches!(
        to,
        TaskStatus::Waiting | TaskStatus::Delivered | TaskStatus::Canceled
    ) && note.is_empty()
    {
        bail!("a reason is required to move a Task to {}", to.as_str());
    }
    let bound = task.waiting_wake_seq;
    match (to, waiting_wake_seq, bound) {
        (TaskStatus::Waiting, _, Some(seq)) if wake.is_none() => bail!(
            "Task {:?} is already waiting on Wake e{seq}; that wake ends first",
            task.id
        ),
        (TaskStatus::Waiting, Some(_), None) if task.status != TaskStatus::InProgress => bail!(
            "only an in_progress Task can wait on a wake; Task {:?} is {}",
            task.id,
            task.status.as_str()
        ),
        (to, Some(_), _) if to != TaskStatus::Waiting => bail!("only a waiting Task binds a wake"),
        _ => {}
    }
    if let Some(seq) = bound {
        if !to.is_closed() && wake != Some(seq) {
            bail!(
                "Task {:?} is waiting on Wake e{seq}; cancel that wake or close the Task",
                task.id
            );
        }
    }
    tx.execute(
        "UPDATE tasks SET status=?1,status_note=?2,waiting_wake_seq=?3,updated=?4 WHERE id=?5",
        params![
            to.as_str(),
            note,
            waiting_wake_seq.map(|seq| seq as i64),
            Utc::now().to_rfc3339(),
            task.id
        ],
    )?;
    let stopped_workers = if to.is_closed() {
        let mut stmt = tx.prepare(
            "SELECT id FROM workers
             WHERE task_id=?1 AND state IN ('pending','launching','running','unconfirmed')
             ORDER BY created,id",
        )?;
        let ids = stmt
            .query_map([&task.id], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        ids
    } else {
        Vec::new()
    };
    let mut enriched = meta.clone();
    if !stopped_workers.is_empty() {
        enriched.stopped_workers = &stopped_workers;
    }
    if to.is_closed() && bound.is_some() {
        enriched.canceled_wake = bound;
    }
    let audit = task_status_json(task.status, to, note, &enriched);
    append_tx(
        tx,
        Stream::Task,
        &task.id,
        AppendRequest {
            author,
            content: &audit,
            idempotency_key,
            allow_runtime_author: true,
        },
    )?;
    if to.is_closed() {
        tx.execute(
            "UPDATE workers SET stop_requested=1
             WHERE task_id=?1 AND state IN ('pending','launching','running','unconfirmed')",
            [&task.id],
        )?;
        close_task_mailboxes_tx(tx, &task.id)?;
        if let Some(ended) = bound {
            end_wake_tx(tx, &task.project_id, ended)?;
        }
    }
    Ok(())
}

/// A closing Task ends the one-shot wake it waited on, in the same
/// transaction, so its command stops and nothing later resumes the Task.
fn end_wake_tx(tx: &Transaction<'_>, project_id: &str, wake_seq: u64) -> Result<()> {
    let cancel = serde_json::json!({
        "text": "Task closed",
        "reply_to": wake_seq,
        "cancel": true,
    })
    .to_string();
    append_tx(
        tx,
        Stream::Project,
        project_id,
        AppendRequest {
            author: RUNTIME_AUTHOR,
            content: &cancel,
            idempotency_key: "",
            allow_runtime_author: true,
        },
    )?;
    Ok(())
}

/// Whether the Record a key first wrote is this same status transition.
fn same_transition(content: &str, to: TaskStatus, note: &str) -> Result<bool> {
    let value: Value =
        serde_json::from_str(content).context("the Record under this key is not JSON")?;
    Ok(value["type"] == "task_status" && value["to"] == to.as_str() && value["text"] == note)
}
