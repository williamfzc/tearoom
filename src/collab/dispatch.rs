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
        let launch = WorkerLaunch {
            worker_id: worker.id.clone(),
            task_id: worker.task_id.clone(),
            panel: worker.panel.clone(),
            command: worker.command.clone(),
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
                turn,
            } => {
                if worker.hc_address.is_none() {
                    self.store.bind_worker_launch(&worker.id, &address, None)?;
                }
                if state == "idle" {
                    return self.submit(worker, &address, turn, events);
                }
                if !matches!(state.as_str(), "blocked" | "error") && start_timeout(worker) {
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
        self.store.set_worker_running(
            &worker.id,
            Some(address),
            Some(baseline),
            chrono::Utc::now().timestamp_millis(),
        )?;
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

    fn advance_running(&self, worker: &Worker, events: &WorkerPump) -> Result<()> {
        let Some(address) = worker.hc_address.as_deref() else {
            return self.settle(worker, WorkerState::Lost, None, None, None);
        };
        match self.runtime.facts(address, &worker.id, &worker.task_id)? {
            WorkerFacts::Live { state, .. }
                if matches!(state.as_str(), "idle" | "done")
                    && (events.clean_end(address)
                        || events.report_settles(address, worker.result_seq.is_some())) =>
            {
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
                if !matches!(state.as_str(), "working" | "blocked" | "error")
                    && !events.observed_working(address)
                    && start_timeout(worker) =>
            {
                self.settle(worker, WorkerState::Unconfirmed, None, None, None)
            }
            WorkerFacts::Live { .. } => Ok(()),
            WorkerFacts::Finished {
                exit_code, signal, ..
            } => self.settle_exit(worker, address, exit_code, signal),
            WorkerFacts::Missing => self.settle(worker, WorkerState::Lost, None, None, None),
        }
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
        "You are a one-shot Tearoom Worker. Nobody reads this terminal. Use `\"$TEAROOM_CLI\"` for all Tearoom commands. Report via `\"$TEAROOM_CLI\" worker report --text \"...\"` and end your turn.\nTask #{} ({}). Read its brief and files with Tearoom CLI.\n\nCaller task content follows.\n{}",
        task.number, task.id, brief,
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
