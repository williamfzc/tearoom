//! What one observed end deserves and how it persists
//! (docs/architecture/wakes.md): the firing is appended before the row is
//! finished, and the row is finished before the occurrence counts as
//! attempted — so a crash between the steps replays the same decision from
//! the row. An occurrence is a timeout by time — its finish observed after
//! start plus its effective timeout — on every settlement path; the stop bit
//! says only whether a stop was requested, and nothing but hc's reason
//! attributes an end to it. The watched side lives in `wake_run.rs`; the
//! launch in `wake_launch.rs`.

use super::super::wake_records::{OpenWake, WakeEnding, WakeLife, MANUAL_OCCURRENCE_BASE};
use super::super::wakes::{WakeClause, WakeGate};
use super::wake_runtime::{fire, outcome, tail_lines, Settled, WakeEnd};
use super::wake_sync::{Ended, WakeScheduler};
use crate::store::Store;
use anyhow::Result;
use chrono::{DateTime, FixedOffset};

/// What a settlement needs about the plan beyond the observed end: the wake
/// and its clause, when the occurrence was scheduled, and the output tail.
struct Scheduled<'a> {
    wake: &'a OpenWake,
    clause: &'a WakeClause,
    scheduled_for: DateTime<FixedOffset>,
    tail: Option<String>,
}

/// The persisted form of one observed end, with the decision it settled on.
fn wake_end(ended: &Ended, settled: Settled) -> WakeEnd {
    WakeEnd {
        finished_ms: Some(ended.finished_ms),
        exit_code: ended.exit_code,
        signal: ended.signal,
        timed_out: ended.timed_out,
        settled,
    }
}

/// Whether the end carries no usable termination evidence: no exit code and
/// nothing recorded a kill — a stop intent alone never upgrades it.
fn lost(ended: &Ended) -> bool {
    ended.exit_code.is_none() && ended.signal.is_none() && ended.reason.as_deref() != Some("killed")
}

/// The status an occurrence observed past its timeout due time deserves,
/// worded from the termination evidence: nothing but hc's `killed` reason,
/// beside a requested stop, attributes the end to the stop; a signal is
/// reported as observed evidence without attribution; a natural exit keeps
/// its text; and an end whose time hc could not say is said to be unknown.
fn timeout_status(ended: &Ended) -> String {
    let attributed_kill = ended.timed_out && ended.reason.as_deref() == Some("killed");
    match ended.exit_code {
        _ if attributed_kill => "killed (timeout)".to_owned(),
        Some(code) => format!(
            "exited {code} after {}, past the timeout",
            super::super::wake_records::format_hms(
                ended.finished_ms.saturating_sub(ended.run.started_ms)
            )
        ),
        None if ended.signal.is_some() => {
            format!("ended by signal {} past the timeout", ended.signal.unwrap())
        }
        None if ended.timed_out => {
            "a stop was requested at the timeout; how it ended is unconfirmed".to_owned()
        }
        None if ended.finish_observed => {
            "ended past the timeout without a reported exit".to_owned()
        }
        None => "the timeout passed; when or how it ended is unknown".to_owned(),
    }
}

impl WakeScheduler {
    /// Decides what one observed end deserves, then persists in this order:
    /// the firing is appended before the row is finished, and the row is
    /// finished before the occurrence counts as attempted — so a crash
    /// between the steps replays the same decision from the row.
    ///
    /// The one ending rule at expiry, for tick and restart alike: a command
    /// that ended after `until` — or whose end time is unknown — yields the
    /// deadline; one that ended at or before `until` yields its own outcome.
    pub(super) fn settle(
        &mut self,
        store: &Store,
        project_id: &str,
        seq: u64,
        ended: Ended,
        recipients: &[String],
    ) -> Result<bool> {
        let Some(t) = self.tracked(project_id, seq) else {
            // The wake closed while the command was out: no firing can follow.
            store.finish_wake_run(
                project_id,
                seq,
                ended.run.occurrence,
                wake_end(&ended, Settled::Skipped),
            )?;
            return Ok(false);
        };
        let wake = t.wake.clone();
        let clause = wake.clause.clone();
        let written_at = t.written_at;
        let manual_at = i64::try_from(ended.run.started_ms)
            .ok()
            .and_then(DateTime::from_timestamp_millis)
            .map_or(written_at, |at| at.fixed_offset());
        let scheduled_for = clause.occurrence_or(written_at, ended.run.occurrence, manual_at);
        let tail = ended
            .output
            .as_deref()
            .map(|out| tail_lines(out, super::wake_runtime::FIRING_TAIL_LINES));
        let scheduled = Scheduled {
            wake: &wake,
            clause: &clause,
            scheduled_for,
            tail,
        };
        if clause
            .until
            .is_some_and(|until| ended.finished_ms > until.timestamp_millis() as u64)
        {
            return self.settle_deadline(store, project_id, seq, &scheduled, &ended, recipients);
        }
        // Compare observed finish against persisted start + timeout across all
        // settlement paths; an unstarted/missing terminal stays lost.
        let scheduled_check = clause.trigger.is_recurring();
        let timeout_due = clause
            .run
            .as_ref()
            .and_then(|run| run.effective_timeout_secs(scheduled_check))
            .map(|secs| {
                ended
                    .run
                    .started_ms
                    .saturating_add(secs.saturating_mul(1000))
            });
        let running_at_due = ended.finish_observed || ended.timed_out;
        if running_at_due && timeout_due.is_some_and(|due| ended.finished_ms > due) {
            return self.settle_timeout(store, project_id, seq, &scheduled, &ended, recipients);
        }
        let duration = ended.finished_ms.saturating_sub(ended.run.started_ms);
        // The exit gate applies whenever the clause has a `when` — a
        // recurring check with `once` is a wait and is still gated. A lost
        // run has no exit to match, so it fires as lost instead of skipping.
        let matched = match clause.when {
            Some(WakeGate::Success) => ended.exit_code == Some(0),
            Some(WakeGate::Failure) => ended.exit_code.is_some_and(|code| code != 0),
            None => true,
        };
        if !lost(&ended) && !matched {
            store.finish_wake_run(
                project_id,
                seq,
                ended.run.occurrence,
                wake_end(&ended, Settled::Skipped),
            )?;
            self.finish_occurrence(store, project_id, seq, ended.run.occurrence)?;
            return Ok(true); // the run fired nothing: a routine stays open
        }
        let outcome = outcome(
            WakeEnding::Fired,
            scheduled_for,
            ended.exit_code,
            None,
            (!lost(&ended)).then_some(duration),
            scheduled.tail.clone(),
        );
        fire(
            store,
            project_id,
            &wake,
            ended.run.occurrence,
            &outcome,
            recipients,
        )?;
        store.finish_wake_run(
            project_id,
            seq,
            ended.run.occurrence,
            wake_end(&ended, Settled::Fired),
        )?;
        self.finish_occurrence(store, project_id, seq, ended.run.occurrence)?;
        Ok(clause.life() != WakeLife::Wait)
    }

    fn finish_occurrence(
        &mut self,
        store: &Store,
        project_id: &str,
        seq: u64,
        occurrence: u64,
    ) -> Result<()> {
        if occurrence >= MANUAL_OCCURRENCE_BASE {
            if let Some(t) = self.tracked_mut(project_id, seq) {
                t.running = None;
            }
            return Ok(());
        }
        self.advance(store, project_id, seq, occurrence, None)
    }

    /// The settlement of an occurrence observed past its timeout due time.
    /// The status is the evidence's, computed by `timeout_status` — the stop
    /// bit only says a stop was requested. A wait fires its word; a gated
    /// routine fires nothing, the check never having completed.
    fn settle_timeout(
        &mut self,
        store: &Store,
        project_id: &str,
        seq: u64,
        scheduled: &Scheduled<'_>,
        ended: &Ended,
        recipients: &[String],
    ) -> Result<bool> {
        let duration = ended.finished_ms.saturating_sub(ended.run.started_ms);
        let mut timeout = outcome(
            WakeEnding::Fired,
            scheduled.scheduled_for,
            ended.exit_code,
            None,
            (!lost(ended)).then_some(duration),
            scheduled.tail.clone(),
        );
        timeout.timeout_status = Some(timeout_status(ended));
        if scheduled.clause.life() == WakeLife::Wait {
            fire(
                store,
                project_id,
                scheduled.wake,
                ended.run.occurrence,
                &timeout,
                recipients,
            )?;
            store.finish_wake_run(
                project_id,
                seq,
                ended.run.occurrence,
                wake_end(ended, Settled::Fired),
            )?;
            self.advance(store, project_id, seq, ended.run.occurrence, None)?;
            return Ok(false); // the wait closed on its firing
        }
        store.finish_wake_run(
            project_id,
            seq,
            ended.run.occurrence,
            wake_end(ended, Settled::Skipped),
        )?;
        self.advance(store, project_id, seq, ended.run.occurrence, None)?;
        Ok(true) // a routine's stopped check fired nothing: it stays open
    }

    /// The expiry settlement, shared by tick and restart: a wait's final
    /// `deadline` word — reporting the exit only when one was observed — a
    /// routine's silent skip. The firing goes out before the row is finished,
    /// as every settlement does; the caller stops the command and closes.
    fn settle_deadline(
        &mut self,
        store: &Store,
        project_id: &str,
        seq: u64,
        scheduled: &Scheduled<'_>,
        ended: &Ended,
        recipients: &[String],
    ) -> Result<bool> {
        let occurrence = ended.run.occurrence;
        if scheduled.clause.life() == WakeLife::Wait {
            let outcome = outcome(
                WakeEnding::Deadline,
                scheduled.scheduled_for,
                ended.exit_code,
                Some("deadline".into()),
                None,
                scheduled.tail.clone(),
            );
            fire(
                store,
                project_id,
                scheduled.wake,
                occurrence,
                &outcome,
                recipients,
            )?;
            store.finish_wake_run(project_id, seq, occurrence, wake_end(ended, Settled::Fired))?;
            self.advance(store, project_id, seq, occurrence, None)?;
            return Ok(false); // the wait closed on its firing
        }
        store.finish_wake_run(
            project_id,
            seq,
            occurrence,
            wake_end(ended, Settled::Skipped),
        )?;
        self.advance(store, project_id, seq, occurrence, None)?;
        Ok(true) // a routine is closed by the deadline itself, silently
    }
}

#[cfg(test)]
mod tests {
    use super::super::wake_sync::Running;
    use super::*;

    fn ended(
        started_ms: u64,
        finished_ms: u64,
        finish_observed: bool,
        exit_code: Option<i64>,
        signal: Option<i64>,
        reason: Option<&str>,
        timed_out: bool,
    ) -> Ended {
        Ended {
            run: Running {
                occurrence: 1,
                started_ms,
                timed_out,
            },
            exit_code,
            signal,
            reason: reason.map(str::to_owned),
            finish_observed,
            finished_ms,
            timed_out,
            output: None,
        }
    }

    #[test]
    fn the_timeout_status_is_the_evidences_and_never_the_intent_alone() {
        // Our stop was requested and hc's reason says it landed.
        assert_eq!(
            timeout_status(&ended(
                1_000,
                3_000,
                true,
                None,
                Some(9),
                Some("killed"),
                true
            )),
            "killed (timeout)"
        );
        // A natural exit keeps its text, whatever the bit says.
        assert_eq!(
            timeout_status(&ended(
                1_000,
                3_000,
                true,
                Some(0),
                None,
                Some("exited"),
                true
            )),
            "exited 0 after 00:00:02, past the timeout"
        );
        assert_eq!(
            timeout_status(&ended(
                1_000,
                3_000,
                true,
                Some(0),
                None,
                Some("exited"),
                false
            )),
            "exited 0 after 00:00:02, past the timeout"
        );
        // A signal with any other reason is observed, not attributed.
        assert_eq!(
            timeout_status(&ended(
                1_000,
                3_000,
                true,
                None,
                Some(15),
                Some("signaled"),
                true
            )),
            "ended by signal 15 past the timeout"
        );
        // No usable evidence: the stop is stated; without one, the end is unknown.
        assert_eq!(
            timeout_status(&ended(1_000, 4_000, false, None, None, None, true)),
            "a stop was requested at the timeout; how it ended is unconfirmed"
        );
        assert_eq!(
            timeout_status(&ended(1_000, 4_000, false, None, None, None, false)),
            "the timeout passed; when or how it ended is unknown"
        );
        assert_eq!(
            timeout_status(&ended(
                1_000,
                4_000,
                true,
                None,
                None,
                Some("host_shutdown"),
                false
            )),
            "ended past the timeout without a reported exit"
        );
    }
}
