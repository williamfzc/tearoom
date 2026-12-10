//! Durable doorbell state per `(Task, Bot)` side-thread mailbox and live
//! side-thread panel bookkeeping. Mirrors `knocks.rs` for Task scope.
use super::bots::resolve_bot_tx;
use super::tasks::resolve_task_tx;
use super::Store;
use anyhow::Result;
use rusqlite::params;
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

    #[test]
    fn reset_task_knock_resolves_number_and_name_refs() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("lead", &["echo".into()]).unwrap();
        let project = store.create_project("Board", &[]).unwrap();
        let task = store.create_task(&project.id, "First", "", &[]).unwrap();
        assert_eq!(task.number, 1);

        // Seed a legacy task_bot_knocks row to verify cleanup compatibility.
        store
            .conn()
            .unwrap()
            .execute(
                "INSERT INTO task_bot_knocks
                   (task_id,bot_id,panel,in_flight,launch_fails,knock_retries,next_retry_ms,attention)
                 VALUES (?1,?2,'tr-t-test',1,3,3,9999,'could not be woken')",
                params![task.id, bot.id],
            )
            .unwrap();
        assert_eq!(store.task_bot_mailboxes(Some(&task.id)).unwrap().len(), 1);

        store.reset_task_knock("#1", "@lead").unwrap();
        assert!(store.task_bot_mailboxes(Some(&task.id)).unwrap().is_empty());
    }
}
