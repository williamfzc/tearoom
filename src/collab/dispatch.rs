//! Advances Worker execution and hosts the Project Wake scheduler.
//!
//! Durable state is claimed in SQLite before any hc side effect. Wake policy
//! remains in the sibling scheduler modules; this boundary owns execution.
#[cfg(test)]
#[path = "dispatch/mock_runtime.rs"]
mod mock_runtime;
#[cfg(test)]
#[path = "dispatch/mock_wake.rs"]
mod mock_wake;
#[path = "dispatch/wake_hc.rs"]
mod wake_hc;
#[path = "dispatch/wake_launch.rs"]
mod wake_launch;
#[path = "dispatch/wake_reconcile.rs"]
mod wake_reconcile;
#[path = "dispatch/wake_run.rs"]
mod wake_run;
#[path = "dispatch/wake_runtime.rs"]
mod wake_runtime;
#[path = "dispatch/wake_settle.rs"]
mod wake_settle;
#[path = "dispatch/wake_sweep.rs"]
mod wake_sweep;
#[path = "dispatch/wake_sync.rs"]
mod wake_sync;
#[path = "dispatch/wake_view.rs"]
mod wake_view;
#[path = "dispatch/wakes.rs"]
mod wakes;
pub use wake_view::open_wake_entries;

use super::worker_pump::WorkerPump;
use super::worker_runtime::{
    PromptResult, WorkerFacts, WorkerLaunch, WorkerLaunchFailure, WorkerRuntime,
};
use crate::core::{Worker, WorkerState};
use crate::store::Store;
use anyhow::{Context, Result};
use serde_json::Value;

pub use wake_runtime::WakeRunRow;
pub use wake_sync::WakeScheduler;

const START_TIMEOUT_MS: i64 = 120_000;

pub struct Dispatcher<R> {
    pub store: Store,
    pub runtime: R,
}

impl<R: WorkerRuntime> Dispatcher<R> {
    pub fn pump(&self, events: &mut WorkerPump) -> Result<()> {
        let workers = self.store.list_workers(None)?;
        if workers.iter().all(|w| w.cleaned_up && !w.state.active()) {
            return Ok(());
        }
        let label = super::workspace_label(self.store.root())?;
        events.start(&self.runtime, &label)?;
        events.drain();
        let mut first_error = None;
        for worker in workers {
            if let Err(error) = self.advance(&worker, events, &label) {
                first_error.get_or_insert(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    fn advance(&self, worker: &Worker, events: &mut WorkerPump, label: &str) -> Result<()> {
        if worker.stop_requested {
            let worker =
                self.store
                    .settle_worker(&worker.id, WorkerState::Canceled, None, None, None)?;
            return self.teardown(&worker);
        }
        match worker.state {
            WorkerState::Pending => {
                if self.store.claim_worker_launch(&worker.id)? {
                    self.launch(worker, label)?;
                }
                Ok(())
            }
            WorkerState::Launching => self.advance_launch(worker, events),
            WorkerState::Running => self.advance_running(worker, events),
            WorkerState::Unconfirmed => Ok(()),
            _ => self.teardown(worker),
        }
    }

    fn launch(&self, worker: &Worker, label: &str) -> Result<()> {
        let inline_prompt = uses_prompt_placeholder(&worker.command);
        let command = if inline_prompt {
            let prompt = worker_prompt(&self.store, worker)?;
            substitute_prompt(&worker.command, &prompt)
        } else {
            worker.command.clone()
        };
        let launch = WorkerLaunch {
            worker_id: worker.id.clone(),
            task_id: worker.task_id.clone(),
            panel: worker.panel.clone(),
            command,
            cwd: worker.cwd.clone(),
            task_files: self
                .store
                .task_files_dir(&worker.task_id)
                .display()
                .to_string(),
            workspace: self.store.root().display().to_string(),
            workspace_label: label.to_owned(),
        };
        match self.runtime.launch_worker(&launch) {
            Ok(receipt) if inline_prompt => self.store.set_worker_running(
                &worker.id,
                Some(&receipt.address),
                receipt.baseline_turn,
                chrono::Utc::now().timestamp_millis(),
            ),
            Ok(receipt) => self
                .store
                .bind_worker_launch(&worker.id, &receipt.address, None),
            Err(WorkerLaunchFailure::Unreachable(_)) => self.store.retry_worker_launch(&worker.id),
            Err(WorkerLaunchFailure::Refused(reason)) => {
                self.store.set_worker_error(&worker.id, &reason)?;
                self.settle(worker, WorkerState::Failed, None, None, None)
            }
            Err(WorkerLaunchFailure::Unconfirmed(reason)) => {
                self.store.set_worker_error(&worker.id, &reason)
            }
        }
    }

    fn advance_launch(&self, worker: &Worker, events: &mut WorkerPump) -> Result<()> {
        let reference = worker.hc_address.as_deref().unwrap_or(&worker.panel);
        match self.runtime.facts(reference, &worker.id, &worker.task_id)? {
            WorkerFacts::Live {
                address,
                state,
                activity,
                turn,
            } => {
                if worker.hc_address.is_none() {
                    self.store.bind_worker_launch(&worker.id, &address, None)?;
                }
                if matches!(state.as_str(), "blocked" | "error") {
                    self.notify_blocked(
                        worker,
                        &address,
                        &state,
                        turn,
                        activity.as_deref(),
                        events,
                    )?;
                    return Ok(());
                }
                events.clear_block_notified(&worker.id);
                if state == "idle" {
                    return self.submit(worker, &address, turn, events);
                }
                if start_timeout(worker) {
                    return self.settle(worker, WorkerState::Unconfirmed, None, None, None);
                }
                Ok(())
            }
            WorkerFacts::Finished {
                exit_code, signal, ..
            } => self.settle_exit(worker, reference, exit_code, signal),
            WorkerFacts::Missing if start_timeout(worker) => {
                let settled = self.store.settle_worker(
                    &worker.id,
                    WorkerState::Unconfirmed,
                    None,
                    None,
                    None,
                )?;
                self.teardown(&settled)
            }
            WorkerFacts::Missing => Ok(()),
        }
    }

    fn submit(
        &self,
        worker: &Worker,
        address: &str,
        baseline: Option<u64>,
        events: &mut WorkerPump,
    ) -> Result<()> {
        let Some(baseline) = baseline else {
            return self.settle(worker, WorkerState::Unconfirmed, None, None, None);
        };
        let prompt = worker_prompt(&self.store, worker)?;
        // Commit the exact terminal and submit intent before writing the PTY.
        // An Agent can report before hc's reply, and restart may not resend.
        if let Err(err) = self.store.set_worker_running(
            &worker.id,
            Some(address),
            Some(baseline),
            chrono::Utc::now().timestamp_millis(),
        ) {
            if self
                .store
                .get_worker(&worker.id)
                .is_ok_and(|latest| latest.is_some_and(|w| w.stop_requested))
            {
                let settled = self.store.settle_worker(
                    &worker.id,
                    WorkerState::Canceled,
                    None,
                    None,
                    None,
                )?;
                return self.teardown(&settled);
            }
            return Err(err);
        }
        events.drain();
        events.arm_before_submit(address);
        match self.runtime.submit_worker(address, &prompt)? {
            PromptResult::Accepted { .. } => Ok(()),
            PromptResult::NotReady => self
                .store
                .defer_worker_prompt(&worker.id, address)
                .map(|_| ()),
            PromptResult::Unconfirmed(reason) => self.store.set_worker_error(&worker.id, &reason),
        }
    }

    fn advance_running(&self, worker: &Worker, events: &mut WorkerPump) -> Result<()> {
        let Some(address) = worker.hc_address.as_deref() else {
            return self.settle(worker, WorkerState::Lost, None, None, None);
        };
        let exit_settled = uses_prompt_placeholder(&worker.command);
        match self.runtime.facts(address, &worker.id, &worker.task_id)? {
            WorkerFacts::Live {
                address,
                state,
                activity,
                turn,
            } if matches!(state.as_str(), "blocked" | "error") => {
                self.notify_blocked(worker, &address, &state, turn, activity.as_deref(), events)
            }
            WorkerFacts::Live { state, .. }
                if !exit_settled
                    && matches!(state.as_str(), "idle" | "done")
                    && (events.clean_end(address)
                        || events.report_settles(address, worker.result_seq.is_some())) =>
            {
                events.clear_block_notified(&worker.id);
                let ending = if worker.result_seq.is_some() {
                    WorkerState::Done
                } else {
                    WorkerState::Empty
                };
                let tail = (ending == WorkerState::Empty)
                    .then(|| self.runtime.diagnostic_tail(address).ok().flatten())
                    .flatten();
                self.settle(worker, ending, None, None, tail.as_deref())
            }
            WorkerFacts::Live { state, .. }
                if !exit_settled
                    && !matches!(state.as_str(), "working" | "blocked" | "error")
                    && !events.observed_working(address)
                    && start_timeout(worker) =>
            {
                events.clear_block_notified(&worker.id);
                self.settle(worker, WorkerState::Unconfirmed, None, None, None)
            }
            WorkerFacts::Live { .. } => {
                events.clear_block_notified(&worker.id);
                Ok(())
            }
            WorkerFacts::Finished {
                exit_code, signal, ..
            } => {
                events.clear_block_notified(&worker.id);
                self.settle_exit(worker, address, exit_code, signal)
            }
            WorkerFacts::Missing => {
                events.clear_block_notified(&worker.id);
                self.settle(worker, WorkerState::Lost, None, None, None)
            }
        }
    }

    fn notify_blocked(
        &self,
        worker: &Worker,
        address: &str,
        state: &str,
        turn: Option<u64>,
        activity: Option<&str>,
        events: &mut WorkerPump,
    ) -> Result<()> {
        let turn = turn.unwrap_or(0);
        if !events.should_notify_block(&worker.id, turn, state) {
            return Ok(());
        }
        let tail = self.runtime.diagnostic_tail(address).ok().flatten();
        self.store
            .record_worker_blocked(&worker.id, state, turn, activity, tail.as_deref())?;
        events.mark_block_notified(&worker.id, turn, state);
        Ok(())
    }

    fn settle_exit(
        &self,
        worker: &Worker,
        address: &str,
        code: Option<i32>,
        signal: Option<i32>,
    ) -> Result<()> {
        let state = if signal.is_some() || code.is_some_and(|code| code != 0) {
            WorkerState::Failed
        } else if worker.result_seq.is_some() {
            WorkerState::Done
        } else {
            WorkerState::Empty
        };
        let tail = (worker.result_seq.is_none())
            .then(|| self.runtime.diagnostic_tail(address).ok().flatten())
            .flatten();
        self.settle(worker, state, code, signal, tail.as_deref())
    }

    fn settle(
        &self,
        worker: &Worker,
        state: WorkerState,
        code: Option<i32>,
        signal: Option<i32>,
        diagnostic: Option<&str>,
    ) -> Result<()> {
        let worker = self
            .store
            .settle_worker(&worker.id, state, code, signal, diagnostic)?;
        if worker.state != WorkerState::Unconfirmed {
            self.teardown(&worker)?;
        }
        Ok(())
    }

    fn teardown(&self, worker: &Worker) -> Result<()> {
        if worker.cleaned_up {
            return Ok(());
        }
        let reference = worker.hc_address.as_deref().unwrap_or(&worker.panel);
        if let WorkerFacts::Live { address, .. } =
            self.runtime.facts(reference, &worker.id, &worker.task_id)?
        {
            self.runtime.stop_worker(&address)?;
        }
        self.store.mark_worker_cleaned(&worker.id)
    }
}

/// True when a Worker command embeds `{prompt}` to launch directly with its
/// brief and settle strictly on process exit without requiring OSC 7501.
pub fn uses_prompt_placeholder(command: &[String]) -> bool {
    command.iter().any(|arg| arg.contains("{prompt}"))
}

fn substitute_prompt(command: &[String], prompt: &str) -> Vec<String> {
    command
        .iter()
        .map(|arg| arg.replace("{prompt}", prompt))
        .collect()
}

fn worker_prompt(store: &Store, worker: &Worker) -> Result<String> {
    let task = store.resolve_task(&worker.task_id)?;
    let content = store
        .read_task(&worker.task_id, worker.prompt_seq.saturating_sub(1), None)?
        .into_iter()
        .find(|record| record.seq == worker.prompt_seq)
        .context("Worker spawn Record is missing")?;
    let value: Value = serde_json::from_str(content.content.get())?;
    let brief = value["prompt"]
        .as_str()
        .context("Worker prompt is missing")?;
    Ok(format!(
        "You are a one-shot Tearoom Worker on Task #{} ({}). Use `\"$TEAROOM_CLI\" task show --task {}` for the Task description and `$TEAROOM_TASK_FILES` for its files. If you need recent context, use `\"$TEAROOM_CLI\" task read --task {} --tail 5` and widen only as needed. Keep reviewed files unchanged for a read-only assignment. Before ending, report results or blockers with `\"$TEAROOM_CLI\" worker report --text \"...\"`. If the caller says the launch wrapper records your output, return the result in the requested format.\n\nTask title: {}\n\nAssignment:\n{}",
        task.number, task.id, task.id, task.id, task.title, brief,
    ))
}

fn start_timeout(worker: &Worker) -> bool {
    let since = worker.started_ms.or_else(|| {
        chrono::DateTime::parse_from_rfc3339(&worker.created)
            .ok()
            .map(|at| at.timestamp_millis())
    });
    since.is_some_and(|ms| {
        chrono::Utc::now().timestamp_millis().saturating_sub(ms) >= START_TIMEOUT_MS
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collab::worker_runtime::{
        PromptResult, WorkerEventSource, WorkerFacts, WorkerLaunch, WorkerLaunchFailure,
        WorkerReceipt, WorkerRuntime, WorkerSubscription,
    };
    use crate::store::workers::WorkerSpawn;
    use std::cell::{Cell, RefCell};

    struct EmptyEvents;
    impl WorkerEventSource for EmptyEvents {
        fn drain(&mut self) -> Result<Vec<Value>> {
            Ok(Vec::new())
        }
    }

    struct ExitSettledRuntime {
        launched: RefCell<Vec<Vec<String>>>,
        exited: Cell<bool>,
    }

    impl WorkerRuntime for ExitSettledRuntime {
        fn subscribe_worker_events(&self, _: &Value) -> Result<Option<WorkerSubscription>> {
            Ok(Some(WorkerSubscription {
                snapshot: serde_json::json!({"terminals": []}),
                source: Box::new(EmptyEvents),
            }))
        }
        fn launch_worker(
            &self,
            launch: &WorkerLaunch,
        ) -> std::result::Result<WorkerReceipt, WorkerLaunchFailure> {
            self.launched.borrow_mut().push(launch.command.clone());
            Ok(WorkerReceipt {
                address: "t-exit".into(),
                baseline_turn: Some(0),
            })
        }
        fn facts(&self, _: &str, _: &str, _: &str) -> Result<WorkerFacts> {
            if self.exited.get() {
                Ok(WorkerFacts::Finished {
                    address: "t-exit".into(),
                    exit_code: Some(0),
                    signal: None,
                })
            } else {
                Ok(WorkerFacts::Live {
                    address: "t-exit".into(),
                    state: "unknown".into(),
                    activity: None,
                    turn: Some(0),
                })
            }
        }
        fn submit_worker(&self, _: &str, _: &str) -> Result<PromptResult> {
            panic!("launch-with-prompt Worker must not wait for PTY submit")
        }
        fn diagnostic_tail(&self, _: &str) -> Result<Option<String>> {
            Ok(None)
        }
        fn stop_worker(&self, _: &str) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn launch_with_prompt_substitutes_brief_and_settles_strictly_on_exit() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        store.allow_all_worker_commands_for_tests();
        let bot = store.create_bot("Lead", &["claude".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        let task = store.create_task(&project.id, "Run Trae", "", &[]).unwrap();
        let spawned = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["trae".into(), "run".into(), "{prompt}".into()],
                cwd: dir.path().display().to_string(),
                prompt: "verify custom cli".into(),
                caller_project_id: Some(project.id.clone()),
                caller_task_id: None,
                caller_bot_id: Some(bot.id.clone()),
                idempotency_key: "trae-1".into(),
            })
            .unwrap();
        let dispatcher = Dispatcher {
            store: Store::open_or_init(dir.path()).unwrap(),
            runtime: ExitSettledRuntime {
                launched: RefCell::new(Vec::new()),
                exited: Cell::new(false),
            },
        };
        let mut pump = WorkerPump::default();
        dispatcher.pump(&mut pump).unwrap();

        let launched = dispatcher.runtime.launched.borrow();
        assert_eq!(launched.len(), 1);
        assert_eq!(launched[0][0], "trae");
        assert_eq!(launched[0][1], "run");
        assert!(launched[0][2].contains("verify custom cli"));
        assert!(launched[0][2].contains("Task title: Run Trae"));
        assert!(!launched[0][2].contains("{prompt}"));
        drop(launched);

        let running = dispatcher.store.get_worker(&spawned.id).unwrap().unwrap();
        assert_eq!(running.state, WorkerState::Running);

        dispatcher
            .store
            .report_worker(&spawned.id, "trae completed", "r-1")
            .unwrap();
        // Still live and silent (no OSC 7501): must stay running, not settle or timeout.
        dispatcher.pump(&mut pump).unwrap();
        assert_eq!(
            dispatcher
                .store
                .get_worker(&spawned.id)
                .unwrap()
                .unwrap()
                .state,
            WorkerState::Running
        );

        dispatcher.runtime.exited.set(true);
        dispatcher.pump(&mut pump).unwrap();
        let settled = dispatcher.store.get_worker(&spawned.id).unwrap().unwrap();
        assert_eq!(settled.state, WorkerState::Done);
        assert!(settled.result_seq.is_some());
    }

    #[test]
    fn report_worker_is_refused_after_stop_requested() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let project = store.create_project("Ops", &[]).unwrap();
        let task = store.create_task(&project.id, "Check", "", &[]).unwrap();
        let worker = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["codex".into()],
                cwd: dir.path().display().to_string(),
                prompt: "audit".into(),
                caller_project_id: None,
                caller_task_id: None,
                caller_bot_id: None,
                idempotency_key: "stop-rep-1".into(),
            })
            .unwrap();
        assert!(store.claim_worker_launch(&worker.id).unwrap());
        store
            .set_worker_running(&worker.id, Some("local:tr-w-1"), Some(1), 1000)
            .unwrap();
        store.stop_worker(&worker.id, "cancel").unwrap();
        let err = store
            .report_worker(&worker.id, "late report", "late-1")
            .unwrap_err();
        assert!(err.to_string().contains("stopping"));
        assert!(store
            .get_worker(&worker.id)
            .unwrap()
            .unwrap()
            .result_seq
            .is_none());
    }

    #[test]
    fn concurrent_stop_during_launch_settles_canceled_without_error() {
        use super::super::worker_runtime::{
            PromptResult, WorkerFacts, WorkerLaunch, WorkerLaunchFailure, WorkerReceipt,
            WorkerRuntime, WorkerSubscription,
        };
        use std::cell::Cell;

        struct RacingStopRuntime {
            store: Store,
            worker_id: String,
            stopped: Cell<bool>,
        }
        impl WorkerRuntime for RacingStopRuntime {
            fn subscribe_worker_events(&self, _: &Value) -> Result<Option<WorkerSubscription>> {
                Ok(None)
            }
            fn launch_worker(
                &self,
                _: &WorkerLaunch,
            ) -> std::result::Result<WorkerReceipt, WorkerLaunchFailure> {
                unreachable!("already launching")
            }
            fn facts(&self, _: &str, _: &str, _: &str) -> Result<WorkerFacts> {
                // Simulate concurrent stop_requested arriving while facts() is in flight.
                self.store.stop_worker(&self.worker_id, "abort")?;
                Ok(WorkerFacts::Live {
                    address: "local:tr-w-race".into(),
                    state: "idle".into(),
                    activity: None,
                    turn: Some(1),
                })
            }
            fn submit_worker(&self, _: &str, _: &str) -> Result<PromptResult> {
                unreachable!("must not submit after concurrent stop")
            }
            fn diagnostic_tail(&self, _: &str) -> Result<Option<String>> {
                Ok(None)
            }
            fn stop_worker(&self, _: &str) -> Result<()> {
                self.stopped.set(true);
                Ok(())
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let project = store.create_project("Ops", &[]).unwrap();
        let task = store.create_task(&project.id, "Race", "", &[]).unwrap();
        let worker = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["codex".into()],
                cwd: dir.path().display().to_string(),
                prompt: "audit".into(),
                caller_project_id: None,
                caller_task_id: None,
                caller_bot_id: None,
                idempotency_key: "race-1".into(),
            })
            .unwrap();
        assert!(store.claim_worker_launch(&worker.id).unwrap());
        let dispatcher = Dispatcher {
            store: Store::open_or_init(dir.path()).unwrap(),
            runtime: RacingStopRuntime {
                store: Store::open_or_init(dir.path()).unwrap(),
                worker_id: worker.id.clone(),
                stopped: Cell::new(false),
            },
        };
        let mut pump = WorkerPump::default();
        dispatcher.pump(&mut pump).unwrap();
        let settled = dispatcher.store.get_worker(&worker.id).unwrap().unwrap();
        assert_eq!(settled.state, WorkerState::Canceled);
        assert!(settled.cleaned_up);
        assert!(dispatcher.runtime.stopped.get());
    }
}
