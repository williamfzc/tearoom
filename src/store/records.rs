//! Atomic Record appends (known-author + idempotency) and pure caller-bounded reads.
use super::rooms::resolve_room_tx;
use super::Store;
use crate::core::{compact_json, fingerprint, AppendRequest, Record, OWNER_AUTHOR, RUNTIME_AUTHOR};
use anyhow::{bail, Context, Result};
use chrono::Utc;
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde_json::value::RawValue;

impl Store {
    pub fn append(&self, room_ref: &str, req: AppendRequest<'_>) -> Result<Record> {
        let compact = compact_json(req.content)?;
        let fp = fingerprint(req.author, &compact);
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let room = resolve_room_tx(&tx, room_ref)?;
        validate_author(&tx, req.author, req.allow_runtime_author)?;

        if !req.idempotency_key.is_empty() {
            if let Some((existing_fp, existing_seq)) = tx
                .query_row(
                    "SELECT fingerprint, seq FROM idempotency WHERE room_id = ?1 AND author = ?2 AND key = ?3",
                    params![room.id, req.author, req.idempotency_key],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
                )
                .optional()?
            {
                if existing_fp != fp {
                    bail!(
                        "idempotency conflict for key {:?} in room {:?}",
                        req.idempotency_key,
                        room.id
                    );
                }
                return load_record(&tx, &room.id, existing_seq as u64);
            }
        }

        let seq: u64 = tx.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM records WHERE room_id = ?1",
            params![room.id],
            |r| r.get::<_, i64>(0).map(|n| n as u64),
        )?;
        let at = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO records (room_id, seq, author, at, content) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![room.id, seq as i64, req.author, at, compact],
        )?;
        if !req.idempotency_key.is_empty() {
            tx.execute(
                "INSERT INTO idempotency (room_id, author, key, fingerprint, seq) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![room.id, req.author, req.idempotency_key, fp, seq as i64],
            )?;
        }
        tx.commit()?;
        Ok(Record {
            room: room.id,
            seq,
            author: req.author.to_owned(),
            at,
            content: RawValue::from_string(compact)?,
        })
    }

    pub fn read(&self, room_ref: &str, after: u64, tail: Option<usize>) -> Result<Vec<Record>> {
        let conn = self.conn()?;
        let room = resolve_room_tx(&conn, room_ref)?;
        if tail == Some(0) {
            return Ok(Vec::new());
        }
        let mut stmt = conn.prepare(
            "SELECT room_id, seq, author, at, content FROM records WHERE room_id = ?1 AND seq > ?2 ORDER BY seq ASC",
        )?;
        let mut records = stmt
            .query_map(params![room.id, after as i64], read_record_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if let Some(limit) = tail {
            if records.len() > limit {
                records.drain(0..(records.len() - limit));
            }
        }
        Ok(records)
    }

    pub fn record_count(&self, room_id: &str) -> Result<u64> {
        let conn = self.conn()?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM records WHERE room_id = ?1",
            params![room_id],
            |r| r.get(0),
        )?;
        Ok(count as u64)
    }

    pub fn read_all_records(&self) -> Result<std::collections::BTreeMap<String, Vec<Record>>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT room_id, seq, author, at, content FROM records ORDER BY room_id ASC, seq ASC",
        )?;
        let rows = stmt.query_map([], read_record_row)?;
        let mut by_room: std::collections::BTreeMap<String, Vec<Record>> =
            std::collections::BTreeMap::new();
        for rec in rows {
            let rec = rec?;
            by_room.entry(rec.room.clone()).or_default().push(rec);
        }
        Ok(by_room)
    }
}

fn validate_author(
    conn: &rusqlite::Connection,
    author: &str,
    allow_runtime_author: bool,
) -> Result<()> {
    if author.trim().is_empty() {
        bail!("author is required (use owner or a known Bot id)");
    }
    if author == OWNER_AUTHOR {
        return Ok(());
    }
    if author == RUNTIME_AUTHOR {
        if allow_runtime_author {
            return Ok(());
        }
        bail!("author \"tearoom\" is reserved for runtime state events");
    }
    let exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM bots WHERE id = ?1",
        params![author],
        |r| r.get(0),
    )?;
    if exists == 0 {
        bail!("unknown author {author:?}; author must be owner or an existing Bot");
    }
    Ok(())
}

fn load_record(conn: &rusqlite::Connection, room_id: &str, seq: u64) -> Result<Record> {
    conn.query_row(
        "SELECT room_id, seq, author, at, content FROM records WHERE room_id = ?1 AND seq = ?2",
        params![room_id, seq as i64],
        read_record_row,
    )
    .with_context(|| format!("missing record {room_id}#{seq}"))
}

fn read_record_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Record> {
    let room: String = row.get(0)?;
    let seq: i64 = row.get(1)?;
    let author: String = row.get(2)?;
    let at: String = row.get(3)?;
    let content_str: String = row.get(4)?;
    let content = RawValue::from_string(content_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(Record {
        room,
        seq: seq as u64,
        author,
        at,
        content,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_known_authors_and_idempotency() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("builder", &["pi".into()]).unwrap();
        let room = store
            .create_room("Task", None, std::slice::from_ref(&bot.id), None, &[])
            .unwrap();

        assert!(store
            .append(
                &room.id,
                AppendRequest {
                    author: "",
                    content: "\"x\"",
                    idempotency_key: "",
                    allow_runtime_author: false
                }
            )
            .is_err());
        assert!(store
            .append(
                &room.id,
                AppendRequest {
                    author: "stranger",
                    content: "\"x\"",
                    idempotency_key: "",
                    allow_runtime_author: false
                }
            )
            .is_err());
        assert!(store
            .append(
                &room.id,
                AppendRequest {
                    author: "tearoom",
                    content: "\"x\"",
                    idempotency_key: "",
                    allow_runtime_author: false
                }
            )
            .is_err());

        let r1 = store
            .append(
                &room.id,
                AppendRequest {
                    author: &bot.id,
                    content: "{\"text\":\"hi\"}",
                    idempotency_key: "k1",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        let r1_dup = store
            .append(
                &room.id,
                AppendRequest {
                    author: &bot.id,
                    content: "{ \"text\": \"hi\" }",
                    idempotency_key: "k1",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        assert_eq!(r1.seq, 1);
        assert_eq!(r1_dup.seq, 1);
        assert!(store
            .append(
                &room.id,
                AppendRequest {
                    author: &bot.id,
                    content: "{\"text\":\"diff\"}",
                    idempotency_key: "k1",
                    allow_runtime_author: false
                }
            )
            .is_err());
    }
}
