//! Durable doorbell state per `(Project, Bot)` mailbox and the bookkeeping of
//! which Bot sessions are live. A knock is attempted only after its intent is
//! written here, so a service that dies mid-knock resumes without guessing.
use super::Store;
use anyhow::{bail, Result};
use rusqlite::{params, TransactionBehavior};
use serde::Serialize;

/// One mailbox as a service tick sees it: its unread mail, the knock state,
/// whether a Bot session is live, and whether the Bot is still on the Project.
#[derive(Clone, Debug, Serialize)]
pub struct BotMailbox {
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
    pub member: bool,
}

impl Store {
    /// Every mailbox with unread mail or a live session, optionally for one
    /// Project only.
    pub fn bot_mailboxes(&self, project: Option<&str>) -> Result<Vec<BotMailbox>> {
        let conn = self.conn()?;
        let mut statement = conn.prepare(
            "WITH unread AS (
               SELECT project_id,bot_id,count(*) AS total,max(inbox_seq) AS latest
               FROM bot_inbox WHERE acked_at IS NULL GROUP BY project_id,bot_id
             ), staged AS (
               SELECT s.scope_id AS project_id, je.value AS bot_id
               FROM staged_messages s, json_each(s.target_bots_json) je
               WHERE s.paused=0 AND s.scope_type='project'
               UNION
               SELECT p.id AS project_id, je.value AS bot_id
               FROM staged_messages s, json_each(s.target_bots_json) je
               JOIN projects p ON p.direct_bot_id=je.value
               WHERE s.paused=0 AND s.scope_type='task'
             ), pairs AS (
               SELECT project_id,bot_id FROM unread
               UNION SELECT project_id,bot_id FROM active_bot_panels
               UNION SELECT project_id,bot_id FROM staged
             )
             SELECT pairs.project_id,pairs.bot_id,COALESCE(k.panel,''),COALESCE(k.in_flight,0),
                    COALESCE(k.last_knock_seq,0),COALESCE(k.launch_fails,0),COALESCE(k.knock_retries,0),
                    COALESCE(k.next_retry_ms,0),COALESCE(k.attention,''),COALESCE(u.total,0),
                    COALESCE(u.latest,0),a.bot_id IS NOT NULL,p.bot_id IS NOT NULL
             FROM pairs LEFT JOIN unread u USING(project_id,bot_id)
             LEFT JOIN bot_knocks k USING(project_id,bot_id)
             LEFT JOIN active_bot_panels a USING(project_id,bot_id)
             LEFT JOIN project_bots p USING(project_id,bot_id)
             WHERE (?1 IS NULL OR pairs.project_id=?1)
             ORDER BY pairs.project_id,pairs.bot_id",
        )?;
        let rows = statement.query_map([project], |row| {
            let number = |index: usize| row.get::<_, i64>(index);
            Ok(BotMailbox {
                project_id: row.get(0)?,
                bot_id: row.get(1)?,
                panel: row.get(2)?,
                in_flight: number(3)? != 0,
                last_knock_seq: number(4)? as u64,
                launch_fails: number(5)? as u32,
                knock_retries: number(6)? as u32,
                next_retry_ms: number(7)? as u64,
                attention: row.get(8)?,
                unread: number(9)? as u64,
                latest: number(10)? as u64,
                active: row.get(11)?,
                member: row.get(12)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Write the next knock state, but only if the mailbox is still exactly as
    /// it was read: an acknowledgment that landed in between wins. Returns
    /// whether the write happened.
    pub(crate) fn update_knock(&self, old: &BotMailbox, next: &BotMailbox) -> Result<bool> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO bot_knocks(project_id,bot_id,panel)
             SELECT project_id,bot_id,?3 FROM project_bots WHERE project_id=?1 AND bot_id=?2",
            params![next.project_id, next.bot_id, next.panel],
        )?;
        if inserted == 0 && old.panel.is_empty() {
            return Ok(false);
        }
        let changed = tx.execute(
            "UPDATE bot_knocks
             SET in_flight=?3,last_knock_seq=?4,launch_fails=?5,knock_retries=?6,next_retry_ms=?7,attention=?8
             WHERE project_id=?1 AND bot_id=?2 AND in_flight=?9 AND last_knock_seq=?10
               AND launch_fails=?11 AND knock_retries=?12 AND next_retry_ms=?13 AND attention=?14
               AND EXISTS(SELECT 1 FROM bot_inbox
                          WHERE project_id=?1 AND bot_id=?2 AND acked_at IS NULL)",
            params![
                next.project_id,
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
                "INSERT OR IGNORE INTO active_bot_panels(project_id,bot_id) VALUES(?1,?2)",
                params![next.project_id, next.bot_id],
            )?;
        }
        tx.commit()?;
        Ok(changed != 0)
    }

    /// Start over for one Bot after its command was fixed or its terminal
    /// unblocked: the next tick knocks immediately.
    pub fn reset_knock(&self, project_id: &str, bot_id: &str) -> Result<()> {
        let conn = self.conn()?;
        let member: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM project_bots WHERE project_id=?1 AND bot_id=?2)",
            params![project_id, bot_id],
            |r| r.get(0),
        )?;
        if !member {
            bail!("Bot is not on this Project");
        }
        reset_knock_tx(&conn, project_id, bot_id)
    }

    /// hc confirmed this `(Project, Bot)` terminal is gone.
    pub fn clear_bot_panel(&self, project_id: &str, bot_id: &str) -> Result<()> {
        self.conn()?.execute(
            "DELETE FROM active_bot_panels WHERE project_id=?1 AND bot_id=?2",
            params![project_id, bot_id],
        )?;
        Ok(())
    }

    /// Clear active panels and in-flight/retry state for Bot sessions that
    /// vanished in an `hc` crash, preserving unread `bot_inbox` rows and `attention`.
    pub fn clear_vanished_bot_panels(&self, vanished: &[(String, String)]) -> Result<()> {
        if vanished.is_empty() {
            return Ok(());
        }
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (project_id, bot_id) in vanished {
            tx.execute(
                "DELETE FROM active_bot_panels WHERE project_id=?1 AND bot_id=?2",
                params![project_id, bot_id],
            )?;
            tx.execute(
                "UPDATE bot_knocks
                 SET in_flight=0,knock_retries=0,next_retry_ms=0
                 WHERE project_id=?1 AND bot_id=?2",
                params![project_id, bot_id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The service stopped: no session is live and no knock is in flight.
    /// Unacknowledged mail is untouched, so the next start knocks again.
    pub fn clear_bot_runtime(&self) -> Result<()> {
        self.conn()?.execute_batch(
            "BEGIN IMMEDIATE;
             UPDATE bot_knocks SET in_flight=0;
             DELETE FROM active_bot_panels;
             UPDATE task_bot_knocks SET in_flight=0;
             DELETE FROM active_task_bot_panels;
             COMMIT;",
        )?;
        Ok(())
    }
}

/// Clear retry state inside the caller's Store transaction. Membership is
/// checked by the caller because callers such as session reset resolve it.
pub(crate) fn reset_knock_tx(
    conn: &rusqlite::Connection,
    project_id: &str,
    bot_id: &str,
) -> Result<()> {
    conn.execute(
        "UPDATE bot_knocks
         SET in_flight=0,launch_fails=0,knock_retries=0,next_retry_ms=0,attention=''
         WHERE project_id=?1 AND bot_id=?2",
        params![project_id, bot_id],
    )?;
    Ok(())
}
