//! Worker queue admission and the terminal launch CAS operations. Every move
//! a service tick makes on a Worker's launch is a compare-and-set on its row,
//! so a tick that crashed and restarted can never launch or prompt twice.
use super::streams::{content_tx, Stream};
use super::task_events::{append_worker_started_tx, append_worker_stop_requested_tx};
use super::Store;
use crate::core::{Worker, WorkerState, OWNER_AUTHOR};
use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::{json, Value};

/// At most this many Workers hold a terminal at once, per Task and per
/// workspace; the rest wait in `pending`, first in line first served.
const TASK_SLOTS: i64 = 8;
const WORKSPACE_SLOTS: i64 = 16;

/// What `worker spawn` asks the Store for.
#[derive(Clone, Debug, Default)]
pub struct WorkerSpawn {
    pub task: String,
    pub command: Vec<String>,
    pub cwd: String,
    pub prompt: String,
    /// The `(Project, Bot)` or `(Task, Bot)` session that spawned the Worker;
    /// all `None` for the owner.
    pub caller_project_id: Option<String>,
    pub caller_task_id: Option<String>,
    pub caller_bot_id: Option<String>,
    pub idempotency_key: String,
}

/// The `workers` columns, in the order `read_worker` reads them.
pub(super) const WORKER_COLUMNS: &str = "id,task_id,caller_project_id,caller_task_id,caller_bot_id,command_json,cwd,panel,hc_address,baseline_turn,state,stop_requested,prompt_seq,result_seq,diagnostic_tail,exit_code,signal,error,created,started_ms,finished_ms,cleaned_up";

/// The deterministic terminal name of a Worker, by which a launch whose reply
/// was lost is adopted after a restart.
pub(super) fn worker_panel(id: &str) -> String {
    format!("tr-w-{}", id.trim_start_matches("w-"))
}

impl Store {
    /// Move a `pending` Worker to `launching` if a slot is free, the Task is
    /// open, and nobody asked it to stop. Returns whether this call won the
    /// claim; the launch intent is durable before any hc side effect.
    pub fn claim_worker_launch(&self, id: &str) -> Result<bool> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let open: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM workers w JOIN tasks t ON t.id=w.task_id
                           WHERE w.id=?1 AND w.state='pending' AND w.stop_requested=0
                             AND t.status NOT IN ('delivered','canceled'))",
            [id],
            |r| r.get(0),
        )?;
        if !open || !slot_free(&tx, id)? {
            return Ok(false);
        }
        let claimed = tx.execute(
            "UPDATE workers SET state='launching',started_ms=?1
             WHERE id=?2 AND state='pending' AND stop_requested=0",
            params![Utc::now().timestamp_millis(), id],
        )? == 1;
        tx.commit()?;
        Ok(claimed)
    }

    /// Record the exact terminal a launch created, or found again by name.
    pub fn bind_worker_launch(&self, id: &str, address: &str, baseline: Option<u64>) -> Result<()> {
        let bound = self.conn()?.execute(
            "UPDATE workers SET hc_address=?1,baseline_turn=?2 WHERE id=?3 AND state='launching'",
            params![address, baseline.map(|turn| turn as i64), id],
        )?;
        if bound == 0 {
            bail!("Worker {id} launch is no longer claimable");
        }
        Ok(())
    }

    /// Commit the terminal and the submit intent before the PTY is written,
    /// recording an idempotent `worker_started` event on the bound Task.
    pub fn set_worker_running(
        &self,
        id: &str,
        address: Option<&str>,
        baseline: Option<u64>,
        started_ms: i64,
    ) -> Result<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let running = tx.execute(
            "UPDATE workers SET state='running',hc_address=COALESCE(?1,hc_address),
                baseline_turn=COALESCE(?2,baseline_turn),started_ms=?3
             WHERE id=?4 AND state='launching' AND stop_requested=0",
            params![address, baseline.map(|turn| turn as i64), started_ms, id],
        )?;
        if running == 0 {
            bail!("Worker {id} is not awaiting a prompt");
        }
        let worker = load_worker_tx(&tx, id)?;
        append_worker_started_tx(&tx, &worker, started_ms)?;
        tx.commit()?;
        Ok(())
    }

    /// Give the prompt back to the launch phase: hc refused the send as not
    /// ready, so nothing was typed and a later tick may try again.
    pub fn defer_worker_prompt(&self, id: &str, address: &str) -> Result<()> {
        let deferred = self.conn()?.execute(
            "UPDATE workers SET state='launching',baseline_turn=NULL
             WHERE id=?1 AND state='running' AND hc_address=?2
               AND result_seq IS NULL AND stop_requested=0",
            params![id, address],
        )?;
        if deferred == 0 {
            bail!("Worker {id} prompt cannot be deferred");
        }
        Ok(())
    }

    /// Note why a submit's outcome is uncertain; the Worker stays `running`
    /// and is never prompted again.
    pub fn set_worker_error(&self, id: &str, error: &str) -> Result<()> {
        self.conn()?.execute(
            "UPDATE workers SET error=?1 WHERE id=?2 AND state IN ('launching','running')",
            params![error, id],
        )?;
        Ok(())
    }

    /// hc was unreachable before the launch request left: back to the queue.
    pub fn retry_worker_launch(&self, id: &str) -> Result<()> {
        self.conn()?.execute(
            "UPDATE workers SET state='pending' WHERE id=?1 AND state='launching'",
            [id],
        )?;
        Ok(())
    }

    /// hc confirmed the terminal is gone.
    pub fn mark_worker_cleaned(&self, id: &str) -> Result<()> {
        self.conn()?
            .execute("UPDATE workers SET cleaned_up=1 WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn get_worker(&self, id: &str) -> Result<Option<Worker>> {
        let found = self.conn()?.query_row(
            &format!("SELECT {WORKER_COLUMNS} FROM workers WHERE id=?1"),
            [id],
            read_worker,
        );
        Ok(found.optional()?)
    }

    pub fn list_workers(&self, task: Option<&str>) -> Result<Vec<Worker>> {
        let conn = self.conn()?;
        let mut statement = conn.prepare(&format!(
            "SELECT {WORKER_COLUMNS} FROM workers
             WHERE (?1 IS NULL OR task_id=?1) ORDER BY created,id"
        ))?;
        let workers = statement
            .query_map(params![task], read_worker)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(statement);
        Ok(workers)
    }

    /// Persist stop intent and record `worker_stop_requested` on the Task.
    pub fn stop_worker(&self, id: &str, reason: &str) -> Result<()> {
        self.stop_worker_as(id, reason, OWNER_AUTHOR)
    }

    pub fn stop_worker_as(&self, id: &str, reason: &str, author: &str) -> Result<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Stop is an intent flag: a repeated Stop (double-click, CLI retry, or
        // the Task-close path that already set the flag) must not append a
        // second worker_stop_requested Record.
        if load_worker_tx(&tx, id)?.stop_requested {
            return Ok(());
        }
        let stopped = tx.execute(
            "UPDATE workers SET stop_requested=1,
                error=CASE WHEN ?1='' THEN error ELSE ?1 END
             WHERE id=?2 AND state IN ('pending','launching','running','unconfirmed')",
            params![reason, id],
        )?;
        if stopped == 0 {
            bail!("Worker {id} is already settled");
        }
        let worker = load_worker_tx(&tx, id)?;
        append_worker_stop_requested_tx(&tx, &worker, author, reason)?;
        tx.commit()?;
        Ok(())
    }
}

fn slot_free(tx: &rusqlite::Transaction<'_>, id: &str) -> Result<bool> {
    let busy: (i64, i64) = tx.query_row(
        "SELECT (SELECT COUNT(*) FROM workers WHERE task_id=(SELECT task_id FROM workers WHERE id=?1)
                  AND state IN ('launching','running')),
               (SELECT COUNT(*) FROM workers WHERE state IN ('launching','running'))",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(busy.0 < TASK_SLOTS && busy.1 < WORKSPACE_SLOTS)
}

pub(super) fn load_worker_tx(conn: &rusqlite::Connection, id: &str) -> Result<Worker> {
    conn.query_row(
        &format!("SELECT {WORKER_COLUMNS} FROM workers WHERE id=?1"),
        [id],
        read_worker,
    )
    .optional()?
    .ok_or_else(|| anyhow::anyhow!("unknown Worker {id:?}"))
}

pub(super) fn read_worker(row: &rusqlite::Row<'_>) -> rusqlite::Result<Worker> {
    let state = WorkerState::parse(&row.get::<_, String>(10)?).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(10, rusqlite::types::Type::Text, e.into())
    })?;
    let command = serde_json::from_str(&row.get::<_, String>(5)?).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(Worker {
        id: row.get(0)?,
        task_id: row.get(1)?,
        caller_project_id: row.get(2)?,
        caller_task_id: row.get(3)?,
        caller_bot_id: row.get(4)?,
        command,
        cwd: row.get(6)?,
        panel: row.get(7)?,
        hc_address: row.get(8)?,
        baseline_turn: row.get::<_, Option<i64>>(9)?.map(|turn| turn as u64),
        state,
        stop_requested: row.get::<_, i64>(11)? != 0,
        prompt_seq: row.get::<_, i64>(12)? as u64,
        result_seq: row.get::<_, Option<i64>>(13)?.map(|seq| seq as u64),
        diagnostic_tail: row.get(14)?,
        exit_code: row.get(15)?,
        signal: row.get(16)?,
        error: row.get(17)?,
        created: row.get(18)?,
        started_ms: row.get(19)?,
        finished_ms: row.get(20)?,
        cleaned_up: row.get::<_, i64>(21)? != 0,
    })
}

/// A retry under a key that already spawned: the same spawn returns its
/// original Worker; anything else under that key is a conflict.
pub(super) fn replayed_spawn_tx(
    tx: &Transaction<'_>,
    task_id: &str,
    seq: u64,
    req: &WorkerSpawn,
) -> Result<Worker> {
    let first = content_tx(tx, Stream::Task, task_id, seq)?;
    let value: Value = serde_json::from_str(&first)?;
    let same = value["type"] == "worker_spawn"
        && value["prompt"] == req.prompt.as_str()
        && value["cwd"] == req.cwd.as_str()
        && value["command"] == json!(req.command);
    let Some(id) = value["worker_id"].as_str().filter(|_| same) else {
        bail!("idempotency conflict for key {:?}", req.idempotency_key);
    };
    load_worker_tx(tx, id)
}

pub(super) fn same_report(content: &str, text: &str) -> bool {
    serde_json::from_str::<Value>(content)
        .is_ok_and(|value| value["type"] == "worker_report" && value["text"] == text)
}

/// The text of the report Record at `seq`, for the callback's summary.
pub(super) fn report_text_tx(tx: &Transaction<'_>, task_id: &str, seq: u64) -> Result<String> {
    let content = content_tx(tx, Stream::Task, task_id, seq)?;
    let value: Value = serde_json::from_str(&content)?;
    Ok(value["text"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_default())
}

/// The optional `notify` policy recorded on a Worker's `worker_spawn` Record.
pub(super) fn spawn_notify_policy_tx(
    tx: &Transaction<'_>,
    worker: &Worker,
) -> Result<Option<String>> {
    let content = content_tx(tx, Stream::Task, &worker.task_id, worker.prompt_seq)?;
    Ok(serde_json::from_str::<Value>(&content)
        .ok()
        .and_then(|v| v["notify"].as_str().map(str::to_owned)))
}
