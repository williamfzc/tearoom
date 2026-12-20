//! Worker admission and Wake firing share a transaction here. The Store's
//! Worker lifecycle owns reports and settlement in the parent module.
use super::super::inbox::validate_worker_caller_tx;
use super::super::streams::{append_tx, used_key_tx, Stream};
use super::super::task_events::{worker_spawn_json, TaskStatusMeta};
use super::super::task_status::transition_task_tx;
use super::super::tasks::resolve_task_tx;
use super::super::worker_launch::{load_worker_tx, replayed_spawn_tx, worker_panel, WorkerSpawn};
use super::super::Store;
use crate::core::{generate_id, AppendRequest, TaskStatus, Worker, OWNER_AUTHOR, RUNTIME_AUTHOR};
use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::{params, TransactionBehavior};

impl Store {
    /// Admit one Worker. Promoting a `todo` Task, the `task_status` audit,
    /// the `worker_spawn` Record, and the `workers` row land in one
    /// transaction; a retry under the same key returns the original Worker.
    pub fn spawn_worker(&self, req: &WorkerSpawn) -> Result<Worker> {
        self.spawn_worker_with_notify(req, None)
    }

    pub fn spawn_worker_with_notify(
        &self,
        req: &WorkerSpawn,
        notify: Option<&str>,
    ) -> Result<Worker> {
        self.spawn_worker_with_meta(req, notify, None)
    }

    pub fn spawn_worker_with_meta(
        &self,
        req: &WorkerSpawn,
        notify: Option<&str>,
        wake_source: Option<(u64, u64)>,
    ) -> Result<Worker> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (tx, worker) = Self::spawn_worker_tx(tx, req, notify, wake_source)?;
        tx.commit()?;
        Ok(worker)
    }

    /// Commit a firing and its Worker together. A refused spawn leaves the
    /// firing uncommitted, so the scheduler can retry or surface the refusal.
    pub(crate) fn spawn_worker_for_wake(
        &self,
        req: &WorkerSpawn,
        notify: &str,
        wake_source: (u64, u64),
        project: &str,
        firing: AppendRequest<'_>,
    ) -> Result<Worker> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (tx, worker) = Self::spawn_worker_tx(tx, req, Some(notify), Some(wake_source))?;
        self.append_project_tx(&tx, project, firing)?;
        tx.commit()?;
        Ok(worker)
    }

    fn spawn_worker_tx<'a>(
        tx: rusqlite::Transaction<'a>,
        req: &WorkerSpawn,
        notify: Option<&str>,
        wake_source: Option<(u64, u64)>,
    ) -> Result<(rusqlite::Transaction<'a>, Worker)> {
        if req.command.first().is_none_or(|arg| arg.trim().is_empty()) {
            bail!("worker command is required");
        }
        if req.prompt.trim().is_empty() {
            bail!("worker prompt is required");
        }
        let author = req.caller_bot_id.as_deref().unwrap_or(OWNER_AUTHOR);
        let task = resolve_task_tx(&tx, &req.task)?;
        let record_author = if wake_source.is_some() {
            RUNTIME_AUTHOR
        } else {
            author
        };
        let used = used_key_tx(
            &tx,
            Stream::Task,
            &task.id,
            record_author,
            &req.idempotency_key,
        )?;
        if let Some(seq) = used {
            let worker = replayed_spawn_tx(&tx, &task.id, seq, req)?;
            return Ok((tx, worker));
        }
        if task.status.is_closed() {
            bail!("Task {:?} is closed", task.id);
        }
        validate_worker_caller_tx(
            &tx,
            req.caller_project_id.as_deref(),
            req.caller_task_id.as_deref(),
            req.caller_bot_id.as_deref(),
        )?;
        let tx = super::super::worker_policy::admit_spawn_tx(
            tx,
            &task.id,
            author,
            &req.command,
            req.caller_bot_id.is_some() || wake_source.is_some(),
            wake_source.is_some(),
        )?;
        let id = generate_id("", "w");
        if task.status == TaskStatus::Todo {
            let meta = TaskStatusMeta {
                trigger: "worker_spawn",
                wake_seq: wake_source.map(|(s, _)| s),
                wake_occurrence: wake_source.map(|(_, o)| o),
                ..Default::default()
            };
            transition_task_tx(
                &tx,
                &task,
                TaskStatus::InProgress,
                "worker spawned",
                None,
                None,
                if wake_source.is_some() {
                    RUNTIME_AUTHOR
                } else {
                    author
                },
                "",
                &meta,
            )?;
        }
        let spawn = worker_spawn_json(&id, req, notify, wake_source);
        let record = append_tx(
            &tx,
            Stream::Task,
            &task.id,
            AppendRequest {
                author: if wake_source.is_some() {
                    RUNTIME_AUTHOR
                } else {
                    author
                },
                content: &spawn,
                idempotency_key: &req.idempotency_key,
                allow_runtime_author: wake_source.is_some(),
            },
        )?
        .record;
        tx.execute(
            "INSERT INTO workers
               (id,task_id,caller_project_id,caller_task_id,caller_bot_id,command_json,cwd,panel,state,prompt_seq,created)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,'pending',?9,?10)",
            params![
                id,
                task.id,
                req.caller_project_id,
                req.caller_task_id,
                req.caller_bot_id,
                serde_json::to_string(&req.command)?,
                req.cwd,
                worker_panel(&id),
                record.seq as i64,
                Utc::now().to_rfc3339(),
            ],
        )?;
        let worker = load_worker_tx(&tx, &id)?;
        Ok((tx, worker))
    }
}
