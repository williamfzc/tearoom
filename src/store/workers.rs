//! Task-bound Worker persistence: spawn admission, reports, and the single
//! settlement transaction that freezes a result and calls back its caller.
#[path = "worker_block_states.rs"]
mod worker_block_states;
#[path = "worker_signals.rs"]
mod worker_signals;

#[path = "worker_spawn.rs"]
mod worker_spawn;

use super::streams::{append_tx, append_validated_tx, content_tx, used_key_tx, Stream};
use super::task_events::worker_done_json;
use super::worker_launch::{load_worker_tx, report_text_tx, same_report, spawn_notify_policy_tx};
use super::Store;
use crate::core::{AppendRequest, Worker, WorkerState, RUNTIME_AUTHOR};
use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::{params, TransactionBehavior};
use serde_json::json;
use worker_signals::deliver_worker_callback_tx;

pub use super::worker_launch::WorkerSpawn;
pub use worker_block_states::WorkerBlockState;

impl Store {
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
                // A replay acknowledges the original report without changing
                // the latest result or a result already frozen at settlement.
                return Ok(seq);
            }
            None => {
                let inline_launch =
                    worker.state == WorkerState::Launching && worker.uses_inline_prompt();
                if (worker.state != WorkerState::Running && !inline_launch) || worker.stop_requested
                {
                    bail!(
                        "Worker {id} is {} and may no longer report",
                        if worker.stop_requested {
                            "stopping"
                        } else {
                            worker.state.as_str()
                        }
                    );
                }
                let report =
                    json!({"type": "worker_report", "worker_id": id, "text": text}).to_string();
                append_validated_tx(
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
        } else if ending == WorkerState::Empty && worker.result_seq.is_some() {
            // A report can commit between the pump snapshot and clean exit.
            WorkerState::Done
        } else {
            ending
        };
        let diagnostic = diagnostic.filter(|_| ending != WorkerState::Done);
        let now = Utc::now().timestamp_millis();
        let text = match worker.result_seq {
            Some(seq) => report_text_tx(&tx, &worker.task_id, seq)?,
            None => String::new(),
        };
        let result_seq = worker.result_seq.filter(|_| ending == WorkerState::Done);
        let cooldown_note = if ending != WorkerState::Done {
            super::worker_policy::record_cooldown_from_text_tx(
                &tx,
                &worker.command,
                &worker.id,
                diagnostic,
            )?
            .map(|(agent, entry)| format!("quota cooldown: {agent} until {}", entry.until))
        } else {
            None
        };
        let notify_policy = spawn_notify_policy_tx(&tx, &worker)?;
        let (woke, notify_suppressed) = deliver_worker_callback_tx(
            &tx,
            &worker,
            ending,
            &text,
            notify_policy.as_deref(),
            cooldown_note.as_deref(),
        )?;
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

#[cfg(test)]
mod reliability_tests {
    use super::*;
    use crate::core::TaskStatus;

    #[test]
    fn replayed_reports_preserve_the_latest_and_frozen_result() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        store.allow_all_worker_commands_for_tests();
        let project = store.create_project("Project", &[]).unwrap();
        let task = store.create_task(&project.id, "Task", "", &[]).unwrap();
        let worker = store
            .spawn_worker(&WorkerSpawn {
                task: task.id,
                command: vec!["mock".into()],
                cwd: dir.path().display().to_string(),
                prompt: "Check".into(),
                ..Default::default()
            })
            .unwrap();
        assert!(store.claim_worker_launch(&worker.id).unwrap());
        store
            .set_worker_running(&worker.id, Some("t1"), Some(0), 1)
            .unwrap();
        let first = store.report_worker(&worker.id, "First", "first").unwrap();
        let last = store.report_worker(&worker.id, "Last", "last").unwrap();
        assert_eq!(
            store.report_worker(&worker.id, "First", "first").unwrap(),
            first
        );
        assert_eq!(
            store.get_worker(&worker.id).unwrap().unwrap().result_seq,
            Some(last)
        );
        store.stop_worker(&worker.id, "Stop").unwrap();
        store
            .settle_worker(&worker.id, WorkerState::Canceled, None, None, None)
            .unwrap();
        assert_eq!(
            store.report_worker(&worker.id, "First", "first").unwrap(),
            first
        );
        assert_eq!(
            store.get_worker(&worker.id).unwrap().unwrap().result_seq,
            None
        );
    }

    #[test]
    fn wake_worker_and_firing_commit_together() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        store.allow_all_worker_commands_for_tests();
        let project = store.create_project("Project", &[]).unwrap();
        let task = store.create_task(&project.id, "Task", "", &[]).unwrap();
        let spawn = WorkerSpawn {
            task: task.id.clone(),
            command: vec!["mock".into()],
            cwd: dir.path().display().to_string(),
            prompt: "Check".into(),
            idempotency_key: "wake-worker:1".into(),
            ..Default::default()
        };
        let firing = r#"{"type":"wake_event","source_seq":1,"wake_event":{"occurrence":1}}"#;
        let request = |author| AppendRequest {
            author,
            content: firing,
            idempotency_key: "firing:1",
            allow_runtime_author: true,
        };
        assert!(store
            .spawn_worker_for_wake(&spawn, "always", (1, 1), &project.id, request("unknown"))
            .is_err());
        assert!(store.list_workers(Some(&task.id)).unwrap().is_empty());
        assert_eq!(
            store.get_task(&task.id).unwrap().unwrap().status,
            TaskStatus::Todo
        );
        assert!(store.read_project(&project.id, 0, None).unwrap().is_empty());
        let worker = store
            .spawn_worker_for_wake(
                &spawn,
                "always",
                (1, 1),
                &project.id,
                request(RUNTIME_AUTHOR),
            )
            .unwrap();
        let replay = store
            .spawn_worker_for_wake(
                &spawn,
                "always",
                (1, 1),
                &project.id,
                request(RUNTIME_AUTHOR),
            )
            .unwrap();
        assert_eq!(worker.id, replay.id);
        assert_eq!(store.list_workers(Some(&task.id)).unwrap().len(), 1);
        assert_eq!(store.read_project(&project.id, 0, None).unwrap().len(), 1);
    }
}
