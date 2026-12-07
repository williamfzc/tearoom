//! Task updates and Bot-assignment persistence: text, tags, explicit
//! `@assignee` lists, implicit Bot self-assignment, and `task_updated` audit.
use super::bots::resolve_bot_tx;
use super::task_events::{append_task_updated_tx, TaskChanges};
use super::tasks::resolve_task_tx;
use super::Store;
use crate::core::{normalize_tag, Task, OWNER_AUTHOR};
use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::{params, Connection, Transaction, TransactionBehavior};

impl Store {
    /// Apply text, tag, and assignee edits in one transaction and commit a
    /// `task_updated` audit Record when any field actually changed.
    #[allow(clippy::too_many_arguments)]
    pub fn update_task(
        &self,
        task_ref: &str,
        title: Option<&str>,
        description: Option<&str>,
        add_tags: &[String],
        remove_tags: &[String],
        assign: &[String],
        unassign: &[String],
        author: &str,
    ) -> Result<Task> {
        let title = title.map(str::trim);
        if title.is_some_and(str::is_empty) {
            bail!("task title is required");
        }
        let add_tags = add_tags
            .iter()
            .map(|tag| normalize_tag(tag))
            .collect::<Result<Vec<_>>>()?;
        let remove_tags = remove_tags
            .iter()
            .map(|tag| normalize_tag(tag))
            .collect::<Result<Vec<_>>>()?;
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = resolve_task_tx(&tx, task_ref)?;
        let now = Utc::now().to_rfc3339();
        let mut changes = TaskChanges::default();
        if let Some(new_title) = title.filter(|t| *t != task.title) {
            changes.title = Some((task.title.clone(), new_title.to_owned()));
        }
        if let Some(new_desc) = description.filter(|d| *d != task.description) {
            changes.description_changed = new_desc != task.description;
        }
        if changes.title.is_some() || changes.description_changed {
            tx.execute(
                "UPDATE tasks SET title=?1,description=?2,updated=?3 WHERE id=?4",
                params![
                    title.unwrap_or(&task.title),
                    description.unwrap_or(&task.description),
                    now,
                    task.id
                ],
            )?;
        }
        for tag in add_tags {
            let n = tx.execute(
                "INSERT OR IGNORE INTO task_tags(task_id,tag) VALUES(?1,?2)",
                params![task.id, tag],
            )?;
            if n > 0 {
                changes.tags_added.push(tag);
            }
        }
        for tag in remove_tags {
            let n = tx.execute(
                "DELETE FROM task_tags WHERE task_id=?1 AND tag=?2",
                params![task.id, tag],
            )?;
            if n > 0 {
                changes.tags_removed.push(tag);
            }
        }
        for reference in assign {
            let bot = resolve_bot_tx(&tx, reference)?;
            let n = tx.execute(
                "INSERT OR IGNORE INTO task_assignees(task_id,bot_id,created) VALUES(?1,?2,?3)",
                params![task.id, bot.id, now],
            )?;
            if n > 0 {
                changes.assigned.push(bot.id);
            }
        }
        for reference in unassign {
            let bot = resolve_bot_tx(&tx, reference)?;
            let n = tx.execute(
                "DELETE FROM task_assignees WHERE task_id=?1 AND bot_id=?2",
                params![task.id, bot.id],
            )?;
            if n > 0 {
                changes.unassigned.push(bot.id);
            }
        }
        if !changes.is_empty() {
            tx.execute(
                "UPDATE tasks SET updated=?1 WHERE id=?2",
                params![now, task.id],
            )?;
            append_task_updated_tx(&tx, &task.id, author, &changes)?;
        }
        let task = resolve_task_tx(&tx, &task.id)?;
        tx.commit()?;
        Ok(task)
    }

    /// Add and/or remove Bot assignees on a Task in one transaction.
    pub fn update_task_assignees(
        &self,
        task_ref: &str,
        add: &[String],
        remove: &[String],
    ) -> Result<Task> {
        self.update_task(task_ref, None, None, &[], &[], add, remove, OWNER_AUTHOR)
    }
}

pub(super) fn assign_bot_tx(
    tx: &Transaction<'_>,
    task_id: &str,
    bot_id: Option<&str>,
) -> Result<()> {
    let Some(bot_id) = bot_id.map(str::trim).filter(|id| !id.is_empty()) else {
        return Ok(());
    };
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM bots WHERE id=?1)",
        [bot_id],
        |r| r.get(0),
    )?;
    if exists {
        tx.execute(
            "INSERT OR IGNORE INTO task_assignees(task_id,bot_id,created) VALUES(?1,?2,?3)",
            params![task_id, bot_id, Utc::now().to_rfc3339()],
        )?;
    }
    Ok(())
}

pub(super) fn assignees(conn: &Connection, id: &str) -> Result<Vec<String>> {
    let mut statement =
        conn.prepare("SELECT bot_id FROM task_assignees WHERE task_id=?1 ORDER BY created,bot_id")?;
    let out = statement
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(statement);
    Ok(out)
}
