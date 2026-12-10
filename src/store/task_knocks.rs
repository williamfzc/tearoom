//! Durable doorbell state per `(Task, Bot)` side-thread mailbox and live
//! side-thread panel bookkeeping. Mirrors `knocks.rs` for Task scope.
use super::bots::resolve_bot_tx;
use super::tasks::resolve_task_tx;
use super::Store;
use anyhow::Result;
use rusqlite::{params, TransactionBehavior};
use serde::Serialize;

/// One Task side-thread mailbox as a service tick sees it.
#[derive(Clone, Debug, Serialize)]
pub struct TaskBotMailbox {
    pub task_id: String,
    pub task_number: u64,
    pub project_id: String,
    pub bot_id: String,
    pub panel: String,
    pub in_flight: bool,
    pub last_knock_seq: u64,
    pub launch_fails: u32,
    pub knock_retries: u32,
    pub next_retry_ms: u64,
    pub attention: String,
    pub unread: u64,
    pub latest: u64,
    pub active: bool,
    pub task_open: bool,
    pub bot_exists: bool,
}

impl Store {
    /// Every Task mailbox with unread mail, attention, or a live side-thread panel.
    pub fn task_bot_mailboxes(&self, task: Option<&str>) -> Result<Vec<TaskBotMailbox>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "WITH unread AS (
               SELECT task_id,bot_id,count(*) AS total,max(inbox_seq) AS latest
               FROM task_bot_inbox WHERE acked_at IS NULL GROUP BY task_id,bot_id
             ), pairs AS (
               SELECT task_id,bot_id FROM unread
               UNION SELECT task_id,bot_id FROM active_task_bot_panels
               UNION SELECT task_id,bot_id FROM task_bot_knocks WHERE attention != ''
             )
             SELECT pairs.task_id,COALESCE(t.number,0),COALESCE(t.project_id,''),pairs.bot_id,
                    COALESCE(k.panel,''),COALESCE(k.in_flight,0),COALESCE(k.last_knock_seq,0),
                    COALESCE(k.launch_fails,0),COALESCE(k.knock_retries,0),
                    COALESCE(k.next_retry_ms,0),COALESCE(k.attention,''),COALESCE(u.total,0),
                    COALESCE(u.latest,0),a.bot_id IS NOT NULL,
                    t.id IS NOT NULL AND t.status NOT IN ('delivered','canceled'),
                    b.id IS NOT NULL
             FROM pairs
             LEFT JOIN unread u USING(task_id,bot_id)
             LEFT JOIN task_bot_knocks k USING(task_id,bot_id)
             LEFT JOIN active_task_bot_panels a USING(task_id,bot_id)
             LEFT JOIN tasks t ON t.id=pairs.task_id
             LEFT JOIN bots b ON b.id=pairs.bot_id
             WHERE (?1 IS NULL OR pairs.task_id=?1)
             ORDER BY pairs.task_id,pairs.bot_id",
        )?;
        let rows = stmt.query_map([task], read_mailbox)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Compare-and-set Task knock state; an intervening ack wins.
    pub(crate) fn update_task_knock(
        &self,
        old: &TaskBotMailbox,
        next: &TaskBotMailbox,
    ) -> Result<bool> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO task_bot_knocks(task_id,bot_id,panel)
             SELECT t.id,b.id,?3 FROM tasks t, bots b
             WHERE t.id=?1 AND b.id=?2 AND t.status NOT IN ('delivered','canceled')",
            params![next.task_id, next.bot_id, next.panel],
        )?;
        if inserted == 0 && old.panel.is_empty() {
            return Ok(false);
        }
        let changed = tx.execute(
            "UPDATE task_bot_knocks
             SET in_flight=?3,last_knock_seq=?4,launch_fails=?5,knock_retries=?6,next_retry_ms=?7,attention=?8
             WHERE task_id=?1 AND bot_id=?2 AND in_flight=?9 AND last_knock_seq=?10
               AND launch_fails=?11 AND knock_retries=?12 AND next_retry_ms=?13 AND attention=?14
               AND EXISTS(SELECT 1 FROM task_bot_inbox
                          WHERE task_id=?1 AND bot_id=?2 AND acked_at IS NULL)",
            params![
                next.task_id,
                next.bot_id,
                next.in_flight,
                next.last_knock_seq,
                next.launch_fails,
                next.knock_retries,
                next.next_retry_ms,
                next.attention,
                old.in_flight,
                old.last_knock_seq,
                old.launch_fails,
                old.knock_retries,
                old.next_retry_ms,
                old.attention,
            ],
        )?;
        if changed != 0 && next.active && !old.active {
            tx.execute(
                "INSERT OR IGNORE INTO active_task_bot_panels(task_id,bot_id) VALUES(?1,?2)",
                params![next.task_id, next.bot_id],
            )?;
        }
        tx.commit()?;
        Ok(changed != 0)
    }

    pub fn reset_task_knock(&self, task_id: &str, bot_id: &str) -> Result<()> {
        let conn = self.conn()?;
        let task = resolve_task_tx(&conn, task_id)?;
        let bot = resolve_bot_tx(&conn, bot_id)?;
        reset_task_knock_tx(&conn, &task.id, &bot.id)
    }

    pub fn clear_task_bot_panel(&self, task_id: &str, bot_id: &str) -> Result<()> {
        self.conn()?.execute(
            "DELETE FROM active_task_bot_panels WHERE task_id=?1 AND bot_id=?2",
            params![task_id, bot_id],
        )?;
        Ok(())
    }
}

pub(crate) fn reset_task_knock_tx(
    conn: &rusqlite::Connection,
    task_id: &str,
    bot_id: &str,
) -> Result<()> {
    conn.execute(
        "UPDATE task_bot_knocks
         SET in_flight=0,launch_fails=0,knock_retries=0,next_retry_ms=0,attention=''
         WHERE task_id=?1 AND bot_id=?2",
        params![task_id, bot_id],
    )?;
    Ok(())
}

fn read_mailbox(row: &rusqlite::Row<'_>) -> rusqlite::Result<TaskBotMailbox> {
    let num = |i: usize| row.get::<_, i64>(i);
    Ok(TaskBotMailbox {
        task_id: row.get(0)?,
        task_number: num(1)? as u64,
        project_id: row.get(2)?,
        bot_id: row.get(3)?,
        panel: row.get(4)?,
        in_flight: num(5)? != 0,
        last_knock_seq: num(6)? as u64,
        launch_fails: num(7)? as u32,
        knock_retries: num(8)? as u32,
        next_retry_ms: num(9)? as u64,
        attention: row.get(10)?,
        unread: num(11)? as u64,
        latest: num(12)? as u64,
        active: row.get(13)?,
        task_open: row.get(14)?,
        bot_exists: row.get(15)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{AppendRequest, OWNER_AUTHOR};

    #[test]
    fn reset_task_knock_resolves_number_and_name_refs() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("lead", &["echo".into()]).unwrap();
        let project = store.create_project("Board", &[]).unwrap();
        let task = store.create_task(&project.id, "First", "", &[]).unwrap();
        assert_eq!(task.number, 1);

        store
            .append_task_comment(
                &task.id,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &serde_json::json!({"text": "ping"}).to_string(),
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
                std::slice::from_ref(&bot.id),
            )
            .unwrap();

        let old = store
            .task_bot_mailboxes(Some(&task.id))
            .unwrap()
            .into_iter()
            .next()
            .unwrap();
        let mut next = old.clone();
        next.panel = "tr-t-test".into();
        next.in_flight = true;
        next.launch_fails = 3;
        next.knock_retries = 3;
        next.next_retry_ms = 9_999;
        next.attention = "could not be woken".into();
        assert!(store.update_task_knock(&old, &next).unwrap());

        store.reset_task_knock("#1", "@lead").unwrap();

        let after = store
            .task_bot_mailboxes(Some(&task.id))
            .unwrap()
            .into_iter()
            .next()
            .unwrap();
        assert!(after.attention.is_empty());
        assert!(!after.in_flight);
        assert_eq!(after.launch_fails, 0);
        assert_eq!(after.knock_retries, 0);
        assert_eq!(after.next_retry_ms, 0);
    }
}
