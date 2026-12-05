//! SQLite persistence for dispatch_cursors, deliveries, and active_panels.
use super::Store;
use anyhow::{bail, Result};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DeliveryState {
    Pending,
    Submitting,
    Submitted,
    Completed,
    Skipped,
    Unknown,
}

impl DeliveryState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Submitting => "submitting",
            Self::Submitted => "submitted",
            Self::Completed => "completed",
            Self::Skipped => "skipped",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(raw: &str) -> Result<Self> {
        match raw {
            "pending" => Ok(Self::Pending),
            "submitting" => Ok(Self::Submitting),
            "submitted" => Ok(Self::Submitted),
            "completed" => Ok(Self::Completed),
            "skipped" => Ok(Self::Skipped),
            "unknown" => Ok(Self::Unknown),
            _ => bail!("unknown delivery state {raw:?}"),
        }
    }

    pub fn is_unresolved(self) -> bool {
        matches!(
            self,
            Self::Pending | Self::Submitting | Self::Submitted | Self::Unknown
        )
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct DeliveryRow {
    pub room_id: String,
    pub seq: u64,
    pub bot_id: String,
    pub panel: String,
    pub state: DeliveryState,
    pub error: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_child_room: Option<String>,
    /// Launches of this panel that died before the first prompt.
    pub attempts: u32,
}

impl Store {
    pub fn dispatch_cursor(&self, room_id: &str) -> Result<u64> {
        let conn = self.conn()?;
        let cur: Option<i64> = conn
            .query_row(
                "SELECT last_seq FROM dispatch_cursors WHERE room_id = ?1",
                params![room_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(cur.unwrap_or(0) as u64)
    }

    pub fn set_dispatch_cursor(&self, room_id: &str, last_seq: u64) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO dispatch_cursors (room_id, last_seq) VALUES (?1, ?2) \
             ON CONFLICT(room_id) DO UPDATE SET last_seq = MAX(last_seq, excluded.last_seq)",
            params![room_id, last_seq as i64],
        )?;
        Ok(())
    }

    pub fn recover_submitting(&self) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE deliveries SET state = 'unknown', error = 'dispatcher stopped while hc submission outcome was unknown' \
             WHERE state = 'submitting'",
            [],
        )?;
        Ok(())
    }

    pub fn mark_submitted_unknown_for_panels(&self, panels: &[String], reason: &str) -> Result<()> {
        if panels.is_empty() {
            return Ok(());
        }
        let set: BTreeSet<&str> = panels.iter().map(String::as_str).collect();
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let rows = list_deliveries_tx(&tx, None)?;
        for d in rows {
            if d.state == DeliveryState::Submitted && set.contains(d.panel.as_str()) {
                tx.execute(
                    "UPDATE deliveries SET state = 'unknown', error = ?1 WHERE room_id = ?2 AND seq = ?3 AND bot_id = ?4",
                    params![reason, d.room_id, d.seq as i64, d.bot_id],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn insert_delivery(&self, row: &DeliveryRow) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT OR IGNORE INTO deliveries (room_id, seq, bot_id, panel, state, error, source_child_room) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                row.room_id,
                row.seq as i64,
                row.bot_id,
                row.panel,
                row.state.as_str(),
                row.error,
                row.source_child_room
            ],
        )?;
        Ok(())
    }

    pub fn update_delivery_state(
        &self,
        room_id: &str,
        seq: u64,
        bot_id: &str,
        state: DeliveryState,
        error: &str,
    ) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE deliveries SET state = ?1, error = ?2 WHERE room_id = ?3 AND seq = ?4 AND bot_id = ?5",
            params![state.as_str(), error, room_id, seq as i64, bot_id],
        )?;
        Ok(())
    }

    /// Counts one more dead-at-once launch of this delivery's panel.
    pub fn set_delivery_attempts(&self, row: &DeliveryRow, attempts: u32) -> Result<()> {
        self.conn()?.execute(
            "UPDATE deliveries SET attempts = ?1 WHERE room_id = ?2 AND seq = ?3 AND bot_id = ?4",
            params![attempts as i64, row.room_id, row.seq as i64, row.bot_id],
        )?;
        Ok(())
    }

    pub fn mark_reply_completed(
        &self,
        room_id: &str,
        reply_seq: u64,
        author_bot_id: &str,
    ) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE deliveries SET state = 'completed', error = '' \
             WHERE room_id = ?1 AND seq = ?2 AND bot_id = ?3 AND state IN ('pending','submitted','unknown')",
            params![room_id, reply_seq as i64, author_bot_id],
        )?;
        Ok(())
    }

    pub fn supersede_pending_child_events(
        &self,
        parent_room: &str,
        bot_id: &str,
        child_room: &str,
        before_seq: u64,
    ) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE deliveries SET state = 'skipped', error = 'coalesced by newer child progress event' \
             WHERE room_id = ?1 AND bot_id = ?2 AND source_child_room = ?3 AND seq < ?4 AND state = 'pending'",
            params![parent_room, bot_id, child_room, before_seq as i64],
        )?;
        Ok(())
    }

    pub fn list_deliveries(&self, room_filter: Option<&str>) -> Result<Vec<DeliveryRow>> {
        let conn = self.conn()?;
        list_deliveries_tx(&conn, room_filter)
    }

    pub fn is_head_of_queue(&self, room_id: &str, seq: u64, bot_id: &str) -> Result<bool> {
        let conn = self.conn()?;
        let blocking: i64 = conn.query_row(
            "SELECT COUNT(*) FROM deliveries \
             WHERE room_id = ?1 AND bot_id = ?2 AND seq < ?3 AND state IN ('pending','submitting','submitted','unknown')",
            params![room_id, bot_id, seq as i64],
            |r| r.get(0),
        )?;
        Ok(blocking == 0)
    }

    pub fn is_active_panel(&self, room_id: &str, bot_id: &str) -> Result<bool> {
        let conn = self.conn()?;
        let n: i64 = conn.query_row(
            "SELECT COUNT(*) FROM active_panels WHERE room_id = ?1 AND bot_id = ?2",
            params![room_id, bot_id],
            |r| r.get(0),
        )?;
        Ok(n > 0)
    }

    /// Every panel row, including Bots since removed from a roster and deleted Rooms.
    pub fn list_active_panels(&self) -> Result<Vec<(String, String)>> {
        let conn = self.conn()?;
        let mut stmt =
            conn.prepare("SELECT room_id, bot_id FROM active_panels ORDER BY room_id, bot_id")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn has_active_panels(&self) -> Result<bool> {
        let conn = self.conn()?;
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM active_panels", [], |r| r.get(0))?;
        Ok(n > 0)
    }

    pub fn mark_active_panel(&self, room_id: &str, bot_id: &str) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT OR IGNORE INTO active_panels (room_id, bot_id) VALUES (?1, ?2)",
            params![room_id, bot_id],
        )?;
        Ok(())
    }

    pub fn clear_active_panel(&self, room_id: &str, bot_id: &str) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "DELETE FROM active_panels WHERE room_id = ?1 AND bot_id = ?2",
            params![room_id, bot_id],
        )?;
        Ok(())
    }

    pub fn clear_room_active_panels(&self, room_id: &str) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "DELETE FROM active_panels WHERE room_id = ?1",
            params![room_id],
        )?;
        Ok(())
    }

    pub fn clear_all_active_panels(&self) -> Result<()> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM active_panels", [])?;
        Ok(())
    }
}

fn list_deliveries_tx(
    conn: &rusqlite::Connection,
    room_filter: Option<&str>,
) -> Result<Vec<DeliveryRow>> {
    let mut stmt = conn.prepare(
        "SELECT room_id, seq, bot_id, panel, state, error, source_child_room, attempts FROM deliveries \
         WHERE (?1 IS NULL OR room_id = ?1) ORDER BY room_id ASC, seq ASC, bot_id ASC",
    )?;
    let rows = stmt.query_map(params![room_filter], |r| {
        let state_str: String = r.get(4)?;
        let state = DeliveryState::parse(&state_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, e.into())
        })?;
        Ok(DeliveryRow {
            room_id: r.get(0)?,
            seq: r.get::<_, i64>(1)? as u64,
            bot_id: r.get(2)?,
            panel: r.get(3)?,
            state,
            error: r.get(5)?,
            source_child_room: r.get(6)?,
            attempts: r.get::<_, i64>(7)? as u32,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(Into::into)
}
