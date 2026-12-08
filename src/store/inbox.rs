//! The per-(Project, Bot) mailbox. A row is inserted in the same transaction
//! as the event that caused it and leaves only through an explicit ack, so a
//! Bot that crashes after reading finds every item still unacknowledged.
use super::bots::resolve_bot_tx;
use super::projects::resolve_project_tx;
use super::Store;
use anyhow::Result;
use chrono::Utc;
use rusqlite::{params, Transaction, TransactionBehavior};
use serde::Serialize;

/// The most characters of the originating text an item carries. The item is a
/// pointer; clients read the source Record or Worker separately.
const SUMMARY_CHARS: usize = 240;

#[derive(Clone, Debug, Serialize)]
pub struct InboxItem {
    pub project_id: String,
    pub bot_id: String,
    pub inbox_seq: u64,
    pub source_key: String,
    pub kind: String,
    pub ref_id: String,
    pub summary: String,
    pub created: String,
    pub acked_at: Option<String>,
}

/// What put an item in a mailbox. Its `source_key` is unique per event, so a
/// replayed or retried event never lands twice for the same recipient.
#[derive(Clone, Copy)]
pub(crate) enum Source<'a> {
    /// A Project Record that addresses the Bot.
    Message { project: &'a str, seq: u64 },
    /// A Task comment that wakes assigned or `@`-mentioned Bots.
    TaskComment { task: &'a str, seq: u64 },
    /// The initial or later handoff of a Task to a Bot.
    TaskAssignment { task: &'a str, seq: u64 },
    /// A Worker settling for the Bot that spawned it.
    Worker(&'a str),
    /// One occurrence of a Wake firing.
    Wake {
        project: &'a str,
        wake_seq: u64,
        occurrence: u64,
    },
}

impl Source<'_> {
    fn kind(&self) -> &'static str {
        match self {
            Self::Message { .. } | Self::TaskComment { .. } | Self::TaskAssignment { .. } => {
                "message"
            }
            Self::Worker(_) => "worker_done",
            Self::Wake { .. } => "wake",
        }
    }
    fn key(&self) -> String {
        match self {
            Self::Message { project, seq } => format!("msg:{project}:{seq}"),
            Self::TaskComment { task, seq } => format!("task_note:{task}:{seq}"),
            Self::TaskAssignment { task, seq } => format!("task_assignment:{task}:{seq}"),
            Self::Worker(id) => format!("worker:{id}"),
            Self::Wake {
                project,
                wake_seq,
                occurrence,
            } => format!("wake:{project}:{wake_seq}:{occurrence}"),
        }
    }
    fn reference(&self) -> String {
        match self {
            Self::Message { seq, .. } | Self::Wake { wake_seq: seq, .. } => seq.to_string(),
            Self::TaskComment { task, seq } | Self::TaskAssignment { task, seq } => {
                format!("task:{task}:{seq}")
            }
            Self::Worker(id) => (*id).to_owned(),
        }
    }
}

/// Insert one unread item for a recipient unless its source already reached
/// them. It runs inside the originating event's transaction, so the dense
/// `inbox_seq` is assigned under that transaction's write lock.
pub(super) fn enqueue_tx(
    tx: &Transaction<'_>,
    project_id: &str,
    bot_id: &str,
    source: Source<'_>,
    summary: &str,
) -> Result<()> {
    let source_key = source.key();
    tx.execute(
        "INSERT OR IGNORE INTO bot_inbox
           (project_id,bot_id,inbox_seq,source_key,kind,ref_id,summary,created)
         VALUES (?1,?2,(SELECT COALESCE(MAX(inbox_seq),0)+1 FROM bot_inbox
                        WHERE project_id=?1 AND bot_id=?2),?3,?4,?5,?6,?7)",
        params![
            project_id,
            bot_id,
            source_key,
            source.kind(),
            source.reference(),
            concise(summary),
            Utc::now().to_rfc3339(),
        ],
    )?;
    Ok(())
}

/// A summary stays a summary: one line, bounded, with an ellipsis when cut.
pub(super) fn concise(text: &str) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = flat.chars().take(SUMMARY_CHARS).collect();
    if flat.chars().count() > SUMMARY_CHARS {
        out.push('…');
    }
    out
}

impl Store {
    /// Unacknowledged items for one Bot on one Project, oldest first; `all`
    /// includes what was already acknowledged. Reading never changes anything.
    pub fn inbox(&self, project_ref: &str, bot_ref: &str, all: bool) -> Result<Vec<InboxItem>> {
        let (project, bot) = {
            let conn = self.conn()?;
            (
                resolve_project_tx(&conn, project_ref)?,
                resolve_bot_tx(&conn, bot_ref)?,
            )
        };
        let conn = self.conn()?;
        let mut statement = conn.prepare(
            "SELECT project_id,bot_id,inbox_seq,source_key,kind,ref_id,summary,created,acked_at
             FROM bot_inbox WHERE project_id=?1 AND bot_id=?2 AND (?3 OR acked_at IS NULL)
             ORDER BY inbox_seq",
        )?;
        let items = statement
            .query_map(params![project.id, bot.id, all], read_item)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(statement);
        Ok(items)
    }

    /// Mark everything up to `up_to` acknowledged. Later items stay unread,
    /// and a Bot that just handled its mail no longer needs a knock retried.
    pub fn ack_inbox(&self, project_ref: &str, bot_ref: &str, up_to: u64) -> Result<u64> {
        let (project, bot) = {
            let conn = self.conn()?;
            (
                resolve_project_tx(&conn, project_ref)?,
                resolve_bot_tx(&conn, bot_ref)?,
            )
        };
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let acknowledged = tx.execute(
            "UPDATE bot_inbox SET acked_at=?4
             WHERE project_id=?1 AND bot_id=?2 AND inbox_seq<=?3 AND acked_at IS NULL",
            params![project.id, bot.id, up_to as i64, Utc::now().to_rfc3339()],
        )?;
        if acknowledged > 0 {
            tx.execute(
                "UPDATE bot_knocks
                 SET in_flight=0,knock_retries=0,next_retry_ms=0,attention=''
                 WHERE project_id=?1 AND bot_id=?2",
                params![project.id, bot.id],
            )?;
        }
        tx.commit()?;
        Ok(acknowledged as u64)
    }
}

fn read_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<InboxItem> {
    Ok(InboxItem {
        project_id: row.get(0)?,
        bot_id: row.get(1)?,
        inbox_seq: row.get::<_, i64>(2)? as u64,
        source_key: row.get(3)?,
        kind: row.get(4)?,
        ref_id: row.get(5)?,
        summary: row.get(6)?,
        created: row.get(7)?,
        acked_at: row.get(8)?,
    })
}
