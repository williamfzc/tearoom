//! Task Bot-assignment persistence: explicit `@assignee` lists and implicit
//! Bot self-assignment when creating Tasks or spawning Workers.
use super::bots::resolve_bot_tx;
use super::tasks::resolve_task_tx;
use super::Store;
use crate::core::Task;
use anyhow::Result;
use chrono::Utc;
use rusqlite::{params, Connection, Transaction, TransactionBehavior};

impl Store {
    /// Add and/or remove Bot assignees on a Task in one transaction.
    pub fn update_task_assignees(
        &self,
        task_ref: &str,
        add: &[String],
        remove: &[String],
    ) -> Result<Task> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = resolve_task_tx(&tx, task_ref)?;
        let now = Utc::now().to_rfc3339();
        for reference in add {
            let bot = resolve_bot_tx(&tx, reference)?;
            tx.execute(
                "INSERT OR IGNORE INTO task_assignees(task_id,bot_id,created) VALUES(?1,?2,?3)",
                params![task.id, bot.id, now],
            )?;
        }
        for reference in remove {
            let bot = resolve_bot_tx(&tx, reference)?;
            tx.execute(
                "DELETE FROM task_assignees WHERE task_id=?1 AND bot_id=?2",
                params![task.id, bot.id],
            )?;
        }
        let updated = resolve_task_tx(&tx, &task.id)?;
        tx.commit()?;
        Ok(updated)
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
