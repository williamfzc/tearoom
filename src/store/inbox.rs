//! The per-(Project, Bot) mailbox. A row is inserted in the same transaction
//! as the event that caused it and leaves only through an explicit ack, so a
//! Bot that crashes after reading finds every item still unacknowledged.
use super::bot_threads::bot_direct_project_tx;
use super::bots::resolve_bot_tx;
use super::projects::resolve_project_tx;
use super::streams::read_record;
use super::tasks::resolve_task_tx;
use super::Store;
use crate::core::Record;
use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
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
    /// A live Worker terminal entering `blocked` or `error` for its caller Bot.
    WorkerBlocked {
        id: &'a str,
        turn: u64,
        state: &'a str,
    },
    /// One occurrence of a Wake firing.
    Wake {
        project: &'a str,
        wake_seq: u64,
        occurrence: u64,
    },
}

impl Source<'_> {
    pub(super) fn kind(&self) -> &'static str {
        match self {
            Self::Message { .. } | Self::TaskComment { .. } | Self::TaskAssignment { .. } => {
                "message"
            }
            Self::Worker(_) => "worker_done",
            Self::WorkerBlocked { .. } => "worker_blocked",
            Self::Wake { .. } => "wake",
        }
    }
    pub(super) fn key(&self) -> String {
        match self {
            Self::Message { project, seq } => format!("msg:{project}:{seq}"),
            Self::TaskComment { task, seq } => format!("task_note:{task}:{seq}"),
            Self::TaskAssignment { task, seq } => format!("task_assignment:{task}:{seq}"),
            Self::Worker(id) => format!("worker:{id}"),
            Self::WorkerBlocked { id, turn, state } => {
                format!("worker_blocked:{id}:{turn}:{state}")
            }
            Self::Wake {
                project,
                wake_seq,
                occurrence,
            } => format!("wake:{project}:{wake_seq}:{occurrence}"),
        }
    }
    pub(super) fn reference(&self) -> String {
        match self {
            Self::Message { seq, .. } | Self::Wake { wake_seq: seq, .. } => seq.to_string(),
            Self::TaskComment { task, seq } | Self::TaskAssignment { task, seq } => {
                format!("task:{task}:{seq}")
            }
            Self::Worker(id) | Self::WorkerBlocked { id, .. } => (*id).to_owned(),
        }
    }
}

/// Insert one unread item for a recipient unless its source already reached
/// them. It runs inside the originating event's transaction, so the dense
/// `inbox_seq` is assigned under that transaction's write lock.
pub(crate) fn enqueue_tx(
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

/// Insert one unread item into a Bot's Direct Project mailbox inside the
/// originating event's transaction. Returns `true` when the Bot has a Direct
/// Project and the enqueue statement ran.
pub(crate) fn enqueue_bot_direct_tx(
    tx: &Transaction<'_>,
    bot_id: &str,
    source: Source<'_>,
    summary: &str,
) -> Result<bool> {
    let Some(direct_project_id) = bot_direct_project_tx(tx, bot_id)? else {
        return Ok(false);
    };
    enqueue_tx(tx, &direct_project_id, bot_id, source, summary)?;
    Ok(true)
}

/// Validate a Worker's caller binding (owner, Project Bot, or Task Bot).
pub(super) fn validate_worker_caller_tx(
    tx: &Transaction<'_>,
    caller_project_id: Option<&str>,
    caller_task_id: Option<&str>,
    caller_bot_id: Option<&str>,
) -> Result<()> {
    match (caller_bot_id, caller_task_id, caller_project_id) {
        (None, None, None) => Ok(()),
        (None, _, _) => bail!("caller Project or Task requires a caller Bot"),
        (Some(_), None, None) => bail!("a caller names both a Project/Task and a Bot, or neither"),
        (Some(bot), Some(task), _) => {
            let _ = resolve_bot_tx(tx, bot)?;
            let _ = resolve_task_tx(tx, task)?;
            Ok(())
        }
        (Some(bot), None, Some(project)) => {
            let project = resolve_project_tx(tx, project)?;
            if !project.bots.iter().any(|member| member == bot) {
                bail!("caller Bot is not on the Project");
            }
            Ok(())
        }
    }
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

    /// Read one Project or Task Record by exact sequence number, if present.
    pub fn record_at(&self, stream_is_task: bool, id: &str, seq: u64) -> Result<Option<Record>> {
        let (table, col) = if stream_is_task {
            ("task_records", "task_id")
        } else {
            ("project_records", "project_id")
        };
        let conn = self.conn()?;
        let sql =
            format!("SELECT {col},seq,author,at,content FROM {table} WHERE {col}=?1 AND seq=?2");
        Ok(conn
            .query_row(&sql, params![id, seq as i64], read_record)
            .optional()?)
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
                 SET in_flight=0,launch_fails=0,knock_retries=0,next_retry_ms=0,attention=''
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
