//! Task-bound Worker persistence: spawn admission, reports, and the single
//! settlement transaction that freezes a result and calls back its caller.
use super::inbox::{enqueue_tx, Source};
use super::projects::resolve_project_tx;
use super::streams::{append_tx, content_tx, used_key_tx, Stream};
use super::task_status::transition_task_tx;
use super::tasks::resolve_task_tx;
use super::worker_launch::{
    load_worker_tx, read_worker, replayed_spawn_tx, report_text_tx, same_report, worker_panel,
    WORKER_COLUMNS,
};
use super::Store;
use crate::core::{
    generate_id, AppendRequest, TaskStatus, Worker, WorkerState, OWNER_AUTHOR, RUNTIME_AUTHOR,
};
use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde_json::json;

/// What `worker spawn` asks the Store for.
#[derive(Clone, Debug)]
pub struct WorkerSpawn {
    pub task: String,
    pub command: Vec<String>,
    pub cwd: String,
    pub prompt: String,
    /// The `(Project, Bot)` session that spawned the Worker; both `None` for
    /// the owner.
    pub caller_project_id: Option<String>,
    pub caller_bot_id: Option<String>,
    pub idempotency_key: String,
}

impl Store {
    /// Admit one Worker. Promoting a `todo` Task, the `task_status` audit,
    /// the `worker_spawn` Record, and the `workers` row land in one
    /// transaction; a retry under the same key returns the original Worker.
    pub fn spawn_worker(&self, req: &WorkerSpawn) -> Result<Worker> {
        if req.command.first().is_none_or(|arg| arg.trim().is_empty()) {
            bail!("worker command is required");
        }
        if req.prompt.trim().is_empty() {
            bail!("worker prompt is required");
        }
        if req.caller_project_id.is_some() != req.caller_bot_id.is_some() {
            bail!("a caller names both a Project and a Bot, or neither");
        }
        let author = req.caller_bot_id.as_deref().unwrap_or(OWNER_AUTHOR);
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = resolve_task_tx(&tx, &req.task)?;
        let used = used_key_tx(&tx, Stream::Task, &task.id, author, &req.idempotency_key)?;
        if let Some(seq) = used {
            let worker = replayed_spawn_tx(&tx, &task.id, seq, req)?;
            tx.commit()?;
            return Ok(worker);
        }
        if task.status.is_closed() {
            bail!("Task {:?} is closed", task.id);
        }
        if let Some(project) = &req.caller_project_id {
            let project = resolve_project_tx(&tx, project)?;
            let caller = req.caller_bot_id.as_deref();
            if !project
                .bots
                .iter()
                .any(|member| Some(member.as_str()) == caller)
            {
                bail!("caller Bot is not on the Project");
            }
        }
        let id = generate_id("", "w");
        if task.status == TaskStatus::Todo {
            transition_task_tx(
                &tx,
                &task,
                TaskStatus::InProgress,
                "worker spawned",
                None,
                None,
                RUNTIME_AUTHOR,
                "",
            )?;
        }
        let spawn = json!({
            "type": "worker_spawn",
            "worker_id": id,
            "command": req.command,
            "cwd": req.cwd,
            "prompt": req.prompt,
        })
        .to_string();
        let record = append_tx(
            &tx,
            Stream::Task,
            &task.id,
            AppendRequest {
                author,
                content: &spawn,
                idempotency_key: &req.idempotency_key,
                allow_runtime_author: false,
            },
        )?
        .record;
        tx.execute(
            "INSERT INTO workers
               (id,task_id,caller_project_id,caller_bot_id,command_json,cwd,panel,state,prompt_seq,created)
             VALUES(?1,?2,?3,?4,?5,?6,?7,'pending',?8,?9)",
            params![
                id,
                task.id,
                req.caller_project_id,
                req.caller_bot_id,
                serde_json::to_string(&req.command)?,
                req.cwd,
                worker_panel(&id),
                record.seq as i64,
                Utc::now().to_rfc3339(),
            ],
        )?;
        super::task_assignees::assign_bot_tx(&tx, &task.id, req.caller_bot_id.as_deref())?;
        let worker = load_worker_tx(&tx, &id)?;
        tx.commit()?;
        Ok(worker)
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

    /// Record the Worker's explicit result on its bound Task. A Worker may
    /// report more than once while running — settlement freezes the last —
    /// and a retry under the same key lands the same Record.
    pub fn report_worker(&self, id: &str, text: &str, idempotency_key: &str) -> Result<u64> {
        if text.trim().is_empty() {
            bail!("worker report text is required");
        }
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let worker = load_worker_tx(&tx, id)?;
        let seq = match used_key_tx(&tx, Stream::Task, &worker.task_id, id, idempotency_key)? {
            Some(seq) => {
                let first = content_tx(&tx, Stream::Task, &worker.task_id, seq)?;
                if !same_report(&first, text) {
                    bail!("idempotency conflict for key {idempotency_key:?}");
                }
                seq
            }
            None => {
                if worker.state != WorkerState::Running {
                    bail!(
                        "Worker {id} is {} and may no longer report",
                        worker.state.as_str()
                    );
                }
                let report =
                    json!({"type": "worker_report", "worker_id": id, "text": text}).to_string();
                append_tx(
                    &tx,
                    Stream::Task,
                    &worker.task_id,
                    AppendRequest {
                        author: id,
                        content: &report,
                        idempotency_key,
                        allow_runtime_author: false,
                    },
                )?
                .record
                .seq
            }
        };
        tx.execute(
            "UPDATE workers SET result_seq=?1 WHERE id=?2",
            params![seq, id],
        )?;
        tx.commit()?;
        Ok(seq)
    }

    /// Persist stop intent; the service settles the Worker as `canceled` and
    /// reclaims its terminal on its next tick.
    pub fn stop_worker(&self, id: &str, reason: &str) -> Result<()> {
        let stopped = self.conn()?.execute(
            "UPDATE workers SET stop_requested=1,
                error=CASE WHEN ?1='' THEN error ELSE ?1 END
             WHERE id=?2 AND state IN ('pending','launching','running','unconfirmed')",
            params![reason, id],
        )?;
        if stopped == 0 {
            bail!("Worker {id} is already settled");
        }
        Ok(())
    }

    /// Settle a Worker exactly once: the `worker_done` Record, the new state,
    /// and the callback into the caller's inbox commit together. An explicit
    /// stop always wins, and only a `done` Worker keeps a `result_seq`.
    pub fn settle_worker(
        &self,
        id: &str,
        ending: WorkerState,
        exit_code: Option<i32>,
        signal: Option<i32>,
        diagnostic: Option<&str>,
    ) -> Result<Worker> {
        if ending.active() {
            bail!("{} is not a settled Worker state", ending.as_str());
        }
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let worker = load_worker_tx(&tx, id)?;
        if !worker.state.active() {
            return Ok(worker);
        }
        let ending = if worker.stop_requested {
            WorkerState::Canceled
        } else {
            ending
        };
        let now = Utc::now().timestamp_millis();
        let text = match worker.result_seq {
            Some(seq) => report_text_tx(&tx, &worker.task_id, seq)?,
            None => String::new(),
        };
        let result_seq = worker.result_seq.filter(|_| ending == WorkerState::Done);
        let done = json!({
            "type": "worker_done",
            "worker_id": id,
            "ending": ending.as_str(),
            "result_seq": result_seq,
            "exit_code": exit_code,
            "duration_ms": worker.started_ms.map(|started| now.saturating_sub(started)),
            "text": text,
        })
        .to_string();
        append_tx(
            &tx,
            Stream::Task,
            &worker.task_id,
            AppendRequest {
                author: RUNTIME_AUTHOR,
                content: &done,
                idempotency_key: &format!("worker:{id}"),
                allow_runtime_author: true,
            },
        )?;
        tx.execute(
            "UPDATE workers SET state=?1,finished_ms=?2,exit_code=?3,signal=?4,diagnostic_tail=?5,
                result_seq=?6 WHERE id=?7",
            params![
                ending.as_str(),
                now,
                exit_code,
                signal,
                diagnostic,
                result_seq,
                id
            ],
        )?;
        if let (Some(project), Some(bot)) = (&worker.caller_project_id, &worker.caller_bot_id) {
            let member: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM project_bots WHERE project_id=?1 AND bot_id=?2)",
                params![project, bot],
                |r| r.get(0),
            )?;
            if member {
                let summary = if text.is_empty() {
                    ending.as_str()
                } else {
                    text.as_str()
                };
                enqueue_tx(&tx, project, bot, Source::Worker(id), summary)?;
            }
        }
        let worker = load_worker_tx(&tx, id)?;
        tx.commit()?;
        Ok(worker)
    }
}
