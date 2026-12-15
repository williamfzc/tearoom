//! The two append-only Record streams — a Project's conversation and a Task's
//! audit log — and the one append every writer shares. The caller owns the
//! `BEGIN IMMEDIATE` transaction; inside it this module validates the author,
//! resolves the idempotency key, and assigns the next dense `seq`.
use super::projects::resolve_project_tx;
use super::tasks::resolve_task_tx;
use super::Store;
use crate::core::{
    compact_json, escape_json, fingerprint, AppendRequest, Record, OWNER_AUTHOR, RUNTIME_AUTHOR,
};
use anyhow::{bail, Context, Result};
use chrono::Utc;
use rusqlite::{params, OptionalExtension, Transaction};
use serde_json::value::RawValue;

/// Which Record stream a write or a read addresses.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stream {
    Project,
    Task,
}

impl Stream {
    fn table(self) -> &'static str {
        match self {
            Self::Project => "project_records",
            Self::Task => "task_records",
        }
    }
    fn column(self) -> &'static str {
        match self {
            Self::Project => "project_id",
            Self::Task => "task_id",
        }
    }
    fn scope(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Task => "task",
        }
    }
}

/// A landed Record and whether this call wrote it. A replay of an idempotent
/// key returns the original with `fresh = false`, so nothing downstream runs
/// its effects a second time.
pub(crate) struct Appended {
    pub record: Record,
    pub fresh: bool,
}

/// Append one Record inside `tx`. The same key with identical content returns
/// the original Record; the same key with different content is refused.
pub(crate) fn append_tx(
    tx: &Transaction<'_>,
    stream: Stream,
    id: &str,
    req: AppendRequest<'_>,
) -> Result<Appended> {
    validate_author(
        tx,
        req.author,
        req.allow_runtime_author,
        (stream == Stream::Task).then_some(id),
    )?;
    append_validated_tx(tx, stream, id, req)
}

/// Caller must validate the author and bound stream inside this transaction.
pub(super) fn append_validated_tx(
    tx: &Transaction<'_>,
    stream: Stream,
    id: &str,
    req: AppendRequest<'_>,
) -> Result<Appended> {
    let compact = escape_json(compact_json(req.content)?);
    let fp = fingerprint(req.author, &compact);
    if req.idempotency_key.is_empty() {
        return insert_tx(tx, stream, id, req.author, &compact, &fp, None);
    }
    let hit = tx.query_row(
        "SELECT fingerprint,seq FROM idempotency
         WHERE scope_type=?1 AND scope_id=?2 AND author=?3 AND key=?4",
        params![stream.scope(), id, req.author, req.idempotency_key],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
    );
    let Some((old, seq)) = hit.optional()? else {
        return insert_tx(
            tx,
            stream,
            id,
            req.author,
            &compact,
            &fp,
            Some(req.idempotency_key),
        );
    };
    if old != fp {
        bail!("idempotency conflict for key {:?}", req.idempotency_key);
    }
    let record = load_tx(tx, stream, id, seq as u64)?;
    Ok(Appended {
        record,
        fresh: false,
    })
}

fn insert_tx(
    tx: &Transaction<'_>,
    stream: Stream,
    id: &str,
    author: &str,
    compact: &str,
    fp: &str,
    key: Option<&str>,
) -> Result<Appended> {
    let (table, col) = (stream.table(), stream.column());
    let seq: i64 = tx.query_row(
        &format!("SELECT COALESCE(MAX(seq),0)+1 FROM {table} WHERE {col}=?1"),
        [id],
        |r| r.get(0),
    )?;
    let at = Utc::now().to_rfc3339();
    tx.execute(
        &format!("INSERT INTO {table}({col},seq,author,at,content) VALUES(?1,?2,?3,?4,?5)"),
        params![id, seq, author, at, compact],
    )?;
    if let Some(key) = key {
        tx.execute(
            "INSERT INTO idempotency(scope_type,scope_id,author,key,fingerprint,seq) VALUES(?1,?2,?3,?4,?5,?6)",
            params![stream.scope(), id, author, key, fp, seq],
        )?;
    }
    Ok(Appended {
        record: Record {
            scope_id: id.to_owned(),
            seq: seq as u64,
            author: author.to_owned(),
            at,
            content: RawValue::from_string(compact.to_owned())?,
        },
        fresh: true,
    })
}

/// The seq a key already resolved to on this stream, if it ever did.
pub(crate) fn used_key_tx(
    tx: &rusqlite::Connection,
    stream: Stream,
    id: &str,
    author: &str,
    key: &str,
) -> Result<Option<u64>> {
    let seq = tx.query_row(
        "SELECT seq FROM idempotency WHERE scope_type=?1 AND scope_id=?2 AND author=?3 AND key=?4",
        params![stream.scope(), id, author, key],
        |r| r.get::<_, i64>(0),
    );
    Ok(seq.optional()?.map(|seq| seq as u64))
}

/// The stored content of one Record, for a caller that must compare a retry
/// against what its key originally wrote.
pub(crate) fn content_tx(
    tx: &Transaction<'_>,
    stream: Stream,
    id: &str,
    seq: u64,
) -> Result<String> {
    load_tx(tx, stream, id, seq).map(|record| record.content.get().to_owned())
}

fn load_tx(tx: &Transaction<'_>, stream: Stream, id: &str, seq: u64) -> Result<Record> {
    let (table, col) = (stream.table(), stream.column());
    tx.query_row(
        &format!("SELECT {col},seq,author,at,content FROM {table} WHERE {col}=?1 AND seq=?2"),
        params![id, seq as i64],
        read_record,
    )
    .with_context(|| format!("missing Record {id} e{seq}"))
}

/// Signatures are labels, not authentication: `owner`, an existing Bot, the
/// runtime when the caller permits it, or a Worker signing its own bound Task
/// while it is running.
fn validate_author(
    tx: &Transaction<'_>,
    author: &str,
    runtime: bool,
    task_id: Option<&str>,
) -> Result<()> {
    if author.is_empty() {
        bail!("author is required")
    }
    if author == OWNER_AUTHOR {
        return Ok(());
    }
    if author == RUNTIME_AUTHOR {
        if runtime {
            return Ok(());
        }
        bail!("author \"tearoom\" is reserved for runtime state events");
    }
    let bot: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM bots WHERE id=?1)",
        [author],
        |r| r.get(0),
    )?;
    if bot {
        return Ok(());
    }
    let state: Option<String> = tx
        .query_row("SELECT state FROM workers WHERE id=?1", [author], |r| {
            r.get(0)
        })
        .optional()?;
    match state {
        Some(state) if state == "running" => {
            let bound: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM workers WHERE id=?1 AND task_id=?2)",
                params![author, task_id],
                |r| r.get(0),
            )?;
            if bound {
                return Ok(());
            }
            bail!("Worker {author:?} is bound to another Task")
        }
        Some(state) => bail!("Worker {author:?} is {state} and may no longer write"),
        None => bail!("unknown author {author:?}; author must be owner or an existing Bot"),
    }
}

pub(super) fn read_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<Record> {
    let content: String = row.get(4)?;
    Ok(Record {
        scope_id: row.get(0)?,
        seq: row.get::<_, i64>(1)? as u64,
        author: row.get(2)?,
        at: row.get(3)?,
        content: RawValue::from_string(content).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, e.into())
        })?,
    })
}

impl Store {
    /// Read a stream strictly after `after`, keeping only the last `tail`
    /// Records when a tail is asked for.
    fn read_stream(
        conn: &rusqlite::Connection,
        stream: Stream,
        id: &str,
        after: u64,
        tail: Option<usize>,
    ) -> Result<Vec<Record>> {
        if tail == Some(0) {
            return Ok(Vec::new());
        }
        let (table, col) = (stream.table(), stream.column());
        let order = if tail.is_some() { "DESC" } else { "ASC" };
        let sql = format!(
            "SELECT {col},seq,author,at,content FROM {table}
             WHERE {col}=?1 AND seq>?2 ORDER BY seq {order} LIMIT ?3"
        );
        let mut records = conn
            .prepare(&sql)?
            .query_map(
                params![id, after as i64, tail.map_or(-1, |n| n as i64)],
                read_record,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if tail.is_some() {
            records.reverse();
        }
        Ok(records)
    }

    pub fn read_project(
        &self,
        project_ref: &str,
        after: u64,
        tail: Option<usize>,
    ) -> Result<Vec<Record>> {
        let conn = self.conn()?;
        let id = resolve_project_tx(&conn, project_ref)?.id;
        Self::read_stream(&conn, Stream::Project, &id, after, tail)
    }

    pub fn read_task(
        &self,
        task_ref: &str,
        after: u64,
        tail: Option<usize>,
    ) -> Result<Vec<Record>> {
        let conn = self.conn()?;
        let id = resolve_task_tx(&conn, task_ref)?.id;
        Self::read_stream(&conn, Stream::Task, &id, after, tail)
    }
}
