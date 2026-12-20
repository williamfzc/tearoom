//! The reconcile over the persisted `wake_runs` rows
//! (docs/architecture/wakes.md): at start, every row is matched against the
//! runtime and the Records so no occurrence is replayed and no decided
//! firing is lost; on every tick, the cleanup pass recovers the pending
//! cleanups from the rows — an unfinished row whose wake is closed keeps
//! reconciling by its occurrence until its terminal is confirmed terminated.
//! The tracked state it reads and updates lives in `wake_sync.rs`; the
//! lifecycle it settles in `wake_run.rs`.

use super::super::wake_records::{MANUAL_OCCURRENCE_BASE, WAKE_EVENT_TYPE};
use super::wake_launch::LAUNCH_GRACE_MS;
use super::wake_runtime::{Settled, WakeEnd, WakeProc, WakeRunRow};
use super::wake_sync::{Ended, Running, WakeScheduler};
use crate::core::{Record, RUNTIME_AUTHOR};
use crate::store::Store;
use anyhow::Result;
use serde_json::Value;
use std::collections::BTreeSet;

impl WakeScheduler {
    /// The cleanup pass over the durable rows, run on every tick: an
    /// unfinished row whose wake is no longer tracked is a **pending
    /// cleanup** — the wake left the projection, its `until` passed, or its
    /// Project is gone — and the row carries the responsibility. The terminal
    /// is trusted only when its labels match the row; not found means the
    /// cleanup is complete only after the launch grace, since an
    /// unconfirmed launch's terminal may still appear; live means kill, with
    /// a kill that fails or loses its reply retried on the next tick;
    /// finished means the row settles from its facts, no firing, and the
    /// terminal goes. Every unfinished row — watched or pending — marks the
    /// service as holding in-flight work; a Project whose evaluation failed
    /// this tick keeps its rows for a tick that can see its projection, and
    /// a failing lookup is kept for the error report while the pass goes on.
    pub(super) fn cleanup_closed(
        &mut self,
        store: &Store,
        proc: &impl WakeProc,
        now_ms: u64,
        failed: &BTreeSet<String>,
    ) -> Result<()> {
        let mut first = None;
        for row in store.unfinished_wake_runs()? {
            if failed.contains(&row.project_id)
                || self.tracked(&row.project_id, row.wake_seq).is_some()
            {
                continue; // an open wake's row is watched, not cleaned up
            }
            let found = match proc.facts(&row.name) {
                Ok(found) => found,
                Err(error) => {
                    if crate::hc::is_hc_unreachable(&error) {
                        return Err(error);
                    }
                    first.get_or_insert(error);
                    continue;
                }
            };
            if let Some(stale) = found
                .as_ref()
                .filter(|facts| !facts.matches(&row))
                .filter(|facts| !facts.live)
            {
                // A finished terminal of another occurrence at the reused
                // name is removed; it is not this row's command.
                let _ = proc.remove(stale);
            }
            let Some(facts) = found.filter(|facts| facts.matches(&row)) else {
                if now_ms.saturating_sub(row.started_ms) < LAUNCH_GRACE_MS {
                    continue; // the launch result may still be in flight
                }
                self.finish_cleanup(store, proc, &row, now_ms, None)?;
                continue;
            };
            if facts.live {
                // Stop the command; its finish is observed on a later tick.
                let _ = proc.kill(&facts);
                continue;
            }
            self.finish_cleanup(store, proc, &row, now_ms, Some(&facts))?;
        }
        // In-flight work is what the rows say at the end of the pass: a row
        // finished here no longer holds the service; one whose lookup or
        // stop failed still does.
        self.rows_outstanding = store.has_unfinished_wake_run()?;
        first.map_or(Ok(()), Err)
    }

    /// Completes a pending cleanup: the row is finished `skipped` — the wake
    /// is closed, no firing can follow — from the terminal's exit facts when
    /// there are any, and the terminal is removed.
    fn finish_cleanup(
        &mut self,
        store: &Store,
        proc: &impl WakeProc,
        row: &WakeRunRow,
        now_ms: u64,
        facts: Option<&super::wake_runtime::WakeTermFacts>,
    ) -> Result<()> {
        store.finish_wake_run(
            &row.project_id,
            row.wake_seq,
            row.occurrence,
            WakeEnd {
                finished_ms: facts.and_then(|facts| facts.finished_ms).or(Some(now_ms)),
                exit_code: facts.and_then(|facts| facts.exit_code),
                signal: facts.and_then(|facts| facts.signal).map(i64::from),
                timed_out: row.timed_out,
                settled: Settled::Skipped,
            },
        )?;
        if let Some(facts) = facts {
            let _ = proc.remove(facts);
        }
        Ok(())
    }

    /// Reconcile tracked rows from firing and terminal facts. Adopt live
    /// terminals, settle finished ones, and leave missing launches to `follow`.
    /// The cleanup pass owns rows whose wakes are no longer tracked.
    pub(super) fn reconcile_runs(
        &mut self,
        store: &Store,
        proc: &impl WakeProc,
        now_ms: u64,
    ) -> Result<()> {
        let terms = proc.wake_terminals()?;
        for row in store.list_wake_runs(None)? {
            let Some(t) = self.tracked(&row.project_id, row.wake_seq) else {
                continue; // pending cleanup: left to the pass on every tick
            };
            let fired = self
                .cached(&row.project_id)
                .iter()
                .any(|record| firing_occurrence(record, row.wake_seq) == Some(row.occurrence));
            if fired {
                if row.settled.is_none() {
                    store.finish_wake_run(
                        &row.project_id,
                        row.wake_seq,
                        row.occurrence,
                        WakeEnd {
                            // A settled row is always finished: the launch
                            // whose answer is owed is an unsettled one, so a
                            // crash between the firing and the finish is
                            // closed here rather than judged anew.
                            finished_ms: row.finished_ms.or(Some(now_ms)),
                            exit_code: row.exit_code,
                            signal: row.signal,
                            timed_out: row.timed_out,
                            settled: Settled::Fired,
                        },
                    )?;
                }
                let running = t.running;
                self.advance(
                    store,
                    &row.project_id,
                    row.wake_seq,
                    row.occurrence,
                    running,
                )?;
                continue;
            }
            if row.settled.is_some() {
                let running = t.running;
                self.advance(
                    store,
                    &row.project_id,
                    row.wake_seq,
                    row.occurrence,
                    running,
                )?;
                continue; // history: the decision is already persisted
            }
            let term = terms.iter().find(|term| term.matches(&row));
            if term.is_some_and(|term| term.live) {
                if let Some(t) = self.tracked_mut(&row.project_id, row.wake_seq) {
                    t.running = Some(Running {
                        occurrence: row.occurrence,
                        started_ms: row.started_ms,
                        timed_out: row.timed_out,
                    });
                }
                continue; // adopt: watch again
            }
            let Some(finished_ms) = row.finished_ms.or(term.and_then(|term| term.finished_ms))
            else {
                continue; // unfinished with no terminal: `follow` takes it
            };
            let output = term.and_then(|term| proc.output(term).ok().flatten());
            let roster = store
                .get_project(&row.project_id)?
                .map(|project| project.bots)
                .unwrap_or_default();
            let ended = Ended {
                run: Running {
                    occurrence: row.occurrence,
                    started_ms: row.started_ms,
                    timed_out: row.timed_out,
                },
                exit_code: row.exit_code.or(term.and_then(|term| term.exit_code)),
                signal: row
                    .signal
                    .or(term.and_then(|term| term.signal).map(i64::from)),
                reason: term.and_then(|term| term.reason.clone()),
                finish_observed: true,
                finished_ms,
                timed_out: row.timed_out,
                output,
            };
            let recipients = t.wake.recipients(&roster);
            if !self.settle(store, &row.project_id, row.wake_seq, ended, &recipients)? {
                self.drop_wake(&row.project_id, row.wake_seq);
            }
            if let Some(term) = term {
                let _ = proc.remove(term);
            }
        }
        Ok(())
    }

    /// Reconcile persisted `wake_runs` after an `hc` restart without
    /// evaluating or launching any new due occurrences.
    pub fn reconcile(
        &mut self,
        store: &Store,
        proc: &impl WakeProc,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Result<()> {
        let now_ms = now.timestamp_millis() as u64;
        self.reset();
        let res = (|| -> Result<()> {
            for (project_id, seq) in self.sync_projects(store, now)? {
                self.drop_wake(&project_id, seq);
            }
            self.reconcile_runs(store, proc, now_ms)?;
            self.synced = Some(store.root().to_path_buf());
            Ok(())
        })();
        if res.is_err() {
            self.reset();
        }
        res
    }
}

/// How far a newly tracked wake has run, from the Store's progress line, its
/// highest launch row, and the highest trusted firing in the Records — that
/// is what stops a replay after a roster change from appending different
/// `mentions` under a key that already fired.
pub(super) fn start_attempted(
    store: &Store,
    records: &[Record],
    project_id: &str,
    wake_seq: u64,
) -> Result<u64> {
    let from_rows = store
        .list_wake_runs(Some(project_id))?
        .iter()
        .filter(|row| row.wake_seq == wake_seq && row.occurrence < MANUAL_OCCURRENCE_BASE)
        .map(|row| row.occurrence)
        .max()
        .unwrap_or(0);
    let from_firings = records
        .iter()
        .filter_map(|record| firing_occurrence(record, wake_seq))
        .filter(|occurrence| *occurrence < MANUAL_OCCURRENCE_BASE)
        .max()
        .unwrap_or(0);
    // Older versions could persist a manual trigger as scheduled progress.
    let progress = store.wake_attempted(project_id, wake_seq)?;
    let scheduled = if progress < MANUAL_OCCURRENCE_BASE {
        progress
    } else {
        0
    };
    let scheduled = scheduled.max(from_rows).max(from_firings);
    if progress >= MANUAL_OCCURRENCE_BASE {
        store.repair_wake_attempted(project_id, wake_seq, progress, scheduled)?;
    }
    Ok(scheduled)
}

/// The occurrence of the runtime's trusted firing of `wake_seq` in `record`,
/// if it is one; a look-alike a user wrote is not one.
pub(super) fn firing_occurrence(record: &Record, wake_seq: u64) -> Option<u64> {
    if record.author != RUNTIME_AUTHOR {
        return None;
    }
    serde_json::from_str::<Value>(record.content.get())
        .map(|value| {
            (value["type"] == WAKE_EVENT_TYPE
                && value["source_seq"] == wake_seq
                && value["wake_event"]["occurrence"].is_u64())
            .then(|| value["wake_event"]["occurrence"].as_u64())
            .flatten()
        })
        .unwrap_or(None)
}
