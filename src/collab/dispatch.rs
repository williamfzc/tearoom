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
use crate::core::{Task, Worker, WorkerState};
use crate::store::Store;
use anyhow::{Context, Result};
use serde_json::Value;
use std::time::Instant;

pub use wake_runtime::WakeRunRow;
pub use wake_sync::WakeScheduler;

const START_TIMEOUT_MS: i64 = 120_000;
const MAX_CONCURRENT_LAUNCHING: usize = 2;
const DIAGNOSTIC_TAIL_LINES: usize = 30;
const DIAGNOSTIC_TAIL_CHARS: usize = 4096;

pub struct Dispatcher<R> {
    pub store: Store,
    pub runtime: R,
}

/// True when a Worker still needs the Dispatcher pump (and keeps the background
/// service busy): active runs, terminal states awaiting teardown, or an
/// `Unconfirmed` Worker whose operator/Task-close requested teardown. An
/// `Unconfirmed` Worker retained for manual inspection (`!stop_requested`) does
/// not need pumping and must not block service idle exit.
pub fn worker_needs_pump(worker: &Worker) -> bool {
    worker.state.active()
        || (!worker.cleaned_up
            && (worker.stop_requested || worker.state != WorkerState::Unconfirmed))
}

impl<R: WorkerRuntime> Dispatcher<R> {
    pub fn pump(&self, events: &mut WorkerPump) -> Result<()> {
        let workers = self.store.list_workers(None)?;
        if !workers.iter().any(worker_needs_pump) {
            return Ok(());
        }
        let label = super::workspace_label(self.store.root())?;
        events.start(&self.runtime, &label)?;
        events.drain();
        let mut launching = workers
            .iter()
            .filter(|w| w.state == WorkerState::Launching && !w.stop_requested)
            .count();
        let mut first_error = None;
        for worker in workers {
            if let Err(error) = self.advance(&worker, events, &label, &mut launching) {
                if crate::hc::is_hc_unreachable(&error) {
                    return Err(error);
                }
                first_error.get_or_insert(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    fn advance(
        &self,
        worker: &Worker,
        events: &mut WorkerPump,
        label: &str,
        launching: &mut usize,
    ) -> Result<()> {
        if worker.stop_requested {
            let worker =
                self.store
                    .settle_worker(&worker.id, WorkerState::Canceled, None, None, None)?;
            return self.teardown(&worker);
        }
        match worker.state {
            WorkerState::Pending => {
                let inline_prompt = worker.uses_inline_prompt();
                if !inline_prompt && *launching >= MAX_CONCURRENT_LAUNCHING {
                    return Ok(());
                }
                if self.store.claim_worker_launch(&worker.id)? && self.launch(worker, label)? {
                    *launching += 1;
                }
                Ok(())
            }
            WorkerState::Launching => self.advance_launch(worker, events),
            WorkerState::Running => self.advance_running(worker, events),
            WorkerState::Unconfirmed => Ok(()),
            _ => self.teardown(worker),
        }
    }

    fn launch(&self, worker: &Worker, label: &str) -> Result<bool> {
        let inline_prompt = worker.uses_inline_prompt();
        let task = self.store.resolve_task(&worker.task_id)?;
        let command = if inline_prompt {
            let prompt = worker_prompt(&self.store, worker, &task)?;
            substitute_prompt(&worker.command, &prompt)
        } else {
            worker.command.clone()
        };
        let launch = WorkerLaunch {
            worker_id: worker.id.clone(),
            task_id: worker.task_id.clone(),
            project_dir: self
                .store
                .project_dir(&task.project_id)
                .display()
                .to_string(),
            project_files: self
                .store
                .project_files_dir(&task.project_id)
                .display()
                .to_string(),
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
            Ok(receipt) if inline_prompt => {
                self.store.set_worker_running(
                    &worker.id,
                    Some(&receipt.address),
                    receipt.baseline_turn,
                    chrono::Utc::now().timestamp_millis(),
                )?;
                Ok(false)
            }
            Ok(receipt) => {
                self.store
                    .bind_worker_launch(&worker.id, &receipt.address, None)?;
                Ok(true)
            }
            Err(WorkerLaunchFailure::Unreachable(reason)) => {
                self.store.retry_worker_launch(&worker.id)?;
                Err(crate::hc::HcUnreachableError(reason).into())
            }
            Err(WorkerLaunchFailure::Refused(reason)) => {
                self.store.set_worker_error(&worker.id, &reason)?;
                self.settle(worker, WorkerState::Failed, None, None, None)?;
                Ok(false)
            }
            Err(WorkerLaunchFailure::Unconfirmed(reason)) => {
                self.store.set_worker_error(&worker.id, &reason)?;
                Ok(true)
            }
        }
    }

    fn advance_launch(&self, worker: &Worker, events: &mut WorkerPump) -> Result<()> {
        let reference = worker.hc_address.as_deref().unwrap_or(&worker.panel);
        let facts = self.runtime.facts(reference, &worker.id, &worker.task_id);
        if facts.is_err() {
            events.clear_startup_unknown(&worker.id);
        }
        match facts? {
            WorkerFacts::Live {
                address,
                state,
                activity,
                turn,
            } => {
                self.observe_startup(worker, &address, &state, events)?;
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
                if matches!(state.as_str(), "idle" | "done") {
                    return self.submit(worker, &address, turn, events);
                }
                if start_timeout(worker) {
                    return self.settle(worker, WorkerState::Unconfirmed, None, None, None);
                }
                Ok(())
            }
            WorkerFacts::Finished {
                address,
                exit_code,
                signal,
            } => {
                events.clear_startup_unknown(&worker.id);
                self.settle_exit(worker, &address, exit_code, signal)
            }
            WorkerFacts::Missing if start_timeout(worker) => {
                events.clear_startup_unknown(&worker.id);
                let tail = self
                    .runtime
                    .diagnostic_tail(reference)
                    .ok()
                    .flatten()
                    .and_then(|text| bound_diagnostic_tail(&text));
                let settled = self.store.settle_worker(
                    &worker.id,
                    WorkerState::Unconfirmed,
                    None,
                    None,
                    tail.as_deref(),
                )?;
                self.teardown(&settled)
            }
            WorkerFacts::Missing => {
                events.clear_startup_unknown(&worker.id);
                Ok(())
            }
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
        let task = self.store.resolve_task(&worker.task_id)?;
        let prompt = worker_prompt(&self.store, worker, &task)?;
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
        let exit_settled = worker.uses_inline_prompt();
        let facts = self.runtime.facts(address, &worker.id, &worker.task_id);
        if facts.is_err() {
            events.clear_startup_unknown(&worker.id);
        }
        let facts = facts?;
        if let WorkerFacts::Live {
            address: observed,
            state,
            ..
        } = &facts
        {
            if !exit_settled && !events.observed_working(address) {
                self.observe_startup(worker, observed, state, events)?;
            } else {
                events.clear_startup_unknown(&worker.id);
            }
        } else {
            events.clear_startup_unknown(&worker.id);
        }
        match facts {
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

    fn observe_startup(
        &self,
        worker: &Worker,
        address: &str,
        state: &str,
        events: &mut WorkerPump,
    ) -> Result<()> {
        if state != "unknown" {
            events.clear_startup_unknown(&worker.id);
        } else if events.startup_stalled(&worker.id, address, Instant::now()) {
            self.store
                .record_worker_startup_stall(&worker.id, address)?;
        }
        Ok(())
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
        let tail = (state != WorkerState::Done)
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
        let provided = diagnostic.and_then(bound_diagnostic_tail);
        let tail = if provided.is_none()
            && matches!(
                state,
                WorkerState::Failed
                    | WorkerState::Empty
                    | WorkerState::Unconfirmed
                    | WorkerState::Lost
            ) {
            let reference = worker.hc_address.as_deref().unwrap_or(&worker.panel);
            self.runtime
                .diagnostic_tail(reference)
                .ok()
                .flatten()
                .and_then(|text| bound_diagnostic_tail(&text))
        } else {
            None
        };
        let worker = self.store.settle_worker(
            &worker.id,
            state,
            code,
            signal,
            provided.as_deref().or(tail.as_deref()),
        )?;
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
        match self.runtime.facts(reference, &worker.id, &worker.task_id)? {
            WorkerFacts::Live { address, .. } => {
                self.runtime.stop_worker(&address)?;
                self.runtime.remove_worker(&address)?;
            }
            WorkerFacts::Finished { address, .. } => {
                self.runtime.remove_worker(&address)?;
            }
            WorkerFacts::Missing => {}
        }
        self.store.mark_worker_cleaned(&worker.id)
    }
}

fn substitute_prompt(command: &[String], prompt: &str) -> Vec<String> {
    command
        .iter()
        .map(|arg| arg.replace("{prompt}", prompt))
        .collect()
}

fn worker_prompt(store: &Store, worker: &Worker, task: &Task) -> Result<String> {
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
        "You are a one-shot Tearoom Worker on Task #{} ({}). Use `\"$TEAROOM_CLI\" task show --task {}` for the Task description, `$TEAROOM_TASK_FILES` for its files, and `$TEAROOM_PROJECT_DIR` for the owning Project's shared root (with `$TEAROOM_PROJECT_FILES` for shared attachments). If you need recent context, use `\"$TEAROOM_CLI\" task read --task {} --tail 5` and widen only as needed. Keep reviewed files unchanged for a read-only assignment. Before ending, report results or blockers with `\"$TEAROOM_CLI\" worker report --text \"...\"`. If the caller says the launch wrapper records your output, return the result in the requested format.\n\nTask title: {}\n\nAssignment:\n{}",
        task.number, task.id, task.id, task.id, task.title, brief,
    ))
}

fn bound_diagnostic_tail(raw: &str) -> Option<String> {
    let mut lines: Vec<&str> = raw
        .lines()
        .rev()
        .skip_while(|line| line.trim().is_empty())
        .take(DIAGNOSTIC_TAIL_LINES)
        .collect();
    lines.reverse();
    while lines.first().is_some_and(|line| line.trim().is_empty()) {
        lines.remove(0);
    }
    if lines.is_empty() {
        return None;
    }
    let joined = lines.join("\n");
    let bounded: String = joined
        .chars()
        .rev()
        .take(DIAGNOSTIC_TAIL_CHARS)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    (!bounded.trim().is_empty()).then_some(bounded)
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

    #[test]
    fn uncertain_settlement_bounds_tail_and_tolerates_read_failure() {
        struct Runtime {
            missing: bool,
        }
        impl WorkerRuntime for Runtime {
            fn subscribe_worker_events(&self, _: &Value) -> Result<Option<WorkerSubscription>> {
                Ok(None)
            }
            fn launch_worker(
                &self,
                _: &WorkerLaunch,
            ) -> std::result::Result<WorkerReceipt, WorkerLaunchFailure> {
                unreachable!()
            }
            fn facts(&self, _: &str, _: &str, _: &str) -> Result<WorkerFacts> {
                if self.missing {
                    Ok(WorkerFacts::Missing)
                } else {
                    Ok(WorkerFacts::Live {
                        address: "t1".into(),
                        state: "unknown".into(),
                        activity: None,
                        turn: Some(0),
                    })
                }
            }
            fn submit_worker(&self, _: &str, _: &str) -> Result<PromptResult> {
                unreachable!()
            }
            fn diagnostic_tail(&self, _: &str) -> Result<Option<String>> {
                if self.missing {
                    anyhow::bail!("terminal read failed")
                }
                Ok(Some(format!("{}tail", "界".repeat(5000))))
            }
            fn stop_worker(&self, _: &str) -> Result<()> {
                Ok(())
            }
            fn remove_worker(&self, _: &str) -> Result<()> {
                Ok(())
            }
        }
        for (missing, ending) in [(false, WorkerState::Unconfirmed), (true, WorkerState::Lost)] {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::open_or_init(dir.path()).unwrap();
            store.allow_all_worker_commands_for_tests();
            let project = store.create_project("Ops", &[]).unwrap();
            let task = store.create_task(&project.id, "Run", "", &[]).unwrap();
            let worker = store
                .spawn_worker(&WorkerSpawn {
                    task: task.id.clone(),
                    command: vec!["mock".into()],
                    cwd: dir.path().display().to_string(),
                    prompt: "run".into(),
                    caller_project_id: None,
                    caller_task_id: None,
                    caller_bot_id: None,
                    idempotency_key: "tail".into(),
                })
                .unwrap();
            assert!(store.claim_worker_launch(&worker.id).unwrap());
            store
                .set_worker_running(&worker.id, Some("t1"), Some(0), 1)
                .unwrap();
            let dispatcher = Dispatcher {
                store,
                runtime: Runtime { missing },
            };
            dispatcher.pump(&mut WorkerPump::default()).unwrap();
            let settled = dispatcher.store.get_worker(&worker.id).unwrap().unwrap();
            assert_eq!(settled.state, ending);
            let records = dispatcher.store.read_task(&task.id, 0, None).unwrap();
            let done: Value = records
                .iter()
                .filter_map(|r| serde_json::from_str(r.content.get()).ok())
                .find(|v: &Value| v["type"] == "worker_done")
                .unwrap();
            if missing {
                assert!(settled.diagnostic_tail.is_none());
                assert!(done.get("diagnostic_tail").is_none());
            } else {
                let tail = settled.diagnostic_tail.as_deref().unwrap();
                assert_eq!(tail.chars().count(), 4096);
                assert!(tail.ends_with("tail"));
                assert_eq!(done["diagnostic_tail"], tail);
            }
        }
    }

    struct ExitSettledRuntime {
        launched: RefCell<Vec<Vec<String>>>,
        exited: Cell<bool>,
        stopped: RefCell<Vec<String>>,
        removed: RefCell<Vec<String>>,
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
        fn stop_worker(&self, address: &str) -> Result<()> {
            self.stopped.borrow_mut().push(address.to_owned());
            Ok(())
        }
        fn remove_worker(&self, address: &str) -> Result<()> {
            self.removed.borrow_mut().push(address.to_owned());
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
                stopped: RefCell::new(Vec::new()),
                removed: RefCell::new(Vec::new()),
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
        // The pump can list the Worker before its report commits and observe exit after.
        assert!(running.result_seq.is_none());
        dispatcher.advance_running(&running, &mut pump).unwrap();
        let settled = dispatcher.store.get_worker(&spawned.id).unwrap().unwrap();
        assert_eq!(settled.state, WorkerState::Done);
        assert!(settled.result_seq.is_some());
        assert!(settled.cleaned_up);
        assert!(dispatcher.runtime.stopped.borrow().is_empty());
        assert_eq!(dispatcher.runtime.removed.borrow().as_slice(), ["t-exit"]);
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
            removed: Cell<bool>,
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
            fn remove_worker(&self, _: &str) -> Result<()> {
                self.removed.set(true);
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
                removed: Cell::new(false),
            },
        };
        let mut pump = WorkerPump::default();
        dispatcher.pump(&mut pump).unwrap();
        let settled = dispatcher.store.get_worker(&worker.id).unwrap().unwrap();
        assert_eq!(settled.state, WorkerState::Canceled);
        assert!(settled.cleaned_up);
        assert!(dispatcher.runtime.stopped.get());
        assert!(dispatcher.runtime.removed.get());
    }

    struct TeardownRuntime {
        facts: RefCell<WorkerFacts>,
        fail_remove_once: Cell<bool>,
        stopped: RefCell<Vec<String>>,
        removed: RefCell<Vec<String>>,
    }

    impl WorkerRuntime for TeardownRuntime {
        fn subscribe_worker_events(&self, _: &Value) -> Result<Option<WorkerSubscription>> {
            Ok(None)
        }
        fn launch_worker(
            &self,
            _: &WorkerLaunch,
        ) -> std::result::Result<WorkerReceipt, WorkerLaunchFailure> {
            unreachable!()
        }
        fn facts(&self, _: &str, _: &str, _: &str) -> Result<WorkerFacts> {
            Ok(self.facts.borrow().clone())
        }
        fn submit_worker(&self, _: &str, _: &str) -> Result<PromptResult> {
            unreachable!()
        }
        fn diagnostic_tail(&self, _: &str) -> Result<Option<String>> {
            Ok(None)
        }
        fn stop_worker(&self, address: &str) -> Result<()> {
            self.stopped.borrow_mut().push(address.to_owned());
            Ok(())
        }
        fn remove_worker(&self, address: &str) -> Result<()> {
            self.removed.borrow_mut().push(address.to_owned());
            if self.fail_remove_once.replace(false) {
                anyhow::bail!("terminal is still live");
            }
            *self.facts.borrow_mut() = WorkerFacts::Missing;
            Ok(())
        }
    }

    fn spawn_running_worker(
        store: &Store,
        dir: &std::path::Path,
        address: &str,
        started_ms: i64,
    ) -> (String, Worker) {
        store.allow_all_worker_commands_for_tests();
        let project = store.create_project("Ops", &[]).unwrap();
        let task = store.create_task(&project.id, "Cleanup", "", &[]).unwrap();
        let worker = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["mock".into()],
                cwd: dir.display().to_string(),
                prompt: "work".into(),
                caller_project_id: None,
                caller_task_id: None,
                caller_bot_id: None,
                idempotency_key: format!("td-{address}"),
            })
            .unwrap();
        assert!(store.claim_worker_launch(&worker.id).unwrap());
        store
            .set_worker_running(&worker.id, Some(address), Some(0), started_ms)
            .unwrap();
        (task.id, worker)
    }

    #[test]
    fn teardown_on_live_worker_kills_removes_and_retries_if_still_live() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let (_, worker) = spawn_running_worker(&store, dir.path(), "t-live", 1_000);
        store.stop_worker(&worker.id, "cancel").unwrap();

        let dispatcher = Dispatcher {
            store,
            runtime: TeardownRuntime {
                facts: RefCell::new(WorkerFacts::Live {
                    address: "t-live".into(),
                    state: "working".into(),
                    activity: None,
                    turn: Some(1),
                }),
                fail_remove_once: Cell::new(true),
                stopped: RefCell::new(Vec::new()),
                removed: RefCell::new(Vec::new()),
            },
        };
        let mut pump = WorkerPump::default();
        // First tick kills, attempts rm, and leaves cleaned_up=false when rm reports still live.
        assert!(dispatcher.pump(&mut pump).is_err());
        let after_first = dispatcher.store.get_worker(&worker.id).unwrap().unwrap();
        assert_eq!(after_first.state, WorkerState::Canceled);
        assert!(!after_first.cleaned_up);
        assert_eq!(dispatcher.runtime.stopped.borrow().as_slice(), ["t-live"]);
        assert_eq!(dispatcher.runtime.removed.borrow().as_slice(), ["t-live"]);

        // Once hc reports the terminal finished, the next tick removes it without re-killing.
        *dispatcher.runtime.facts.borrow_mut() = WorkerFacts::Finished {
            address: "t-live".into(),
            exit_code: None,
            signal: Some(15),
        };
        dispatcher.pump(&mut pump).unwrap();
        let after_second = dispatcher.store.get_worker(&worker.id).unwrap().unwrap();
        assert!(after_second.cleaned_up);
        assert_eq!(dispatcher.runtime.stopped.borrow().as_slice(), ["t-live"]);
        assert_eq!(
            dispatcher.runtime.removed.borrow().as_slice(),
            ["t-live", "t-live"]
        );
    }

    #[test]
    fn teardown_on_finished_worker_removes_without_killing() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let (_, worker) = spawn_running_worker(&store, dir.path(), "t-fin", 1_000);
        store.report_worker(&worker.id, "done", "rep-1").unwrap();

        let dispatcher = Dispatcher {
            store,
            runtime: TeardownRuntime {
                facts: RefCell::new(WorkerFacts::Finished {
                    address: "t-fin".into(),
                    exit_code: Some(0),
                    signal: None,
                }),
                fail_remove_once: Cell::new(false),
                stopped: RefCell::new(Vec::new()),
                removed: RefCell::new(Vec::new()),
            },
        };
        dispatcher.pump(&mut WorkerPump::default()).unwrap();
        let settled = dispatcher.store.get_worker(&worker.id).unwrap().unwrap();
        assert_eq!(settled.state, WorkerState::Done);
        assert!(settled.cleaned_up);
        assert!(dispatcher.runtime.stopped.borrow().is_empty());
        assert_eq!(dispatcher.runtime.removed.borrow().as_slice(), ["t-fin"]);
    }

    #[test]
    fn unconfirmed_worker_retains_terminal_until_explicit_stop_or_task_closure() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        // started_ms=1 triggers start_timeout so the live unknown Worker settles Unconfirmed.
        let (task_id, worker) = spawn_running_worker(&store, dir.path(), "t-unconf", 1);

        let dispatcher = Dispatcher {
            store,
            runtime: TeardownRuntime {
                facts: RefCell::new(WorkerFacts::Live {
                    address: "t-unconf".into(),
                    state: "unknown".into(),
                    activity: None,
                    turn: Some(0),
                }),
                fail_remove_once: Cell::new(false),
                stopped: RefCell::new(Vec::new()),
                removed: RefCell::new(Vec::new()),
            },
        };
        let mut pump = WorkerPump::default();
        dispatcher.pump(&mut pump).unwrap();
        dispatcher.pump(&mut pump).unwrap();

        // While the Task is open and no stop was requested, the terminal stays intact
        // and no longer needs pumping (allowing the background service to idle-exit).
        let unconfirmed = dispatcher.store.get_worker(&worker.id).unwrap().unwrap();
        assert_eq!(unconfirmed.state, WorkerState::Unconfirmed);
        assert!(!unconfirmed.cleaned_up);
        assert!(!worker_needs_pump(&unconfirmed));
        assert!(dispatcher.runtime.stopped.borrow().is_empty());
        assert!(dispatcher.runtime.removed.borrow().is_empty());

        // Closing the Task (or explicit worker stop) requests stop and tears down on next tick.
        dispatcher
            .store
            .transition_task(
                &task_id,
                crate::core::TaskStatus::Delivered,
                "closed",
                crate::core::OWNER_AUTHOR,
                "",
            )
            .unwrap();
        let stopping = dispatcher.store.get_worker(&worker.id).unwrap().unwrap();
        assert!(stopping.stop_requested);
        assert!(worker_needs_pump(&stopping));
        dispatcher.pump(&mut pump).unwrap();
        let cleaned = dispatcher.store.get_worker(&worker.id).unwrap().unwrap();
        assert_eq!(cleaned.state, WorkerState::Unconfirmed);
        assert!(cleaned.cleaned_up);
        assert!(!worker_needs_pump(&cleaned));
        assert_eq!(dispatcher.runtime.stopped.borrow().as_slice(), ["t-unconf"]);
        assert_eq!(dispatcher.runtime.removed.borrow().as_slice(), ["t-unconf"]);
    }

    #[test]
    fn worker_needs_pump_distinguishes_unconfirmed_from_teardown_states() {
        let make = |state: WorkerState, cleaned_up: bool, stop_requested: bool| Worker {
            id: "w-1".into(),
            task_id: "t-1".into(),
            caller_project_id: None,
            caller_task_id: None,
            caller_bot_id: None,
            command: vec!["/bin/true".into()],
            cwd: "/tmp".into(),
            panel: "tr-w-1".into(),
            hc_address: None,
            baseline_turn: None,
            state,
            stop_requested,
            prompt_seq: 1,
            result_seq: None,
            diagnostic_tail: None,
            exit_code: None,
            signal: None,
            error: String::new(),
            created: String::new(),
            started_ms: None,
            finished_ms: None,
            cleaned_up,
        };

        for active in [
            WorkerState::Pending,
            WorkerState::Launching,
            WorkerState::Running,
        ] {
            assert!(worker_needs_pump(&make(active, false, false)));
            assert!(worker_needs_pump(&make(active, true, false)));
        }
        for terminal in [
            WorkerState::Done,
            WorkerState::Empty,
            WorkerState::Failed,
            WorkerState::Canceled,
            WorkerState::Lost,
        ] {
            assert!(worker_needs_pump(&make(terminal, false, false)));
            assert!(!worker_needs_pump(&make(terminal, true, false)));
        }
        assert!(!worker_needs_pump(&make(
            WorkerState::Unconfirmed,
            false,
            false
        )));
        assert!(worker_needs_pump(&make(
            WorkerState::Unconfirmed,
            false,
            true
        )));
        assert!(!worker_needs_pump(&make(
            WorkerState::Unconfirmed,
            true,
            true
        )));
    }

    #[test]
    fn failed_and_empty_exits_persist_diagnostic_tail_before_remove_and_record_quota_cooldown() {
        struct ExitDiagRuntime {
            exit_code: Option<i32>,
            tail_text: String,
            events: RefCell<Vec<&'static str>>,
        }
        impl WorkerRuntime for ExitDiagRuntime {
            fn subscribe_worker_events(&self, _: &Value) -> Result<Option<WorkerSubscription>> {
                Ok(None)
            }
            fn launch_worker(
                &self,
                _: &WorkerLaunch,
            ) -> std::result::Result<WorkerReceipt, WorkerLaunchFailure> {
                unreachable!()
            }
            fn facts(&self, _: &str, _: &str, _: &str) -> Result<WorkerFacts> {
                Ok(WorkerFacts::Finished {
                    address: "t-diag".into(),
                    exit_code: self.exit_code,
                    signal: None,
                })
            }
            fn submit_worker(&self, _: &str, _: &str) -> Result<PromptResult> {
                unreachable!()
            }
            fn diagnostic_tail(&self, _: &str) -> Result<Option<String>> {
                self.events.borrow_mut().push("diagnostic_tail");
                Ok(Some(self.tail_text.clone()))
            }
            fn stop_worker(&self, _: &str) -> Result<()> {
                Ok(())
            }
            fn remove_worker(&self, _: &str) -> Result<()> {
                self.events.borrow_mut().push("remove_worker");
                Ok(())
            }
        }

        // Case 1: Non-zero exit (even after a partial report) persists trimmed tail before rm,
        // and records a shared quota cooldown when rate/usage limit is present.
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        store.allow_all_worker_commands_for_tests();
        let bot = store.create_bot("Lead", &["pi".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        let task = store.create_task(&project.id, "Audit", "", &[]).unwrap();
        let worker = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["codex".into()],
                cwd: dir.path().display().to_string(),
                prompt: "audit".into(),
                caller_project_id: Some(project.id.clone()),
                caller_task_id: None,
                caller_bot_id: Some(bot.id.clone()),
                idempotency_key: "diag-fail-1".into(),
            })
            .unwrap();
        assert!(store.claim_worker_launch(&worker.id).unwrap());
        store
            .set_worker_running(&worker.id, Some("t-diag"), Some(0), 1_000)
            .unwrap();
        store
            .report_worker(&worker.id, "partial progress", "rep-partial")
            .unwrap();

        let dispatcher = Dispatcher {
            store,
            runtime: ExitDiagRuntime {
                exit_code: Some(1),
                tail_text: "\n\nPi Worker failed: You've hit your usage limit. Try again at 10:12 PM.\n\n\n".into(),
                events: RefCell::new(Vec::new()),
            },
        };
        dispatcher.pump(&mut WorkerPump::default()).unwrap();
        assert_eq!(
            dispatcher.runtime.events.borrow().as_slice(),
            ["diagnostic_tail", "remove_worker"]
        );
        let settled = dispatcher.store.get_worker(&worker.id).unwrap().unwrap();
        assert_eq!(settled.state, WorkerState::Failed);
        assert_eq!(settled.exit_code, Some(1));
        assert!(settled.cleaned_up);
        assert_eq!(
            settled.diagnostic_tail.as_deref(),
            Some("Pi Worker failed: You've hit your usage limit. Try again at 10:12 PM.")
        );
        let records = dispatcher.store.read_task(&task.id, 0, None).unwrap();
        let done: Value = records
            .iter()
            .filter_map(|r| serde_json::from_str(r.content.get()).ok())
            .find(|v: &Value| v["type"] == "worker_done")
            .unwrap();
        assert_eq!(
            done["diagnostic_tail"],
            "Pi Worker failed: You've hit your usage limit. Try again at 10:12 PM."
        );
        let cooldowns = dispatcher.store.active_agent_cooldowns().unwrap();
        assert!(cooldowns.contains_key("codex"));
        let inbox = dispatcher.store.inbox(&project.id, &bot.id, false).unwrap();
        assert_eq!(inbox.len(), 1);
        assert!(inbox[0].summary.contains("quota cooldown: codex"));

        // Case 2: Clean exit without report settles Empty and persists diagnostic_tail before rm.
        let empty_worker = dispatcher
            .store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["pi".into()],
                cwd: dir.path().display().to_string(),
                prompt: "check".into(),
                caller_project_id: None,
                caller_task_id: None,
                caller_bot_id: None,
                idempotency_key: "diag-empty-1".into(),
            })
            .unwrap();
        assert!(dispatcher
            .store
            .claim_worker_launch(&empty_worker.id)
            .unwrap());
        dispatcher
            .store
            .set_worker_running(&empty_worker.id, Some("t-diag"), Some(0), 1_000)
            .unwrap();
        let empty_dispatcher = Dispatcher {
            store: Store::open_or_init(dir.path()).unwrap(),
            runtime: ExitDiagRuntime {
                exit_code: Some(0),
                tail_text: "exited without report\n\n".into(),
                events: RefCell::new(Vec::new()),
            },
        };
        empty_dispatcher.pump(&mut WorkerPump::default()).unwrap();
        assert_eq!(
            empty_dispatcher.runtime.events.borrow().as_slice(),
            ["diagnostic_tail", "remove_worker"]
        );
        let empty_settled = empty_dispatcher
            .store
            .get_worker(&empty_worker.id)
            .unwrap()
            .unwrap();
        assert_eq!(empty_settled.state, WorkerState::Empty);
        assert_eq!(
            empty_settled.diagnostic_tail.as_deref(),
            Some("exited without report")
        );
    }

    #[test]
    fn interactive_cold_start_caps_concurrent_launching_and_accepts_done_state() {
        struct StaggerRuntime {
            launched: RefCell<Vec<String>>,
            submitted: RefCell<Vec<String>>,
            ready_address: RefCell<Option<String>>,
        }
        impl WorkerRuntime for StaggerRuntime {
            fn subscribe_worker_events(&self, _: &Value) -> Result<Option<WorkerSubscription>> {
                Ok(None)
            }
            fn launch_worker(
                &self,
                launch: &WorkerLaunch,
            ) -> std::result::Result<WorkerReceipt, WorkerLaunchFailure> {
                let addr = format!("t-{}", self.launched.borrow().len() + 1);
                self.launched.borrow_mut().push(launch.worker_id.clone());
                Ok(WorkerReceipt {
                    address: addr,
                    baseline_turn: Some(0),
                })
            }
            fn facts(&self, address: &str, _: &str, _: &str) -> Result<WorkerFacts> {
                let state = if self.ready_address.borrow().as_deref() == Some(address) {
                    "done"
                } else {
                    "unknown"
                };
                Ok(WorkerFacts::Live {
                    address: address.to_owned(),
                    state: state.into(),
                    activity: None,
                    turn: Some(0),
                })
            }
            fn submit_worker(&self, address: &str, _: &str) -> Result<PromptResult> {
                self.submitted.borrow_mut().push(address.to_owned());
                Ok(PromptResult::Accepted { turn: Some(1) })
            }
            fn diagnostic_tail(&self, _: &str) -> Result<Option<String>> {
                Ok(None)
            }
            fn stop_worker(&self, _: &str) -> Result<()> {
                Ok(())
            }
            fn remove_worker(&self, _: &str) -> Result<()> {
                Ok(())
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        store.allow_all_worker_commands_for_tests();
        let project = store.create_project("Ops", &[]).unwrap();
        let task = store.create_task(&project.id, "Batch", "", &[]).unwrap();
        let mut ids = Vec::new();
        for i in 0..5 {
            let w = store
                .spawn_worker(&WorkerSpawn {
                    task: task.id.clone(),
                    command: vec!["codex".into()],
                    cwd: dir.path().display().to_string(),
                    prompt: format!("job {i}"),
                    caller_project_id: None,
                    caller_task_id: None,
                    caller_bot_id: None,
                    idempotency_key: format!("batch-{i}"),
                })
                .unwrap();
            ids.push(w.id);
        }

        let dispatcher = Dispatcher {
            store,
            runtime: StaggerRuntime {
                launched: RefCell::new(Vec::new()),
                submitted: RefCell::new(Vec::new()),
                ready_address: RefCell::new(None),
            },
        };
        let mut pump = WorkerPump::default();

        // First tick launches at most MAX_CONCURRENT_LAUNCHING (2) interactive Workers.
        dispatcher.pump(&mut pump).unwrap();
        assert_eq!(
            dispatcher.runtime.launched.borrow().len(),
            MAX_CONCURRENT_LAUNCHING
        );
        let states: Vec<WorkerState> = ids
            .iter()
            .map(|id| dispatcher.store.get_worker(id).unwrap().unwrap().state)
            .collect();
        assert_eq!(
            states
                .iter()
                .filter(|s| **s == WorkerState::Launching)
                .count(),
            2
        );
        assert_eq!(
            states
                .iter()
                .filter(|s| **s == WorkerState::Pending)
                .count(),
            3
        );

        // Second tick with both still launching must not launch a 3rd.
        dispatcher.pump(&mut pump).unwrap();
        assert_eq!(dispatcher.runtime.launched.borrow().len(), 2);

        // Once t-1 reports `done`, advance_launch submits its prompt (moving it to Running),
        // freeing a launching slot on the next tick for the 3rd Worker.
        *dispatcher.runtime.ready_address.borrow_mut() = Some("t-1".into());
        dispatcher.pump(&mut pump).unwrap();
        assert_eq!(dispatcher.runtime.submitted.borrow().as_slice(), ["t-1"]);
        assert_eq!(
            dispatcher.store.get_worker(&ids[0]).unwrap().unwrap().state,
            WorkerState::Running
        );

        *dispatcher.runtime.ready_address.borrow_mut() = None;
        dispatcher.pump(&mut pump).unwrap();
        assert_eq!(dispatcher.runtime.launched.borrow().len(), 3);
    }

    #[test]
    fn self_canceled_worker_suppresses_redundant_bot_wakeup_while_owner_stop_still_wakes() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        store.allow_all_worker_commands_for_tests();
        let bot = store.create_bot("Lead", &["pi".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        let task = store.create_task(&project.id, "Cancel", "", &[]).unwrap();

        let self_stopped = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["codex".into()],
                cwd: dir.path().display().to_string(),
                prompt: "self stop".into(),
                caller_project_id: Some(project.id.clone()),
                caller_task_id: None,
                caller_bot_id: Some(bot.id.clone()),
                idempotency_key: "self-stop-1".into(),
            })
            .unwrap();
        store
            .stop_worker_as(&self_stopped.id, "switching agent", &bot.id)
            .unwrap();
        store
            .settle_worker(&self_stopped.id, WorkerState::Canceled, None, None, None)
            .unwrap();
        assert!(store.inbox(&project.id, &bot.id, false).unwrap().is_empty());

        let records = store.read_task(&task.id, 0, None).unwrap();
        let self_done: Value = records
            .iter()
            .filter_map(|r| serde_json::from_str(r.content.get()).ok())
            .find(|v: &Value| v["type"] == "worker_done" && v["worker_id"] == self_stopped.id)
            .unwrap();
        assert_eq!(self_done["notify_suppressed"], "self_canceled");
        assert!(self_done.get("woke").is_none());

        // Owner stopping a Bot's Worker still wakes the Bot.
        let owner_stopped = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["codex".into()],
                cwd: dir.path().display().to_string(),
                prompt: "owner stop".into(),
                caller_project_id: Some(project.id.clone()),
                caller_task_id: None,
                caller_bot_id: Some(bot.id.clone()),
                idempotency_key: "owner-stop-1".into(),
            })
            .unwrap();
        store
            .stop_worker_as(
                &owner_stopped.id,
                "owner canceled",
                crate::core::OWNER_AUTHOR,
            )
            .unwrap();
        store
            .settle_worker(&owner_stopped.id, WorkerState::Canceled, None, None, None)
            .unwrap();
        let inbox = store.inbox(&project.id, &bot.id, false).unwrap();
        assert_eq!(inbox.len(), 1);
        assert_eq!(inbox[0].ref_id, owner_stopped.id);
    }
}
