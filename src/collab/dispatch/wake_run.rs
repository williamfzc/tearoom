//! The watched side of a wake command's lifecycle
//! (docs/architecture/wakes.md): the command is watched until it ends or is
//! killed — every action going to the terminal observed, by its address —
//! and a stop past `timeout_secs` is persisted before the kill. What an
//! observed end deserves lives in `wake_settle.rs`; the launch in
//! `wake_launch.rs`; the row-driven cleanup in `wake_reconcile.rs`.

use super::super::wake_records::{OpenWake, WakeOutcome};
use super::super::wakes::{WakeClause, WakeNotify};
use super::wake_runtime::{
    resolve_cwd, wake_terminal_name, worker_prompt_with_precheck, WakeProc, WakeTermFacts,
};
use super::wake_sync::{Ended, Running, WakeScheduler};
use crate::core::{AppendRequest, RUNTIME_AUTHOR};
use crate::store::{workers::WorkerSpawn, Store};
use anyhow::{Context, Result};
use chrono::{DateTime, FixedOffset, Utc};

/// One due occurrence the scheduler chose to run or fire.
pub(super) struct Due {
    pub(super) occurrence: u64,
    pub(super) scheduled_for: DateTime<FixedOffset>,
    pub(super) recipients: Vec<String>,
    pub(super) now_ms: u64,
}

/// What one wake's tick needs, built by `evaluate_project`.
pub(super) struct TickCtx<'a> {
    pub(super) project_id: &'a str,
    pub(super) seq: u64,
    pub(super) clause: &'a WakeClause,
    pub(super) recipients: Vec<String>,
    /// How many commands of this Project are out; a due one over the cap waits.
    pub(super) busy: usize,
    pub(super) now: DateTime<Utc>,
    pub(super) now_ms: u64,
}

/// The outcome of watching one running command.
pub(super) enum Watched {
    /// Still running; the policy handles its due occurrences.
    Live,
    /// Settled: the bool says whether the wake stays open.
    Settled(bool),
}

/// The terminal that exactly matches this occurrence, by its labels, from
/// one list — the second look when a name resolves to someone else: the
/// name is only an index, the labels are the identity.
pub(super) fn observed_by_labels(
    proc: &impl WakeProc,
    project_id: &str,
    seq: u64,
    occurrence: u64,
) -> Result<Option<WakeTermFacts>> {
    Ok(proc
        .wake_terminals()?
        .into_iter()
        .find(|term| term.matches_occurrence(project_id, seq, occurrence)))
}

impl WakeScheduler {
    /// Watches the running command: a finished exit settles the occurrence,
    /// a missing one as lost, a live one past `timeout_secs` dies. A
    /// terminal counts only when its labels match the run — the name is
    /// per occurrence now, but a row written under the earlier per-wake
    /// naming can resolve to another occurrence's terminal, in which case
    /// the exact labels are consulted before this round is declared
    /// unobserved, and a finished leftover of another occurrence is removed.
    pub(super) fn watch(
        &mut self,
        store: &Store,
        proc: &impl WakeProc,
        project_id: &str,
        seq: u64,
        run: Running,
        ctx: &TickCtx,
    ) -> Result<Watched> {
        // The row's name is the one its launch used, whatever naming wrote it.
        let name = match store.unfinished_wake_run(project_id, seq)? {
            Some(row) if row.occurrence == run.occurrence => row.name,
            _ => wake_terminal_name(store.root(), project_id, seq, run.occurrence)?,
        };
        let found = proc.facts(&name)?;
        let mine = found
            .as_ref()
            .filter(|facts| facts.matches_occurrence(project_id, seq, run.occurrence));
        // The name resolves to another occurrence's terminal: the exact
        // labels decide whether this round was observed at all, and a
        // finished leftover of that occurrence is removed.
        if mine.is_none() && found.is_some() {
            if let Some(stale) = found.as_ref().filter(|facts| !facts.live) {
                let _ = proc.remove(stale);
            }
        }
        let other = mine.is_none() && found.is_some();
        let facts = if other {
            observed_by_labels(proc, project_id, seq, run.occurrence)?
        } else {
            found.filter(|facts| facts.matches_occurrence(project_id, seq, run.occurrence))
        };
        let Some(facts) = facts else {
            let ended = Ended {
                run,
                exit_code: None,
                signal: None,
                reason: None,
                finish_observed: false,
                finished_ms: ctx.now_ms,
                timed_out: run.timed_out,
                output: None,
            };
            return Ok(Watched::Settled(self.settle(
                store,
                project_id,
                seq,
                ended,
                &ctx.recipients,
            )?));
        };
        if facts.live {
            self.timeout_if_due(store, proc, run, ctx, &facts)?;
            return Ok(Watched::Live);
        }
        // Finished: read the exit and settle what it deserves. The terminal
        // goes only once the occurrence is settled, so a firing that failed
        // to be appended is retried next tick with its exit still readable.
        let ended = Ended {
            run,
            exit_code: facts.exit_code,
            signal: facts.signal.map(i64::from),
            reason: facts.reason.clone(),
            finish_observed: facts.finished_ms.is_some(),
            finished_ms: facts.finished_ms.unwrap_or(ctx.now_ms),
            timed_out: run.timed_out,
            output: proc.output(&facts).ok().flatten(),
        };
        let settled = self.settle(store, project_id, seq, ended, &ctx.recipients)?;
        let _ = proc.remove(&facts);
        Ok(Watched::Settled(settled))
    }

    /// Kills a command past its `timeout_secs`. The kill intent is persisted
    /// before the kill, so a crash or a failed write in between can never
    /// turn the killed run into a lost one; what the observed termination
    /// then says is settled per the timeout rule in `wake_settle.rs`, and a
    /// kill that fails or loses its reply is retried on the next tick.
    fn timeout_if_due(
        &mut self,
        store: &Store,
        proc: &impl WakeProc,
        run: Running,
        ctx: &TickCtx,
        facts: &WakeTermFacts,
    ) -> Result<()> {
        let scheduled_check = ctx.clause.trigger.is_recurring();
        let limit = ctx
            .clause
            .run
            .as_ref()
            .and_then(|run| run.effective_timeout_secs(scheduled_check));
        if !limit.is_some_and(|secs| {
            ctx.now_ms >= run.started_ms.saturating_add(secs.saturating_mul(1000))
        }) {
            return Ok(());
        }
        if !run.timed_out {
            store.mark_wake_run_timed_out(ctx.project_id, ctx.seq, run.occurrence)?;
            // The in-memory fact follows the persisted one.
            if let Some(running) = self
                .tracked_mut(ctx.project_id, ctx.seq)
                .and_then(|t| t.running.as_mut())
                .filter(|running| running.occurrence == run.occurrence)
            {
                running.timed_out = true;
            }
        }
        proc.kill(facts)
    }
}

pub(super) fn spawn_wake_worker(
    store: &Store,
    project_id: &str,
    wake: &OpenWake,
    occurrence: u64,
    outcome: &WakeOutcome,
    recipients: &[String],
    firing: AppendRequest<'_>,
) -> Result<Option<String>> {
    let spec = wake.clause.worker.as_ref().context("Wake has no Worker")?;
    let task_id = wake_worker_task(store, project_id, wake, occurrence)?;
    let cwd = spec
        .cwd
        .as_deref()
        .map(|c| resolve_cwd(store.root(), project_id, Some(&task_id), Some(c)))
        .unwrap_or_else(|| {
            store
                .get_task(&task_id)
                .ok()
                .flatten()
                .map(|task| store.task_workspace_dir(&task))
                .unwrap_or_else(|| store.task_dir(&task_id))
        });
    let prompt = match outcome.tail.as_deref().filter(|t| !t.trim().is_empty()) {
        Some(tail) => worker_prompt_with_precheck(&spec.prompt, tail),
        None => spec.prompt.clone(),
    };
    let bot = (spec.notify != WakeNotify::Never)
        .then(|| recipients.first().cloned())
        .flatten();
    let on_project = match bot.as_deref() {
        Some(bot_id) => store
            .get_project(project_id)?
            .is_some_and(|project| project.bots.iter().any(|member| member == bot_id)),
        None => false,
    };
    let on_task = wake.clause.task.is_some();
    let (caller_project_id, caller_task_id, caller_bot_id) = match (bot, on_project, on_task) {
        (Some(bot), true, _) => (Some(project_id.to_owned()), None, Some(bot)),
        (Some(bot), false, true) => (None, Some(task_id.clone()), Some(bot)),
        _ => (None, None, None),
    };
    let req = WorkerSpawn {
        task: task_id,
        command: spec.command.clone(),
        cwd: cwd.display().to_string(),
        prompt,
        caller_project_id,
        caller_task_id,
        caller_bot_id,
        idempotency_key: format!("wake-worker:{project_id}:{}:{occurrence}", wake.seq),
    };
    let spawned = store.spawn_worker_for_wake(
        &req,
        spec.notify.as_str(),
        (wake.seq, occurrence),
        project_id,
        firing,
    );
    if let Err(error) = spawned {
        // The owner may close the Task after it was selected, including
        // between the creation of a tagged Task and this transaction.
        if store
            .get_task(&req.task)?
            .is_some_and(|task| task.status.is_closed())
        {
            return Ok(Some(format!("Task {:?} is closed", req.task)));
        }
        return Err(error);
    }
    Ok(None)
}

fn wake_worker_task(store: &Store, project_id: &str, wake: &OpenWake, occ: u64) -> Result<String> {
    if let Some(task) = wake.clause.task.as_deref() {
        return Ok(store.resolve_task(task)?.id);
    }
    let tag = format!("wake-{}-{occ}", wake.seq);
    if let Some(task) = store
        .list_tasks(Some(project_id), None)?
        .into_iter()
        .find(|t| t.tags.contains(&tag))
    {
        return Ok(task.id);
    }
    let title = format!("{} (wake #{} run {occ})", wake.text, wake.seq);
    let tags = ["wake".into(), tag];
    Ok(store
        .create_task_with_author(project_id, &title, &wake.text, &tags, &[], RUNTIME_AUTHOR)?
        .id)
}
