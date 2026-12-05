//! The launch of a wake command and the answer owed to its intent row
//! (docs/architecture/wakes.md): the row is persisted before `start`; a
//! refusal is recorded on the row and then fires `failed` — a decided
//! occurrence is never resent; an unreachable hc deletes the row and fails
//! the tick; an unconfirmed one stays for [`WakeScheduler::follow`]; and a
//! replayed tick is answered for instead of launching twice. The watching
//! side of the lifecycle lives in `wake_run.rs`.

use super::super::wake_records::{OpenWake, WakeEnding, WakeLife};
use super::super::wakes::WakeRun;
use super::wake_reconcile::firing_occurrence;
use super::wake_run::{observed_by_labels, Due};
use super::wake_runtime::{
    fire, outcome, resolve_cwd, wake_labels, wake_terminal_name, LaunchFailure, Settled, WakeEnd,
    WakeLaunch, WakeProc, WakeRunRow,
};
use super::wake_sync::{Ended, Running, WakeScheduler};
use crate::store::Store;
use anyhow::{anyhow, Result};

/// How long a launch row waits for its answer before the occurrence settles
/// as lost: hc may still be starting the command it was asked to run. The
/// cleanup pass waits the same grace before calling a missing terminal gone.
pub(super) const LAUNCH_GRACE_MS: u64 = 30_000;

/// The wake's launch row that never finished and never settled, if any: the
/// occurrence whose answer [`WakeScheduler::follow`] owes.
pub(super) fn pending_launch(store: &Store, room_id: &str, seq: u64) -> Result<Option<WakeRunRow>> {
    store.unfinished_wake_run(room_id, seq)
}

impl WakeScheduler {
    /// Persists the launch intent, then starts; a refusal is recorded and
    /// fires `failed`, an unreachable hc deletes the row, and an unconfirmed
    /// one leaves the row for the reconcile — never silent, and never a
    /// blind resend.
    pub(super) fn launch(
        &mut self,
        store: &Store,
        proc: &impl WakeProc,
        room_id: &str,
        wake: &OpenWake,
        run: &WakeRun,
        due: &Due,
    ) -> Result<bool> {
        let name = wake_terminal_name(store.root(), room_id, wake.seq, due.occurrence)?;
        store.ensure_room_files_dir(room_id)?;
        let cwd = resolve_cwd(store.root(), room_id, run.cwd.as_deref());
        let row = WakeRunRow {
            room_id: room_id.to_owned(),
            wake_seq: wake.seq,
            occurrence: due.occurrence,
            name: name.clone(),
            started_ms: due.now_ms,
            finished_ms: None,
            exit_code: None,
            signal: None,
            timed_out: false,
            settled: None,
            refusal: None,
        };
        if !store.insert_wake_run(&row)? {
            // Replayed tick: this occurrence is already out; answer for it.
            return self.follow(store, proc, room_id, wake, due, &row);
        }
        let launch = WakeLaunch {
            name: name.clone(),
            argv: run.command.clone(),
            cwd: cwd.display().to_string(),
            env: vec![
                ("TEAROOM_ACTOR".into(), wake.author.clone()),
                ("TEAROOM_HOME".into(), store.root().display().to_string()),
                ("TEAROOM_ROOM".into(), room_id.to_owned()),
            ],
            labels: wake_labels(room_id, wake.seq, due.occurrence),
        };
        if !cwd.exists() {
            return self.refuse_launch(
                store,
                room_id,
                wake,
                &row,
                due,
                format!("working directory {} does not exist", cwd.display()),
            );
        }
        if let Err(failure) = proc.start(&launch) {
            return match failure {
                LaunchFailure::Refused(reason) => {
                    self.refuse_launch(store, room_id, wake, &row, due, reason)
                }
                LaunchFailure::Unreachable(reason) => {
                    // Nothing started and the request never left: the row
                    // goes with it, and the next tick launches again.
                    store.delete_wake_run(room_id, wake.seq, due.occurrence)?;
                    Err(anyhow!("wake launch unreachable: {reason}"))
                }
                LaunchFailure::Unconfirmed(reason) => {
                    // hc may have started it: the row stays for `follow` or
                    // the reconcile, and this occurrence is never resent.
                    Err(anyhow!("wake launch unconfirmed: {reason}"))
                }
            };
        }
        self.advance(
            store,
            room_id,
            wake.seq,
            due.occurrence,
            Some(Running {
                occurrence: due.occurrence,
                started_ms: due.now_ms,
                timed_out: false,
            }),
        )?;
        Ok(true)
    }

    /// Answers for an occurrence whose intent row exists but whose command
    /// the scheduler is not watching: a live terminal is adopted, a finished
    /// one settles from its facts and then goes, and a missing one is lost
    /// only once the launch grace has passed — the launch result itself may
    /// still be in flight. A terminal counts only when its labels match the
    /// row: the name is reused across a wake's occurrences.
    pub(super) fn follow(
        &mut self,
        store: &Store,
        proc: &impl WakeProc,
        room_id: &str,
        wake: &OpenWake,
        due: &Due,
        row: &WakeRunRow,
    ) -> Result<bool> {
        if let Some(reason) = row.refusal.clone() {
            // This occurrence was already decided: report the stored refusal,
            // never launch it again.
            return self.settle_refusal(store, room_id, wake, row, due, &reason);
        }
        let facts = match proc.facts(&row.name)? {
            Some(facts) if !facts.matches_occurrence(room_id, wake.seq, row.occurrence) => {
                // Another occurrence's terminal at the reused name — the
                // naming of an older row: the exact labels decide whether
                // this round was observed, and a finished leftover is removed.
                if !facts.live {
                    let _ = proc.remove(&facts);
                }
                observed_by_labels(proc, room_id, wake.seq, row.occurrence)?
            }
            facts => facts,
        };
        match facts {
            Some(facts) if facts.live => {
                self.advance(
                    store,
                    room_id,
                    wake.seq,
                    row.occurrence,
                    Some(Running {
                        occurrence: row.occurrence,
                        started_ms: row.started_ms,
                        timed_out: row.timed_out,
                    }),
                )?;
                Ok(true)
            }
            Some(facts) => {
                let ended = Ended {
                    run: Running {
                        occurrence: row.occurrence,
                        started_ms: row.started_ms,
                        timed_out: row.timed_out,
                    },
                    exit_code: facts.exit_code,
                    signal: facts.signal.map(i64::from),
                    reason: facts.reason.clone(),
                    finish_observed: facts.finished_ms.is_some(),
                    finished_ms: facts.finished_ms.unwrap_or(due.now_ms),
                    timed_out: row.timed_out,
                    output: proc.output(&facts).ok().flatten(),
                };
                let kept = self.settle(store, room_id, wake.seq, ended, &due.recipients)?;
                let _ = proc.remove(&facts);
                Ok(kept)
            }
            None => self.await_answer(store, room_id, wake, row, due),
        }
    }

    /// The no-observable-terminal answer: lost once the launch grace has
    /// passed, still pending before it.
    fn await_answer(
        &mut self,
        store: &Store,
        room_id: &str,
        wake: &OpenWake,
        row: &WakeRunRow,
        due: &Due,
    ) -> Result<bool> {
        if due.now_ms.saturating_sub(row.started_ms) < LAUNCH_GRACE_MS {
            return Ok(true); // within the launch grace: give the answer time
        }
        let ended = Ended {
            run: Running {
                occurrence: row.occurrence,
                started_ms: row.started_ms,
                timed_out: row.timed_out,
            },
            exit_code: None,
            signal: None,
            reason: None,
            finish_observed: false,
            finished_ms: due.now_ms,
            timed_out: row.timed_out,
            output: None,
        };
        self.settle(store, room_id, wake.seq, ended, &due.recipients)
    }

    /// A launch that provably started nothing: the refusal and its reason
    /// are recorded on the intent row first — once recorded, the decision
    /// survives any later failure — then the `failed` firing is appended and
    /// the row settled. A failed append propagates, the tick resets, and the
    /// next tick repeats the refusal from the row — idempotent under the
    /// occurrence's key.
    fn refuse_launch(
        &mut self,
        store: &Store,
        room_id: &str,
        wake: &OpenWake,
        row: &WakeRunRow,
        due: &Due,
        reason: String,
    ) -> Result<bool> {
        store.record_wake_run_refusal(room_id, wake.seq, due.occurrence, &reason)?;
        self.settle_refusal(store, room_id, wake, row, due, &reason)
    }

    /// Settles a refusal from its recorded reason: the `failed` firing (a
    /// replay under the key returns the existing Record), then the row is
    /// finished and the occurrence counts as attempted. A firing already in
    /// the Records is never rebuilt — under a changed roster the rebuilt
    /// body could differ under the same key — so the trusted occurrence is
    /// checked first and only the finish repeats. Reached from the tick and
    /// from the deadline path alike, before any deadline rule.
    pub(super) fn settle_refusal(
        &mut self,
        store: &Store,
        room_id: &str,
        wake: &OpenWake,
        row: &WakeRunRow,
        due: &Due,
        reason: &str,
    ) -> Result<bool> {
        let occurrence = row.occurrence;
        let committed = self
            .cached(room_id)
            .iter()
            .any(|record| firing_occurrence(record, wake.seq) == Some(occurrence));
        if !committed {
            let outcome = outcome(
                WakeEnding::Failed,
                due.scheduled_for,
                None,
                Some(reason.to_owned()),
                None,
                None,
            );
            fire(store, room_id, wake, occurrence, &outcome, &due.recipients)?;
        }
        store.finish_wake_run(
            room_id,
            wake.seq,
            occurrence,
            WakeEnd {
                finished_ms: Some(due.now_ms),
                exit_code: None,
                signal: None,
                timed_out: row.timed_out,
                settled: Settled::Fired,
            },
        )?;
        self.advance(store, room_id, wake.seq, occurrence, None)?;
        if wake.clause.life() == WakeLife::Wait {
            self.drop_wake(room_id, wake.seq);
            return Ok(false);
        }
        Ok(true)
    }
}
