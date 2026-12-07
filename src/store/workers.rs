//! Task-bound Worker persistence: spawn admission, reports, and the single
//! settlement transaction that freezes a result and calls back its caller.
use super::inbox::{enqueue_tx, Source};
use super::projects::resolve_project_tx;
use super::streams::{append_tx, content_tx, used_key_tx, Stream};
use super::task_events::{worker_done_json, worker_spawn_json, TaskStatusMeta};
use super::task_status::transition_task_tx;
use super::tasks::resolve_task_tx;
use super::worker_launch::{
    load_worker_tx, replayed_spawn_tx, report_text_tx, same_report, spawn_notify_policy_tx,
    worker_panel,
};
use super::Store;
use crate::core::{
    generate_id, AppendRequest, TaskStatus, Worker, WorkerState, OWNER_AUTHOR, RUNTIME_AUTHOR,
};
use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::{params, TransactionBehavior};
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

    /// Settle a Worker once, committing `worker_done` and any caller callback.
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
        let notify_policy = spawn_notify_policy_tx(&tx, &worker)?;
        let policy_allows = match notify_policy.as_deref() {
            Some("never") => false,
            Some("on_failure") => ending != WorkerState::Done,
            _ => true,
        };
        let mut woke = Vec::new();
        let mut notify_suppressed = None;
        if let (Some(project), Some(bot)) = (&worker.caller_project_id, &worker.caller_bot_id) {
            let member: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM project_bots WHERE project_id=?1 AND bot_id=?2)",
                params![project, bot],
                |r| r.get(0),
            )?;
            if member && policy_allows {
                let summary = if text.is_empty() {
                    ending.as_str()
                } else {
                    text.as_str()
                };
                enqueue_tx(&tx, project, bot, Source::Worker(id), summary)?;
                woke.push(bot.clone());
            } else if member && !policy_allows {
                notify_suppressed = notify_policy.as_deref();
            }
        }
        let done = worker_done_json(
            &worker,
            ending,
            exit_code,
            signal,
            result_seq,
            worker.started_ms.map(|started| now.saturating_sub(started)),
            &text,
            diagnostic,
            &woke,
            notify_policy.as_deref(),
            notify_suppressed,
        );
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
        let worker = load_worker_tx(&tx, id)?;
        tx.commit()?;
        Ok(worker)
    }
}
