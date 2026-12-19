//! Read-side grace-window context for active Bot-managed Workers whose live
//! terminals report `blocked` or `error`. Queries caller Bot existence,
//! `notify` policy on `worker_spawn`, latest `worker_blocked`, and latest
//! non-owner `worker_input` in one place so Needs-you callers share one source.
use super::Store;
use crate::core::{Worker, OWNER_AUTHOR, RUNTIME_AUTHOR};
use anyhow::Result;
use chrono::DateTime;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use std::collections::BTreeMap;

/// Durable grace-window context for one active Bot-managed Worker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkerBlockState {
    /// True when the caller Bot still exists and `notify` is not `"never"`.
    pub bot_handling: bool,
    pub latest_blocked_seq: Option<u64>,
    pub latest_blocked_ms: Option<i64>,
    pub latest_bot_input_seq: Option<u64>,
    pub latest_bot_input_ms: Option<i64>,
}

impl Store {
    /// Load block-escalation context for every active Bot-managed Worker in
    /// `workers`. Owner-spawned and settled Workers are omitted.
    pub fn worker_block_states(
        &self,
        workers: &[Worker],
    ) -> Result<BTreeMap<String, WorkerBlockState>> {
        let targets: Vec<&Worker> = workers
            .iter()
            .filter(|w| w.state.active() && w.caller_bot_id.is_some())
            .collect();
        let mut out = BTreeMap::new();
        if targets.is_empty() {
            return Ok(out);
        }
        let conn = self.conn()?;
        for worker in targets {
            let bot_id = worker.caller_bot_id.as_deref().unwrap_or_default();
            let bot_exists: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM bots WHERE id=?1)",
                [bot_id],
                |r| r.get(0),
            )?;
            let notify_policy: Option<String> = conn
                .query_row(
                    "SELECT content FROM task_records WHERE task_id=?1 AND seq=?2",
                    params![worker.task_id, worker.prompt_seq as i64],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
                .and_then(|c| {
                    serde_json::from_str::<Value>(&c)
                        .ok()
                        .and_then(|v| v["notify"].as_str().map(str::to_owned))
                });
            let bot_handling = bot_exists && notify_policy.as_deref() != Some("never");
            let (latest_blocked_seq, latest_blocked_ms) =
                latest_worker_event(&conn, &worker.task_id, &worker.id, "worker_blocked", false)?;
            let (latest_bot_input_seq, latest_bot_input_ms) =
                latest_worker_event(&conn, &worker.task_id, &worker.id, "worker_input", true)?;
            out.insert(
                worker.id.clone(),
                WorkerBlockState {
                    bot_handling,
                    latest_blocked_seq,
                    latest_blocked_ms,
                    latest_bot_input_seq,
                    latest_bot_input_ms,
                },
            );
        }
        Ok(out)
    }
}

fn latest_worker_event(
    conn: &Connection,
    task_id: &str,
    worker_id: &str,
    kind: &str,
    bot_only: bool,
) -> Result<(Option<u64>, Option<i64>)> {
    let row: Option<(i64, String)> = conn
        .query_row(
            "SELECT seq, at FROM task_records
             WHERE task_id=?1
               AND json_extract(content, '$.type')=?2
               AND json_extract(content, '$.worker_id')=?3
               AND (?4 = 0 OR author NOT IN (?5, ?6))
             ORDER BY seq DESC LIMIT 1",
            params![
                task_id,
                kind,
                worker_id,
                i32::from(bot_only),
                OWNER_AUTHOR,
                RUNTIME_AUTHOR
            ],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(match row {
        Some((seq, at)) => (
            Some(seq as u64),
            DateTime::parse_from_rfc3339(&at)
                .ok()
                .map(|dt| dt.timestamp_millis()),
        ),
        None => (None, None),
    })
}
