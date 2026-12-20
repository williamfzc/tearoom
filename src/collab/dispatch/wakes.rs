//! The wake scheduler's tick policy (docs/architecture/wakes.md): what one
//! service tick does to a Project's open wakes — which occurrences are due, how
//! lateness, grace, overlap, the command slots, and `until` play — and the
//! firing decisions. The command lifecycle lives in `wake_run.rs`, what an
//! end deserves in `wake_settle.rs`, the tracked state and Project streams in
//! `wake_sync.rs`, the process seam and launch bookkeeping in
//! `wake_runtime.rs`, the row-driven cleanup pass in `wake_reconcile.rs`,
//! and the terminal sweep in `wake_sweep.rs`; this module sits on top.

use super::super::wake_records::{later_than_grace, WakeEnding, WakeLife, MANUAL_OCCURRENCE_BASE};
use super::wake_launch::pending_launch;
use super::wake_run::{Due, TickCtx, Watched};
use super::wake_runtime::{fire, outcome, WakeProc};
use super::wake_sync::{resolve_wake_recipients, Ended, Running, WakeScheduler};
use crate::core::Project;
use crate::store::Store;
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::collections::BTreeSet;

/// At most four wake commands run per Project; one due while four run waits for
/// a free slot on a later tick.
const PROJECT_COMMAND_SLOTS: usize = 4;

impl WakeScheduler {
    /// One service tick: build state at start, fold the pump's new Records,
    /// then evaluate the time rules for every tracked wake.
    pub fn tick(&mut self, store: &Store, proc: &impl WakeProc, now: DateTime<Utc>) -> Result<()> {
        let tick = self.tick_inner(store, proc, now);
        if tick.is_err() {
            // Memory never runs ahead of the Store: after a failed tick every
            // Project is rebuilt from the Records and `wake_runs`, as at a start.
            self.reset();
        }
        tick
    }

    fn tick_inner(
        &mut self,
        store: &Store,
        proc: &impl WakeProc,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let now_ms = now.timestamp_millis() as u64;
        let starting = self.synced.as_deref() != Some(store.root());
        if starting {
            self.reset();
        }
        for (project_id, seq) in self.sync_projects(store, now)? {
            self.drop_wake(&project_id, seq);
        }
        if starting {
            self.reconcile_runs(store, proc, now_ms)?;
            self.synced = Some(store.root().to_path_buf());
        }
        let mut failed = BTreeSet::new();
        let mut first = None;
        for project_id in self.projects.keys().cloned().collect::<Vec<_>>() {
            if let Err(error) = self.evaluate_project(store, proc, &project_id, now) {
                if crate::hc::is_hc_unreachable(&error) {
                    return Err(error);
                }
                failed.insert(project_id);
                first.get_or_insert(error);
            }
        }
        // Clean up any wake closed this tick and sweep orphan terminals.
        let cleanup = self.cleanup_closed(store, proc, now_ms, &failed);
        let sweep = if self.sweep_due(now_ms) {
            self.sweep(store, proc, now_ms, &failed)
        } else {
            Ok(())
        };
        first.or(cleanup.err()).or(sweep.err()).map_or(Ok(()), Err)
    }

    /// The time rules for one Project. A Project that has gone drops its wakes at
    /// once — their rows carry the cleanup; each remaining wake meets its
    /// deadline, its running command, and its due occurrences, in that
    /// order. A wake outlives its author: a roster change never closes one,
    /// it only makes it dormant.
    fn evaluate_project(
        &mut self,
        store: &Store,
        proc: &impl WakeProc,
        project_id: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let Some(project) = store.get_project(project_id)? else {
            for seq in self.open_seqs(project_id) {
                self.drop_wake(project_id, seq);
            }
            return Ok(());
        };
        for seq in self.open_seqs(project_id) {
            if !self.step(store, proc, &project, project_id, seq, now)? {
                self.drop_wake(project_id, seq);
            }
        }
        Ok(())
    }

    /// One tracked wake's time rules; false when it closed this tick.
    fn step(
        &mut self,
        store: &Store,
        proc: &impl WakeProc,
        project: &Project,
        project_id: &str,
        seq: u64,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let now_offset = now.fixed_offset();
        let Some(t) = self.tracked(project_id, seq) else {
            return Ok(false);
        };
        let wake = t.wake.clone();
        let written_at = t.written_at;
        let clause = wake.clause.clone();
        let wait = clause.life() == WakeLife::Wait;
        let attempted = t.attempted;
        let (recipients, dormant) = resolve_wake_recipients(store, &wake, &project.bots, wait)?;
        if let Some(t) = self.tracked_mut(project_id, seq) {
            t.dormant = dormant;
        }
        let due = clause.latest_due(written_at, attempted, now_offset);
        let busy = self
            .projects
            .get(project_id)
            .map(|wakes| wakes.iter().filter(|t| t.running.is_some()).count())
            .unwrap_or(0);
        let ctx = TickCtx {
            project_id,
            seq,
            clause: &clause,
            recipients: recipients.clone(),
            busy,
            now,
            now_ms: now.timestamp_millis() as u64,
        };
        // Deadline: nothing runs after `until`; settle any provably ended
        // command first, otherwise end waits with a deadline firing.
        if clause.until.is_some_and(|until| now_offset >= until) {
            if clause.run.is_some() {
                if let Some(row) = store.unfinished_wake_run(project_id, seq)? {
                    if let Some(reason) = row.refusal.clone() {
                        let due = Due {
                            occurrence: row.occurrence,
                            scheduled_for: clause.occurrence_or(
                                written_at,
                                row.occurrence,
                                now_offset,
                            ),
                            recipients,
                            now_ms: ctx.now_ms,
                        };
                        return self.settle_refusal(store, project_id, &wake, &row, &due, &reason);
                    }
                    if let Some(facts) = proc.facts(&row.name)? {
                        if !facts.live && facts.matches(&row) {
                            let ended = Ended {
                                finish_observed: facts.finished_ms.is_some(),
                                run: Running {
                                    occurrence: row.occurrence,
                                    started_ms: row.started_ms,
                                    timed_out: row.timed_out,
                                },
                                exit_code: facts.exit_code,
                                signal: facts.signal.map(i64::from),
                                reason: facts.reason.clone(),
                                finished_ms: facts.finished_ms.unwrap_or(ctx.now_ms),
                                timed_out: row.timed_out,
                                output: proc.output(&facts).ok().flatten(),
                            };
                            let kept = self.settle(store, project_id, seq, ended, &recipients)?;
                            let _ = proc.remove(&facts);
                            if !kept {
                                return Ok(false);
                            }
                        }
                    }
                }
            }
            if wait {
                let attempted = self.tracked(project_id, seq).map_or(0, |t| t.attempted);
                let at = clause
                    .occurrence_time(written_at, attempted + 1)
                    .unwrap_or(written_at);
                let outcome = outcome(
                    WakeEnding::Deadline,
                    at,
                    None,
                    Some("deadline".into()),
                    None,
                    None,
                );
                fire(
                    store,
                    project_id,
                    &wake,
                    attempted + 1,
                    &outcome,
                    &recipients,
                )?;
            }
            return Ok(false);
        }
        // The command out for this wake, if one is out.
        if let Some(run) = self.tracked(project_id, seq).and_then(|t| t.running) {
            return match self.watch(store, proc, project_id, seq, run, &ctx)? {
                Watched::Live => {
                    if wait {
                        return Ok(true);
                    }
                    // Overlap: an occurrence due while the command still
                    // runs skips — straight to the latest index, no loop.
                    let latest = clause
                        .latest_index(written_at, now_offset)
                        .unwrap_or(attempted);
                    let running = self.tracked(project_id, seq).and_then(|t| t.running);
                    self.advance(store, project_id, seq, latest, running)?;
                    Ok(true)
                }
                Watched::Settled(kept) => Ok(kept),
            };
        }
        // An unsettled launch left over from a lost tick or a restart. A
        // clause without a command never has a row; the query is skipped.
        if clause.run.is_some() {
            if let Some(row) = pending_launch(store, project_id, seq)? {
                let due = Due {
                    occurrence: row.occurrence,
                    scheduled_for: clause.occurrence_or(written_at, row.occurrence, now_offset),
                    recipients,
                    now_ms: ctx.now_ms,
                };
                return self.follow(store, proc, project_id, &wake, &due, &row);
            }
        }
        if let Some(&trig_seq) = wake.pending_triggers.first() {
            if !dormant {
                let occ = MANUAL_OCCURRENCE_BASE + trig_seq;
                if let Some(run) = &clause.run {
                    if ctx.busy >= PROJECT_COMMAND_SLOTS {
                        return Ok(true);
                    }
                    let due = Due {
                        occurrence: occ,
                        scheduled_for: now_offset,
                        recipients,
                        now_ms: ctx.now_ms,
                    };
                    return self.launch(store, proc, project_id, &wake, run, &due);
                }
                let out = outcome(WakeEnding::Fired, now_offset, None, None, None, None);
                fire(store, project_id, &wake, occ, &out, &recipients)?;
                if let Some(t) = self.tracked_mut(project_id, seq) {
                    t.wake.pending_triggers.retain(|&s| s != trig_seq);
                }
                return Ok(!wait);
            }
        }
        let Some((occurrence, scheduled_for)) = due else {
            return Ok(true);
        };
        if wake.paused || dormant {
            if !wait {
                self.advance(store, project_id, seq, occurrence, None)?;
            }
            return Ok(true);
        }
        if later_than_grace(scheduled_for, ctx.now) {
            if wait {
                let out = outcome(WakeEnding::Missed, scheduled_for, None, None, None, None);
                fire(store, project_id, &wake, occurrence, &out, &recipients)?;
                return Ok(false);
            }
            self.advance(store, project_id, seq, occurrence, None)?;
            return Ok(true);
        }
        let Some(run) = &clause.run else {
            let outcome = outcome(WakeEnding::Fired, scheduled_for, None, None, None, None);
            fire(store, project_id, &wake, occurrence, &outcome, &recipients)?;
            self.advance(store, project_id, seq, occurrence, None)?;
            return Ok(!wait);
        };
        if ctx.busy >= PROJECT_COMMAND_SLOTS {
            return Ok(true); // waits for a free slot
        }
        let due = Due {
            occurrence,
            scheduled_for,
            recipients,
            now_ms: ctx.now_ms,
        };
        self.launch(store, proc, project_id, &wake, run, &due)
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::wake_records::{project_open_wakes, MANUAL_OCCURRENCE_BASE};
    use super::super::mock_runtime::MockRuntime;
    use super::super::mock_wake::MockTerm;
    use super::super::wake_runtime::{wake_labels, wake_terminal_name};
    use super::*;
    use crate::core::{AppendRequest, RUNTIME_AUTHOR};
    use crate::store::wake_rows::{Settled, WakeRunRow};
    use chrono::Duration;
    use serde_json::json;

    struct Fixture {
        _dir: tempfile::TempDir,
        store: Store,
        runtime: MockRuntime,
        project: String,
        bot: String,
        scheduler: WakeScheduler,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        store.allow_all_worker_commands_for_tests();
        let bot = store.create_bot("Builder", &["pi".into()]).unwrap();
        // A second Bot keeps the Project valid when the first leaves its roster.
        let peer = store.create_bot("Peer", &["pi".into()]).unwrap();
        let project = store
            .create_project("Ops", &[bot.id.clone(), peer.id])
            .unwrap();
        let bot_id = bot.id.clone();
        Fixture {
            _dir: dir,
            store,
            runtime: MockRuntime::new(),
            project: project.id,
            bot: bot_id,
            scheduler: WakeScheduler::default(),
        }
    }

    /// The service stamps Records with its own wall clock, so test times are
    /// offsets from now; the wake under test is written at offset zero.
    fn at(offset_seconds: i64) -> DateTime<Utc> {
        Utc::now() + Duration::seconds(offset_seconds)
    }

    fn write_wake(f: &mut Fixture, mut wake: serde_json::Value) -> crate::core::Record {
        wake["to"] = json!([f.bot]);
        f.store
            .append_project(
                &f.project,
                AppendRequest {
                    author: &f.bot,
                    content: &json!({"text": "CI finished", "wake": wake}).to_string(),
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap()
    }

    fn write_record(f: &mut Fixture, content: serde_json::Value) -> crate::core::Record {
        f.store
            .append_project(
                &f.project,
                AppendRequest {
                    author: &f.bot,
                    content: &content.to_string(),
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap()
    }

    fn tick(f: &mut Fixture, _records: &[crate::core::Record], now: DateTime<Utc>) {
        f.scheduler.tick(&f.store, &f.runtime, now).unwrap()
    }

    /// The name of the wake's terminal in flight — its row's own name,
    /// whatever naming wrote it — or of its latest row.
    fn term_name(f: &Fixture, seq: u64) -> String {
        let mut rows: Vec<_> = f
            .store
            .list_wake_runs(Some(&f.project))
            .unwrap()
            .into_iter()
            .filter(|row| row.wake_seq == seq)
            .collect();
        rows.sort_by_key(|row| row.occurrence);
        match rows
            .iter()
            .find(|row| row.finished_ms.is_none() || row.settled.is_none())
            .or_else(|| rows.last())
        {
            Some(row) => row.name.clone(),
            None => wake_terminal_name(f.store.root(), &f.project, seq, 1).unwrap(),
        }
    }

    /// Every firing as `(wake seq, occurrence)`.
    fn firings(f: &Fixture) -> Vec<(u64, u64)> {
        f.store
            .read_project(&f.project, 0, None)
            .unwrap()
            .iter()
            .filter_map(|r| serde_json::from_str::<serde_json::Value>(r.content.get()).ok())
            .filter(|v| v["type"] == "wake_event")
            .map(|v| {
                (
                    v["source_seq"].as_u64().unwrap(),
                    v["wake_event"]["occurrence"].as_u64().unwrap(),
                )
            })
            .collect()
    }

    fn firing_text_of(f: &Fixture, seq: u64) -> String {
        f.store
            .read_project(&f.project, 0, None)
            .unwrap()
            .iter()
            .filter_map(|r| serde_json::from_str::<serde_json::Value>(r.content.get()).ok())
            .find(|v| v["type"] == "wake_event" && v["source_seq"] == seq)
            .map(|v| v["text"].as_str().unwrap().to_owned())
            .unwrap()
    }

    /// The firing text of one occurrence, when a wake has fired more than once.
    fn firing_text_of_occurrence(f: &Fixture, seq: u64, occurrence: u64) -> String {
        f.store
            .read_project(&f.project, 0, None)
            .unwrap()
            .iter()
            .filter_map(|r| serde_json::from_str::<serde_json::Value>(r.content.get()).ok())
            .find(|v| {
                v["type"] == "wake_event"
                    && v["source_seq"] == seq
                    && v["wake_event"]["occurrence"] == occurrence
            })
            .map(|v| v["text"].as_str().unwrap().to_owned())
            .unwrap()
    }

    fn endings(f: &Fixture) -> Vec<String> {
        f.store
            .read_project(&f.project, 0, None)
            .unwrap()
            .iter()
            .filter_map(|r| serde_json::from_str::<serde_json::Value>(r.content.get()).ok())
            .filter(|v| v["type"] == "wake_event")
            .map(|v| v["wake_event"]["ending"].as_str().unwrap().to_owned())
            .collect()
    }

    fn open_wakes(f: &mut Fixture) -> Vec<u64> {
        let records = f.store.read_project(&f.project, 0, None).unwrap();
        project_open_wakes(&records)
            .iter()
            .map(|wake| wake.seq)
            .collect()
    }

    fn wake_calls(f: &Fixture) -> Vec<String> {
        f.runtime
            .calls
            .borrow()
            .iter()
            .filter(|call| call.starts_with("wake-"))
            .cloned()
            .collect()
    }

    #[test]
    fn fires_once_per_tick_and_a_replayed_tick_fires_nothing_again() {
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"in": 60}));
        tick(&mut f, &[], at(61));
        tick(&mut f, &[], at(61));
        assert_eq!(firings(&f), [(wait.seq, 1)]);
        assert_eq!(endings(&f), ["fired"]);
        assert!(open_wakes(&mut f).is_empty());
    }

    #[test]
    fn a_wait_closes_on_its_firing_while_a_routine_survives() {
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"in": 60}));
        let routine = write_wake(&mut f, json!({"every": 600}));
        tick(&mut f, &[], at(61));
        assert_eq!(firings(&f), [(wait.seq, 1)]);
        assert_eq!(open_wakes(&mut f), [routine.seq]);
        tick(&mut f, &[], at(1201));
        assert_eq!(firings(&f), [(wait.seq, 1), (routine.seq, 2)]);
        assert_eq!(open_wakes(&mut f), [routine.seq]);
    }

    #[test]
    fn an_occurrence_due_while_the_previous_command_still_runs_skips() {
        let mut f = fixture();
        // A timeout far out, so the overlap — not a stop — decides the ticks.
        let routine = write_wake(
            &mut f,
            json!({"every": 60, "run": {"command": ["longjob"], "timeout_secs": 3600}}),
        );
        let name = term_name(&f, routine.seq);
        tick(&mut f, &[], at(61));
        assert_eq!(f.store.list_wake_runs(Some(&f.project)).unwrap().len(), 1);
        // Replayed tick: the same occurrence never launches twice.
        tick(&mut f, &[], at(61));
        assert_eq!(f.store.list_wake_runs(Some(&f.project)).unwrap().len(), 1);
        // Occurrence 2 comes due while occurrence 1 still runs: skipped.
        tick(&mut f, &[], at(121));
        assert_eq!(f.store.list_wake_runs(Some(&f.project)).unwrap().len(), 1);
        assert!(firings(&f).is_empty());
        // The running occurrence fires once its exit lands.
        f.runtime.finish_terminal(&name, Some(0), "exited");
        f.runtime.write_output(&name, "built\nok");
        tick(&mut f, &[], at(181));
        assert_eq!(firings(&f), [(routine.seq, 1)]);
        assert!(f.runtime.facts(&name).unwrap().is_none());
        assert!(wake_calls(&f).contains(&format!("wake-rm:{name}")));
    }

    #[test]
    fn a_non_matching_exit_leaves_no_record_and_the_routine_advances() {
        let mut f = fixture();
        let routine = write_wake(&mut f, json!({"every": 60, "run": {"command": ["check"]}}));
        let name = term_name(&f, routine.seq);
        tick(&mut f, &[], at(61));
        f.runtime.finish_terminal(&name, Some(1), "exited");
        tick(&mut f, &[], at(62));
        assert!(firings(&f).is_empty());
        let rows = f.store.list_wake_runs(Some(&f.project)).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].exit_code, Some(1));
        // The next occurrence runs on cadence and its matching exit fires.
        tick(&mut f, &[], at(121));
        assert_eq!(f.store.list_wake_runs(Some(&f.project)).unwrap().len(), 2);
        let name = term_name(&f, routine.seq); // a name per occurrence
        f.runtime.finish_terminal(&name, Some(0), "exited");
        tick(&mut f, &[], at(122));
        assert_eq!(firings(&f), [(routine.seq, 2)]);
    }

    #[test]
    fn a_gate_timeout_skips_but_a_wait_timeout_fires() {
        let mut f = fixture();
        let routine = write_wake(
            &mut f,
            json!({"every": 600, "run": {"command": ["slow"], "timeout_secs": 1}}),
        );
        let name = term_name(&f, routine.seq);
        tick(&mut f, &[], at(601));
        tick(&mut f, &[], at(602)); // past timeout_secs: killed
        tick(&mut f, &[], at(603)); // the killed exit skips the run
        assert!(firings(&f).is_empty());
        assert!(wake_calls(&f).contains(&format!("wake-kill:{name}")));

        let mut f = fixture();
        let wait = write_wake(
            &mut f,
            json!({"run": {"command": ["slow"], "timeout_secs": 1}}),
        );
        tick(&mut f, &[], at(1));
        tick(&mut f, &[], at(2));
        tick(&mut f, &[], at(3));
        assert_eq!(firings(&f), [(wait.seq, 1)]);
        assert!(firing_text_of(&f, wait.seq).contains("killed (timeout)"));
        assert!(open_wakes(&mut f).is_empty());
    }

    /// Takes the fixture's Bot off the Project's roster, or puts it back.
    fn set_roster(f: &mut Fixture, present: bool) {
        let bot = std::slice::from_ref(&f.bot);
        let (add, remove): (&[String], &[String]) = if present { (bot, &[]) } else { (&[], bot) };
        f.store
            .update_project(&f.project, None, add, remove)
            .unwrap();
    }

    #[test]
    fn an_explicit_cancel_kills_the_running_command_and_fires_nothing() {
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"run": {"command": ["longjob"]}}));
        tick(&mut f, &[], at(1));
        let name = term_name(&f, wait.seq);
        // A plain reply to the wake Record is a comment on it: it kills
        // nothing and closes nothing.
        let plain = write_record(
            &mut f,
            json!({"text": "why this command?", "reply_to": wait.seq}),
        );
        tick(&mut f, &[plain], at(2));
        assert!(!wake_calls(&f).contains(&format!("wake-kill:{name}")));
        assert_eq!(open_wakes(&mut f), [wait.seq]);
        let cancel = write_record(
            &mut f,
            json!({"text": "cancel", "reply_to": wait.seq, "cancel": true}),
        );
        tick(&mut f, &[cancel], at(3));
        assert!(wake_calls(&f).contains(&format!("wake-kill:{name}")));
        // The row carries the cleanup: the killed command settles from the
        // rows on the next pass, after the wake itself is gone from memory.
        tick(&mut f, &[], at(4));
        let rows = f.store.list_wake_runs(Some(&f.project)).unwrap();
        assert!(rows[0].finished_ms.is_some());
        assert!(open_wakes(&mut f).is_empty());
        // The cancel Record is the trace: no firing was written for it.
        assert!(firings(&f).is_empty());
    }

    #[test]
    fn a_runtime_cancel_from_task_close_tears_down_the_running_wake() {
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"run": {"command": ["longjob"]}}));
        tick(&mut f, &[], at(1));
        let name = term_name(&f, wait.seq);
        let content = json!({
            "text": "Task closed",
            "reply_to": wait.seq,
            "cancel": true,
        })
        .to_string();
        f.store
            .append_project(
                &f.project,
                AppendRequest {
                    author: RUNTIME_AUTHOR,
                    content: &content,
                    idempotency_key: "",
                    allow_runtime_author: true,
                },
            )
            .unwrap();
        tick(&mut f, &[], at(2));
        assert!(wake_calls(&f).contains(&format!("wake-kill:{name}")));
        assert!(firings(&f).is_empty());
        tick(&mut f, &[], at(3));
        let row = f.store.list_wake_runs(Some(&f.project)).unwrap().remove(0);
        assert_eq!(row.settled, Some(Settled::Skipped));
        assert!(open_wakes(&mut f).is_empty());
    }

    #[test]
    fn a_wake_outlives_its_author_and_goes_dormant_without_a_recipient() {
        let mut f = fixture();
        let routine = write_wake(&mut f, json!({"every": 60, "run": {"command": ["check"]}}));
        tick(&mut f, &[], at(1));
        assert!(f.scheduler.has_open());
        // The author is the only recipient, and it leaves the Project.
        set_roster(&mut f, false);
        tick(&mut f, &[], at(61));
        assert!(wake_calls(&f).is_empty(), "a dormant wake launches nothing");
        assert_eq!(open_wakes(&mut f), [routine.seq], "and is never closed");
        assert!(
            !f.scheduler.has_open(),
            "and does not keep the service alive"
        );
        // Back on the roster: the anchor never moved. What was missed is
        // skipped, and the newest occurrence is the one that runs.
        set_roster(&mut f, true);
        tick(&mut f, &[], at(121));
        assert_eq!(
            wake_calls(&f),
            [format!("wake-launch:{}", term_name(&f, routine.seq))]
        );
        let rows = f.store.list_wake_runs(Some(&f.project)).unwrap();
        assert_eq!(rows[0].occurrence, 2);
        assert!(f.scheduler.has_open());
    }

    #[test]
    fn a_dormant_wait_launches_nothing_until_its_own_deadline() {
        let mut f = fixture();
        let until = (Utc::now() + Duration::seconds(1800)).to_rfc3339();
        let bounded = write_wake(&mut f, json!({"in": 60, "until": until}));
        let open_ended = write_wake(&mut f, json!({"in": 120, "run": {"command": ["job"]}}));
        set_roster(&mut f, false);
        tick(&mut f, &[], at(121));
        assert!(wake_calls(&f).is_empty());
        assert!(firings(&f).is_empty());
        assert_eq!(open_wakes(&mut f), [bounded.seq, open_ended.seq]);
        assert!(!f.scheduler.has_open());
        // `until` still ends a dormant wait, with an unaddressed firing for
        // the trace; the open-ended one simply waits for a recipient.
        tick(&mut f, &[], at(1801));
        assert_eq!(endings(&f), ["deadline"]);
        let firing: serde_json::Value = serde_json::from_str(
            f.store
                .read_project(&f.project, 0, None)
                .unwrap()
                .iter()
                .find(|r| r.seq > open_ended.seq)
                .unwrap()
                .content
                .get(),
        )
        .unwrap();
        assert_eq!(firing["source_seq"], bounded.seq);
        assert_eq!(firing["mentions"], json!([]));
        assert_eq!(open_wakes(&mut f), [open_ended.seq]);
    }

    #[test]
    fn until_fires_deadline_for_a_wait_and_closes_a_routine_silently() {
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"in": 3600, "until": at(120).to_rfc3339()}));
        tick(&mut f, &[], at(1));
        assert!(firings(&f).is_empty());
        tick(&mut f, &[], at(121));
        assert_eq!(firings(&f), [(wait.seq, 1)]);
        assert_eq!(endings(&f), ["deadline"]);
        assert!(open_wakes(&mut f).is_empty());

        // A routine closes silently: no firing, and the scheduler stops
        // evaluating it — while the Record stays visible until closed by
        // reference, since the projection reads Records only.
        let mut f = fixture();
        let routine = write_wake(&mut f, json!({"every": 600, "until": at(120).to_rfc3339()}));
        tick(&mut f, &[], at(121));
        tick(&mut f, &[], at(1301));
        assert!(firings(&f).is_empty());
        assert_eq!(open_wakes(&mut f), [routine.seq]);
    }

    #[test]
    fn an_occurrence_past_the_grace_window_fires_missed_for_a_wait() {
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"in": 60}));
        tick(&mut f, &[], at(13 * 3600 + 61));
        assert_eq!(firings(&f), [(wait.seq, 1)]);
        assert_eq!(endings(&f), ["missed"]);
        assert!(open_wakes(&mut f).is_empty());
    }

    #[test]
    fn a_refused_launch_or_a_missing_directory_fires_failed() {
        let mut f = fixture();
        let refused = write_wake(&mut f, json!({"run": {"command": ["job"]}}));
        let name = term_name(&f, refused.seq);
        f.runtime.refuse_launch(&name);
        let missing = write_wake(
            &mut f,
            json!({"run": {"command": ["job"], "cwd": "/no-such-tr-directory"}}),
        );
        tick(&mut f, &[], at(1));
        assert_eq!(
            firings(&f),
            [(refused.seq, 1), (missing.seq, 1)],
            "a failed launch is never silent"
        );
        assert_eq!(endings(&f), ["failed", "failed"]);
        assert!(firing_text_of(&f, refused.seq).contains("could not start"));
        assert!(firing_text_of(&f, missing.seq).contains("does not exist"));
        assert!(open_wakes(&mut f).is_empty());
    }

    #[test]
    fn a_terminal_gone_before_its_end_was_recorded_fires_lost() {
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"run": {"command": ["job"]}}));
        let name = term_name(&f, wait.seq);
        tick(&mut f, &[], at(1));
        f.runtime.drop_terminal(&name);
        tick(&mut f, &[], at(2));
        assert_eq!(firings(&f), [(wait.seq, 1)]);
        assert!(firing_text_of(&f, wait.seq).contains("lost: exit code unknown"));
        assert!(open_wakes(&mut f).is_empty());
    }

    #[test]
    fn downtime_fires_at_most_one_late_occurrence_then_resumes() {
        let mut f = fixture();
        let routine = write_wake(&mut f, json!({"every": 60}));
        // Five occurrences passed while the service was down.
        tick(&mut f, &[], at(5 * 60 + 1));
        assert_eq!(firings(&f), [(routine.seq, 5)]);
        tick(&mut f, &[], at(6 * 60 + 1));
        assert_eq!(firings(&f), [(routine.seq, 5), (routine.seq, 6)]);
    }

    #[test]
    fn a_command_due_while_four_run_in_the_room_waits_for_a_slot() {
        let mut f = fixture();
        let mut waits = Vec::new();
        for _ in 0..5 {
            waits.push(write_wake(&mut f, json!({"run": {"command": ["job"]}})));
        }
        tick(&mut f, &[], at(1));
        let rows = f.store.list_wake_runs(Some(&f.project)).unwrap();
        assert_eq!(rows.len(), 4, "only four commands run per Project");
        assert_eq!(open_wakes(&mut f).len(), 5);
        f.runtime.finish_terminal(&rows[0].name, Some(0), "exited");
        tick(&mut f, &[], at(2));
        assert_eq!(f.store.list_wake_runs(Some(&f.project)).unwrap().len(), 5);
        assert_eq!(firings(&f), [(waits[0].seq, 1)]);
    }

    #[test]
    fn deleted_bot_on_task_bound_wait_still_resumes_task_without_reset_loop() {
        use crate::core::{TaskStatus, OWNER_AUTHOR};
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let doomed = store.create_bot("doomed", &["pi".into()]).unwrap();
        let survivor = store.create_bot("survivor", &["pi".into()]).unwrap();
        let project = store.create_project("Decoupled", &[]).unwrap();
        let t_only = store
            .create_task(&project.id, "Only deleted", "", &[])
            .unwrap();
        let t_mixed = store
            .create_task(&project.id, "Mixed bots", "", &[])
            .unwrap();
        for tid in [&t_only.id, &t_mixed.id] {
            store
                .transition_task(tid, TaskStatus::InProgress, "start", OWNER_AUTHOR, "")
                .unwrap();
        }
        store
            .append_project(
                &project.id,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &json!({
                        "text": "Wait 1",
                        "wake": {"task": t_only.id, "to": [doomed.id], "in": 60}
                    })
                    .to_string(),
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        store
            .append_project(
                &project.id,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &json!({
                        "text": "Wait 2",
                        "wake": {"task": t_mixed.id, "to": [doomed.id, survivor.id], "in": 60}
                    })
                    .to_string(),
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        store.delete_bot(&doomed.id, true).unwrap();

        let runtime = MockRuntime::new();
        let mut scheduler = WakeScheduler::default();
        scheduler.tick(&store, &runtime, at(61)).unwrap();

        assert_eq!(
            store.resolve_task(&t_only.id).unwrap().status,
            TaskStatus::InProgress
        );
        assert_eq!(
            store.resolve_task(&t_mixed.id).unwrap().status,
            TaskStatus::InProgress
        );
        let survivor_direct = store.bot_direct_project(&survivor.id).unwrap().unwrap();
        assert!(store
            .task_inbox(&t_mixed.id, &survivor.id, false)
            .unwrap()
            .is_empty());
        let survivor_mail = store.inbox(&survivor_direct, &survivor.id, false).unwrap();
        assert_eq!(survivor_mail.len(), 1);
        assert_eq!(survivor_mail[0].kind, "wake");
        assert!(survivor_mail[0]
            .summary
            .contains(&format!("Task #{}", t_mixed.number)));
    }

    #[test]
    fn restart_reconciles_adopted_finished_and_missing_terminals() {
        // A live terminal is adopted and watched again, not launched twice.
        let mut f = fixture();
        let adopted = write_wake(&mut f, json!({"run": {"command": ["job"]}}));
        tick(&mut f, &[], at(1));
        let name = term_name(&f, adopted.seq);
        let launches = |f: &Fixture| {
            wake_calls(f)
                .iter()
                .filter(|call| call.starts_with("wake-launch:"))
                .count()
        };
        let launched_before = launches(&f);
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(2)).unwrap();
        assert_eq!(launches(&f), launched_before, "no second launch");
        // The adopted command is still watched: its exit fires the wake.
        f.runtime.finish_terminal(&name, Some(3), "exited");
        fresh.tick(&f.store, &f.runtime, at(3)).unwrap();
        assert_eq!(firings(&f), [(adopted.seq, 1)]);

        // A finished terminal fires at once from its recorded exit.
        let mut f = fixture();
        let finished = write_wake(&mut f, json!({"run": {"command": ["job"]}}));
        let name = term_name(&f, finished.seq);
        tick(&mut f, &[], at(1));
        f.runtime.finish_terminal(&name, Some(0), "exited");
        f.runtime.write_output(&name, "done");
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(2)).unwrap();
        assert_eq!(firings(&f), [(finished.seq, 1)]);
        assert!(f.runtime.facts(&name).unwrap().is_none());
        assert!(open_wakes(&mut f).is_empty());

        // A missing terminal is lost — after the launch grace, since the
        // launch's own answer may still be in flight.
        let mut f = fixture();
        let lost = write_wake(&mut f, json!({"run": {"command": ["job"]}}));
        let name = term_name(&f, lost.seq);
        tick(&mut f, &[], at(1));
        f.runtime.drop_terminal(&name);
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(2)).unwrap();
        assert!(
            firings(&f).is_empty(),
            "within the launch grace nothing is declared lost"
        );
        fresh.tick(&f.store, &f.runtime, at(32)).unwrap();
        assert_eq!(firings(&f), [(lost.seq, 1)]);
        assert!(firing_text_of(&f, lost.seq).contains("lost"));
        // The reconcile fired it exactly once across the next ticks.
        fresh.tick(&f.store, &f.runtime, at(33)).unwrap();
        assert_eq!(firings(&f).len(), 1);
    }

    #[test]
    fn a_routine_firing_seen_again_closes_nothing_and_the_wake_proceeds() {
        let mut f = fixture();
        let routine = write_wake(&mut f, json!({"every": 600}));
        tick(&mut f, &[], at(601));
        assert_eq!(firings(&f), [(routine.seq, 1)]);
        // The pump hands the scheduler its own firing on the next tick.
        let firing = f
            .store
            .read_project(&f.project, 0, None)
            .unwrap()
            .into_iter()
            .last()
            .unwrap();
        tick(&mut f, &[firing], at(602));
        assert_eq!(firings(&f), [(routine.seq, 1)]);
        assert_eq!(open_wakes(&mut f), [routine.seq]);
    }

    #[test]
    fn a_once_check_stays_gated_and_closes_on_its_first_matching_exit() {
        let mut f = fixture();
        let once = write_wake(
            &mut f,
            json!({"every": 60, "once": true, "run": {"command": ["check"]}}),
        );
        let name = term_name(&f, once.seq);
        tick(&mut f, &[], at(61));
        f.runtime.finish_terminal(&name, Some(1), "exited");
        tick(&mut f, &[], at(62));
        assert!(
            firings(&f).is_empty(),
            "exit 1 fires nothing, even for a once check"
        );
        assert_eq!(open_wakes(&mut f), [once.seq], "the wake stays open");
        assert_eq!(
            f.store.list_wake_runs(Some(&f.project)).unwrap()[0].settled,
            Some(Settled::Skipped)
        );
        // The next occurrence runs on cadence, and its matching exit closes.
        tick(&mut f, &[], at(121));
        let name = term_name(&f, once.seq); // a name per occurrence
        f.runtime.finish_terminal(&name, Some(0), "exited");
        tick(&mut f, &[], at(122));
        assert_eq!(firings(&f), [(once.seq, 2)]);
        assert_eq!(
            f.store.list_wake_runs(Some(&f.project)).unwrap()[1].settled,
            Some(Settled::Fired)
        );
        assert!(open_wakes(&mut f).is_empty(), "the firing closed the check");
    }

    #[test]
    fn a_timed_out_check_stays_skipped_after_a_restart_and_fires_no_lost() {
        let mut f = fixture();
        write_wake(
            &mut f,
            json!({"every": 600, "run": {"command": ["slow"], "timeout_secs": 1}}),
        );
        tick(&mut f, &[], at(601));
        tick(&mut f, &[], at(602)); // past timeout_secs: killed, and the row knows
        assert!(firings(&f).is_empty());
        assert!(
            f.store.list_wake_runs(Some(&f.project)).unwrap()[0].timed_out,
            "the kill is persisted with the row"
        );
        // A restart before the skip was recorded: the row's fact, not a
        // fresh look at the exit, decides — the killed check stays skipped.
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(603)).unwrap();
        assert!(firings(&f).is_empty(), "never re-judged lost");
        assert_eq!(
            f.store.list_wake_runs(Some(&f.project)).unwrap()[0].settled,
            Some(Settled::Skipped)
        );
        fresh.tick(&f.store, &f.runtime, at(604)).unwrap();
        assert!(firings(&f).is_empty());
    }

    #[test]
    fn a_refused_launch_records_its_decision_and_never_resends_the_occurrence() {
        let mut f = fixture();
        let refused = write_wake(&mut f, json!({"run": {"command": ["job"]}}));
        let name = term_name(&f, refused.seq);
        f.runtime.refuse_launch(&name);
        tick(&mut f, &[], at(1));
        assert_eq!(firings(&f), [(refused.seq, 1)]);
        assert_eq!(endings(&f), ["failed"]);
        // The refusal is the decision recorded on the row, not a deleted
        // intent: the reason and the settle survive on it.
        let rows = f.store.list_wake_runs(Some(&f.project)).unwrap();
        assert_eq!(rows.len(), 1, "the decided row stays");
        assert_eq!(
            rows[0].refusal.as_deref(),
            Some("the mock refuses this launch")
        );
        assert_eq!(rows[0].settled, Some(Settled::Fired));
        assert!(open_wakes(&mut f).is_empty(), "a failed wait closes");
        // Even with the cause gone, the decided occurrence is never launched
        // again, and the restart replays nothing.
        f.runtime.allow_launches(&name);
        tick(&mut f, &[], at(2));
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(3)).unwrap();
        assert_eq!(
            wake_calls(&f)
                .iter()
                .filter(|call| call.starts_with("wake-launch:"))
                .count(),
            1,
            "the decided occurrence is never launched again"
        );
        assert_eq!(firings(&f).len(), 1, "further ticks fire nothing");
    }

    #[test]
    fn a_row_that_already_carries_its_refusal_reports_it_without_a_launch() {
        // A crash between the recorded refusal and the `failed` firing: the
        // restart reports the stored reason — no launch, no invented word.
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"run": {"command": ["job"]}}));
        let name = term_name(&f, wait.seq);
        f.store
            .insert_wake_run(&WakeRunRow {
                project_id: f.project.clone(),
                wake_seq: wait.seq,
                occurrence: 1,
                name,
                started_ms: 1_000,
                finished_ms: None,
                exit_code: None,
                signal: None,
                timed_out: false,
                settled: None,
                refusal: Some("working directory does not exist".into()),
            })
            .unwrap();
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(1)).unwrap();
        assert_eq!(firings(&f), [(wait.seq, 1)]);
        assert_eq!(endings(&f), ["failed"]);
        assert!(firing_text_of(&f, wait.seq).contains("working directory does not exist"));
        assert!(
            !wake_calls(&f)
                .iter()
                .any(|call| call.starts_with("wake-launch:")),
            "a refused row is never launched again"
        );
        assert!(open_wakes(&mut f).is_empty());
    }

    #[test]
    fn an_unconfirmed_launch_keeps_its_row_and_never_resends_the_occurrence() {
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"run": {"command": ["job"]}}));
        let name = term_name(&f, wait.seq);
        f.runtime.unconfirm_launch(&name);
        assert!(
            f.scheduler.tick(&f.store, &f.runtime, at(1)).is_err(),
            "an unconfirmed launch fails the tick"
        );
        assert_eq!(
            f.store.list_wake_runs(Some(&f.project)).unwrap().len(),
            1,
            "the intent row stays"
        );
        assert!(firings(&f).is_empty(), "nothing was resent");
        // The terminal hc did start carries the occurrence labels: the next
        // tick adopts it instead of launching again.
        f.runtime.terms.borrow_mut().insert(
            name.clone(),
            MockTerm {
                live: true,
                labels: wake_labels(&f.project, wait.seq, 1),
                ..MockTerm::default()
            },
        );
        let launches = |f: &Fixture| {
            f.runtime
                .calls
                .borrow()
                .iter()
                .filter(|call| call.starts_with("wake-launch:"))
                .count()
        };
        let launched_before = launches(&f);
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(2)).unwrap();
        assert_eq!(launches(&f), launched_before, "no second launch");
        f.runtime.finish_terminal(&name, Some(0), "exited");
        fresh.tick(&f.store, &f.runtime, at(3)).unwrap();
        assert_eq!(firings(&f), [(wait.seq, 1)]);
        assert!(f.runtime.facts(&name).unwrap().is_none());
    }

    #[test]
    fn an_unconfirmed_launch_with_no_terminal_settles_lost_once_past_the_grace() {
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"run": {"command": ["job"]}}));
        let name = term_name(&f, wait.seq);
        f.runtime.unconfirm_launch(&name);
        assert!(f.scheduler.tick(&f.store, &f.runtime, at(1)).is_err());
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(2)).unwrap();
        assert!(firings(&f).is_empty(), "within the launch grace it waits");
        fresh.tick(&f.store, &f.runtime, at(32)).unwrap();
        assert_eq!(firings(&f), [(wait.seq, 1)]);
        assert!(firing_text_of(&f, wait.seq).contains("lost: exit code unknown"));
        fresh.tick(&f.store, &f.runtime, at(33)).unwrap();
        assert_eq!(firings(&f).len(), 1, "exactly one lost firing");
        assert!(open_wakes(&mut f).is_empty());
    }

    #[test]
    fn an_unreachable_launch_deletes_its_row_and_retries_on_a_later_tick() {
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"run": {"command": ["job"]}}));
        let name = term_name(&f, wait.seq);
        f.runtime.unreachable_launch(&name);
        assert!(
            f.scheduler.tick(&f.store, &f.runtime, at(1)).is_err(),
            "an unreachable hc fails the tick"
        );
        assert!(
            f.store.list_wake_runs(Some(&f.project)).unwrap().is_empty(),
            "nothing started, so no row stays"
        );
        assert!(
            firings(&f).is_empty(),
            "unreachable is not a refusal to report"
        );
        // hc comes back: the same occurrence is launched again, not a new one.
        f.runtime.reachable_launch(&name);
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(2)).unwrap();
        assert_eq!(
            wake_calls(&f)
                .iter()
                .filter(|call| **call == format!("wake-launch:{name}"))
                .count(),
            2,
            "the launch is retried once hc answers again"
        );
    }

    #[test]
    fn a_finished_row_settles_once_and_an_already_fired_row_never_refires() {
        // The exit was observed but the firing never landed: the restart
        // settles the row from the recorded facts, and the terminal goes
        // only once the firing exists.
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"run": {"command": ["job"]}}));
        let name = term_name(&f, wait.seq);
        tick(&mut f, &[], at(1));
        f.runtime.finish_terminal(&name, Some(0), "exited");
        f.runtime.write_output(&name, "done");
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(2)).unwrap();
        assert_eq!(firings(&f), [(wait.seq, 1)]);
        assert_eq!(
            f.store.list_wake_runs(Some(&f.project)).unwrap()[0].settled,
            Some(Settled::Fired)
        );
        assert!(
            f.runtime.facts(&name).unwrap().is_none(),
            "the terminal goes only after the settle"
        );
        fresh.tick(&f.store, &f.runtime, at(3)).unwrap();
        assert_eq!(firings(&f).len(), 1);

        // A row whose firing is already in the Records is marked settled,
        // with no second firing.
        let mut f = fixture();
        let routine = write_wake(&mut f, json!({"every": 600, "run": {"command": ["check"]}}));
        let name = term_name(&f, routine.seq);
        f.store
            .insert_wake_run(&WakeRunRow {
                project_id: f.project.clone(),
                wake_seq: routine.seq,
                occurrence: 1,
                name,
                started_ms: 1_000,
                finished_ms: None,
                exit_code: None,
                signal: None,
                timed_out: false,
                settled: None,
                refusal: None,
            })
            .unwrap();
        f.store
            .append_project(
                &f.project,
                AppendRequest {
                    author: RUNTIME_AUTHOR,
                    content: &json!({
                        "type": "wake_event", "source_seq": routine.seq, "mentions": [],
                        "text": "fired",
                        "wake_event": {"ending": "fired", "occurrence": 1}
                    })
                    .to_string(),
                    idempotency_key: &format!("wake:{}:{}:1", f.project, routine.seq),
                    allow_runtime_author: true,
                },
            )
            .unwrap();
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(599)).unwrap();
        assert_eq!(firings(&f).len(), 1, "no second firing");
        assert_eq!(
            f.store.list_wake_runs(Some(&f.project)).unwrap()[0].settled,
            Some(Settled::Fired)
        );
    }

    #[test]
    fn a_firing_already_present_never_replays_under_a_changed_roster() {
        let mut f = fixture();
        let bot = f.bot.clone();
        let project = f.store.get_project(&f.project).unwrap().unwrap();
        let peer = project
            .bots
            .iter()
            .find(|id| **id != f.bot)
            .unwrap()
            .to_owned();
        let routine = f
            .store
            .append_project(
                &f.project,
                AppendRequest {
                    author: &bot,
                    content: &json!({
                        "text": "CI finished",
                        "wake": {"to": [&bot, &peer], "every": 600}
                    })
                    .to_string(),
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        tick(&mut f, &[], at(601));
        assert_eq!(firings(&f), [(routine.seq, 1)]);
        // Peer leaves: a replay of occurrence 1 would carry different
        // mentions under the same key, so how far the wake ran must come
        // from the trusted firings.
        f.store
            .update_project(&f.project, None, &[], std::slice::from_ref(&peer))
            .unwrap();
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(700)).unwrap();
        assert_eq!(firings(&f).len(), 1, "the fired occurrence is not replayed");
        fresh.tick(&f.store, &f.runtime, at(1201)).unwrap();
        assert_eq!(firings(&f).len(), 2, "the next occurrence still fires");
    }

    #[test]
    fn an_occurrence_skipped_for_overlap_stays_skipped_after_a_restart() {
        let mut f = fixture();
        let routine = write_wake(
            &mut f,
            json!({"every": 60, "run": {"command": ["longjob"], "timeout_secs": 3600}}),
        );
        let name = term_name(&f, routine.seq);
        tick(&mut f, &[], at(61));
        tick(&mut f, &[], at(121)); // occurrence 2 due while occurrence 1 runs: skipped
        assert_eq!(f.store.list_wake_runs(Some(&f.project)).unwrap().len(), 1);
        // The skip is persisted: a restart does not make occurrence 2 run.
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(122)).unwrap();
        assert_eq!(
            f.store.list_wake_runs(Some(&f.project)).unwrap().len(),
            1,
            "the skipped occurrence never runs after a restart"
        );
        f.runtime.finish_terminal(&name, Some(0), "exited");
        fresh.tick(&f.store, &f.runtime, at(123)).unwrap();
        assert_eq!(firings(&f), [(routine.seq, 1)]);
    }

    #[test]
    fn a_canceled_wake_s_cleanup_is_retried_from_the_rows_until_the_kill_lands() {
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"run": {"command": ["longjob"]}}));
        tick(&mut f, &[], at(1));
        let name = term_name(&f, wait.seq);
        f.runtime.fail_kills(&name);
        let cancel = write_record(
            &mut f,
            json!({"text": "stop", "reply_to": wait.seq, "cancel": true}),
        );
        // The cancel drops the wake from memory at once; its row carries the
        // cleanup, and the first kill attempt fails.
        tick(&mut f, &[cancel], at(2));
        assert!(
            f.scheduler.has_open(),
            "a pending cleanup keeps the service alive"
        );
        assert_eq!(
            f.store.list_wake_runs(Some(&f.project)).unwrap()[0].settled,
            None,
            "nothing is declared skipped before the kill lands"
        );
        let kills = |f: &Fixture| {
            wake_calls(f)
                .iter()
                .filter(|call| **call == format!("wake-kill:{name}"))
                .count()
        };
        assert_eq!(kills(&f), 1);
        // Memory cleared: the rows alone drive the retry, which fails again.
        f.scheduler.reset();
        tick(&mut f, &[], at(3));
        assert_eq!(
            kills(&f),
            2,
            "the kill is retried from the rows after a reset"
        );
        assert!(f.scheduler.has_open());
        // The kill lands; the finished terminal settles the row and goes.
        f.runtime.allow_kills(&name);
        tick(&mut f, &[], at(4));
        tick(&mut f, &[], at(5));
        let rows = f.store.list_wake_runs(Some(&f.project)).unwrap();
        assert_eq!(rows[0].settled, Some(Settled::Skipped));
        assert!(rows[0].finished_ms.is_some(), "the row is finished");
        assert!(
            f.runtime.facts(&name).unwrap().is_none(),
            "the terminal is gone"
        );
        assert!(
            !f.scheduler.has_open(),
            "nothing is owed once the row is done"
        );
        assert!(firings(&f).is_empty(), "the cancel Record is the trace");
    }

    #[test]
    fn a_terminal_appearing_after_its_wake_was_canceled_is_killed_by_the_rows() {
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"run": {"command": ["job"]}}));
        let name = term_name(&f, wait.seq);
        f.runtime.unconfirm_launch(&name);
        assert!(f.scheduler.tick(&f.store, &f.runtime, at(1)).is_err());
        // The owner cancels while the launch's answer is still unknown.
        let cancel = write_record(
            &mut f,
            json!({"text": "stop", "reply_to": wait.seq, "cancel": true}),
        );
        tick(&mut f, &[cancel], at(2));
        assert!(f.scheduler.has_open(), "the unknown answer is still owed");
        // The grace ends with no terminal in sight: the outcome — nothing —
        // is what there is to report, and the row is finished on it.
        f.scheduler.reset();
        tick(&mut f, &[], at(40));
        assert_eq!(
            f.store.list_wake_runs(Some(&f.project)).unwrap()[0].settled,
            Some(Settled::Skipped)
        );
        assert!(
            !f.scheduler.has_open(),
            "a settled row fences nothing: the idle decision may be taken"
        );
        // The terminal hc had started all along registers now — past the
        // grace, after the memory was cleared. The sweep at the next start
        // stops it and records nothing.
        f.runtime.terms.borrow_mut().insert(
            name.clone(),
            MockTerm {
                live: true,
                labels: wake_labels(&f.project, wait.seq, 1),
                ..MockTerm::default()
            },
        );
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(41)).unwrap();
        assert!(wake_calls(&f).contains(&format!("wake-kill:{name}")));
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(42)).unwrap();
        assert!(f.runtime.facts(&name).unwrap().is_none());
        assert!(firings(&f).is_empty(), "the cancel Record is the trace");
    }

    #[test]
    fn a_terminal_of_a_settled_lost_row_is_stopped_on_a_later_start() {
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"run": {"command": ["job"]}}));
        let name = term_name(&f, wait.seq);
        f.runtime.unconfirm_launch(&name);
        assert!(f.scheduler.tick(&f.store, &f.runtime, at(1)).is_err());
        // Three rebuilds later the grace has long passed: the outcome is
        // reported lost, the row settles, and the idle decision may be taken.
        for now in [32, 33, 34] {
            let mut fresh = WakeScheduler::default();
            fresh.tick(&f.store, &f.runtime, at(now)).unwrap();
        }
        assert_eq!(endings(&f), ["fired"]);
        assert!(firing_text_of(&f, wait.seq).contains("lost"));
        assert!(!f.scheduler.has_open(), "every row is settled");
        // The terminal registers three rebuilds after that: the next start
        // kills it — the reported outcome never ended the responsibility.
        f.runtime.terms.borrow_mut().insert(
            name.clone(),
            MockTerm {
                live: true,
                labels: wake_labels(&f.project, wait.seq, 1),
                ..MockTerm::default()
            },
        );
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(35)).unwrap();
        assert!(wake_calls(&f).contains(&format!("wake-kill:{name}")));
        assert_eq!(firings(&f).len(), 1, "nothing is recorded twice");
    }

    #[test]
    fn a_terminal_claimed_by_an_unfinished_row_is_left_alone_by_the_sweep() {
        let mut f = fixture();
        let wait = write_wake(
            &mut f,
            json!({"run": {"command": ["longjob"], "timeout_secs": 3600}}),
        );
        let name = term_name(&f, wait.seq);
        tick(&mut f, &[], at(1)); // the launch; the start sweep runs with it
                                  // Several sweep intervals pass while the command runs: its row
                                  // claims it, and the sweep never touches it.
        tick(&mut f, &[], at(30));
        tick(&mut f, &[], at(65));
        assert!(
            f.runtime.terms.borrow()[&name].live,
            "claimed by its row: untouched"
        );
        assert!(
            !wake_calls(&f)
                .iter()
                .any(|call| call.starts_with("wake-kill:")),
            "no stop was sent behind the row's own flow"
        );
        f.runtime.finish_terminal(&name, Some(0), "exited");
        tick(&mut f, &[], at(66));
        assert_eq!(firings(&f), [(wait.seq, 1)]);
    }

    #[test]
    fn a_finished_terminal_nobody_claims_is_removed_by_the_sweep() {
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"in": 3600}));
        let name = term_name(&f, wait.seq);
        // A settled row and its finished terminal: the decision is persisted,
        // so the terminal is nobody's to keep.
        f.store
            .insert_wake_run(&WakeRunRow {
                project_id: f.project.clone(),
                wake_seq: wait.seq,
                occurrence: 1,
                name: name.clone(),
                started_ms: 1_000,
                finished_ms: Some(2_000),
                exit_code: Some(1),
                signal: None,
                timed_out: false,
                settled: Some(Settled::Skipped),
                refusal: None,
            })
            .unwrap();
        f.runtime.terms.borrow_mut().insert(
            name.clone(),
            MockTerm {
                live: false,
                exit_code: Some(1),
                reason: Some("exited".into()),
                finished_ms: Some(2_000),
                labels: wake_labels(&f.project, wait.seq, 1),
                ..MockTerm::default()
            },
        );
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(1)).unwrap();
        assert!(wake_calls(&f).contains(&format!("wake-rm:{name}")));
        assert!(f.runtime.facts(&name).unwrap().is_none());
        assert!(firings(&f).is_empty(), "its outcome was already reported");
    }

    #[test]
    fn an_eof_after_a_started_command_adopts_it_and_fires_the_exit() {
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"run": {"command": ["job"]}}));
        let name = term_name(&f, wait.seq);
        // The request was written and the command started; only hc's reply
        // was lost. The tick fails, the intent row stays, nothing is judged.
        f.runtime.lose_launch_reply(&name);
        assert!(f.scheduler.tick(&f.store, &f.runtime, at(1)).is_err());
        assert_eq!(f.store.list_wake_runs(Some(&f.project)).unwrap().len(), 1);
        assert!(firings(&f).is_empty(), "never a failed firing");
        // The terminal hc did start carries the occurrence labels: adopted.
        let launches = |f: &Fixture| {
            wake_calls(f)
                .iter()
                .filter(|call| call.starts_with("wake-launch:"))
                .count()
        };
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(2)).unwrap();
        assert_eq!(launches(&f), 1, "no second launch");
        f.runtime.finish_terminal(&name, Some(3), "exited");
        fresh.tick(&f.store, &f.runtime, at(3)).unwrap();
        assert_eq!(firings(&f), [(wait.seq, 1)]);
        assert_eq!(endings(&f), ["fired"]);
        assert!(f.runtime.facts(&name).unwrap().is_none());
    }

    #[test]
    fn a_persistence_error_after_a_started_command_adopts_it_and_fires_the_exit() {
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"run": {"command": ["job"]}}));
        let name = term_name(&f, wait.seq);
        // herdr-core flushes its persistence after the terminal starts and
        // answers `unavailable` when that fails: the same unconfirmed shape.
        f.runtime.flush_fail_launch(&name);
        assert!(f.scheduler.tick(&f.store, &f.runtime, at(1)).is_err());
        assert_eq!(f.store.list_wake_runs(Some(&f.project)).unwrap().len(), 1);
        assert!(firings(&f).is_empty(), "never a failed firing");
        let launches = |f: &Fixture| {
            wake_calls(f)
                .iter()
                .filter(|call| call.starts_with("wake-launch:"))
                .count()
        };
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(2)).unwrap();
        assert_eq!(launches(&f), 1, "no second launch");
        f.runtime.finish_terminal(&name, Some(0), "exited");
        fresh.tick(&f.store, &f.runtime, at(3)).unwrap();
        assert_eq!(firings(&f), [(wait.seq, 1)]);
        assert_eq!(endings(&f), ["fired"]);
    }

    #[test]
    fn a_kill_that_landed_with_a_lost_reply_settles_the_timeout_after_a_restart() {
        let mut f = fixture();
        let wait = write_wake(
            &mut f,
            json!({"run": {"command": ["slow"], "timeout_secs": 1}}),
        );
        let name = term_name(&f, wait.seq);
        tick(&mut f, &[], at(1));
        // The kill takes effect in hc but its reply is lost: the tick fails
        // and memory resets — the timeout intent is already on the row.
        f.runtime.fail_kill_reply(&name);
        assert!(f.scheduler.tick(&f.store, &f.runtime, at(2)).is_err());
        assert!(
            f.store.list_wake_runs(Some(&f.project)).unwrap()[0].timed_out,
            "the kill intent was persisted before the kill"
        );
        // The restart settles from the terminal's exit facts and the flag:
        // the firing says the timeout, never lost.
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(3)).unwrap();
        assert_eq!(firings(&f), [(wait.seq, 1)]);
        let text = firing_text_of(&f, wait.seq);
        assert!(text.contains("killed (timeout)"), "{text}");
        assert!(!text.contains("lost"), "{text}");
    }

    #[test]
    fn a_command_ending_after_until_ends_deadline_after_a_restart_like_a_tick() {
        let until = at(120).to_rfc3339();
        // The service is down while the command exits 0 — after `until`.
        let mut f = fixture();
        let wait = write_wake(
            &mut f,
            json!({"run": {"command": ["job"]}, "until": &until}),
        );
        let name = term_name(&f, wait.seq);
        tick(&mut f, &[], at(1));
        f.runtime
            .finish_terminal_at(&name, Some(0), "exited", at(125).timestamp_millis() as u64);
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(130)).unwrap();
        assert_eq!(endings(&f), ["deadline"]);
        assert!(firing_text_of(&f, wait.seq).contains("exited 0"));
        assert!(firing_text_of(&f, wait.seq).contains("past the deadline"));
        assert!(open_wakes(&mut f).is_empty());
        // A normal tick decides the same ending at the same instant.
        let mut g = fixture();
        let wait = write_wake(
            &mut g,
            json!({"run": {"command": ["job"]}, "until": &until}),
        );
        let name = term_name(&g, wait.seq);
        tick(&mut g, &[], at(1));
        g.runtime
            .finish_terminal_at(&name, Some(0), "exited", at(125).timestamp_millis() as u64);
        tick(&mut g, &[], at(130));
        assert_eq!(endings(&g), ["deadline"]);
        assert!(firing_text_of(&g, wait.seq).contains("exited 0"));
        assert!(firing_text_of(&g, wait.seq).contains("past the deadline"));
    }

    #[test]
    fn a_deadline_hands_its_running_command_to_the_cleanup_pass() {
        let mut f = fixture();
        let wait = write_wake(
            &mut f,
            json!({"run": {"command": ["longjob"]}, "until": at(120).to_rfc3339()}),
        );
        let name = term_name(&f, wait.seq);
        tick(&mut f, &[], at(1));
        // The deadline passes while the command is live: the firing only
        // says the deadline — no kill is claimed before it happens.
        tick(&mut f, &[], at(121));
        assert_eq!(endings(&f), ["deadline"]);
        let text = firing_text_of(&f, wait.seq);
        assert!(
            text.contains("deadline passed; the command is being stopped"),
            "{text}"
        );
        assert!(!text.contains("killed"), "{text}");
        // The pass stops the command; the row settles and the terminal goes.
        tick(&mut f, &[], at(122));
        tick(&mut f, &[], at(123));
        assert!(wake_calls(&f).contains(&format!("wake-kill:{name}")));
        let rows = f.store.list_wake_runs(Some(&f.project)).unwrap();
        assert_eq!(rows[0].settled, Some(Settled::Skipped));
        assert!(f.runtime.facts(&name).unwrap().is_none());
        assert!(!f.scheduler.has_open());
    }

    #[test]
    fn a_leftover_terminal_of_the_previous_round_never_settles_the_next_round() {
        let mut f = fixture();
        let routine = write_wake(&mut f, json!({"every": 60, "run": {"command": ["check"]}}));
        let name = term_name(&f, routine.seq);
        tick(&mut f, &[], at(61));
        // Round 1 finishes and fires; its terminal is left behind because
        // the removal fails.
        f.runtime.fail_removes(&name);
        f.runtime.finish_terminal(&name, Some(0), "exited");
        tick(&mut f, &[], at(62));
        assert_eq!(firings(&f), [(routine.seq, 1)]);
        f.runtime.allow_removes(&name);
        // Round 2 launches under a name of its own — the name is per
        // occurrence — and that launch is unconfirmed while round 1's
        // leftover is still there: nothing of round 1 can settle round 2.
        let round_two = wake_terminal_name(f.store.root(), &f.project, routine.seq, 2).unwrap();
        assert_ne!(name, round_two);
        f.runtime.unconfirm_launch(&round_two);
        assert!(f.scheduler.tick(&f.store, &f.runtime, at(121)).is_err());
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(122)).unwrap();
        assert_eq!(
            firings(&f).len(),
            1,
            "round 2 is not settled with round 1's exit"
        );
        // Past the launch grace with no terminal of its own: lost, never
        // round 1's exit 0.
        fresh.tick(&f.store, &f.runtime, at(152)).unwrap();
        assert_eq!(firings(&f), [(routine.seq, 1), (routine.seq, 2)]);
        let round_two = firing_text_of_occurrence(&f, routine.seq, 2);
        assert!(round_two.contains("lost: exit code unknown"), "{round_two}");
        assert!(!round_two.contains("exited 0"), "{round_two}");
    }

    #[test]
    fn an_unconfirmed_launch_with_no_terminal_is_lost_never_a_timeout() {
        let mut f = fixture();
        // A scheduled check: its default timeout is 60 s.
        let routine = write_wake(
            &mut f,
            json!({"every": 60, "when": "success", "run": {"command": ["check"]}}),
        );
        let name = term_name(&f, routine.seq);
        f.runtime.unconfirm_launch(&name);
        assert!(f.scheduler.tick(&f.store, &f.runtime, at(61)).is_err());
        // Down past the launch grace and past the check's timeout; no
        // terminal ever appears and no stop was ever requested.
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(153)).unwrap();
        assert_eq!(firings(&f), [(routine.seq, 1)]);
        let text = firing_text_of_occurrence(&f, routine.seq, 1);
        assert!(text.contains("lost: exit code unknown"), "{text}");
        assert!(!text.contains("timeout"), "{text}");
        // Never sent again: the occurrence keeps its one firing and its one
        // row. (The occurrence that fell due while the service was down is
        // launched on its own — that is a catch-up, not a resend.)
        fresh.tick(&f.store, &f.runtime, at(154)).unwrap();
        assert_eq!(
            firings(&f)
                .iter()
                .filter(|(seq, occurrence)| *seq == routine.seq && *occurrence == 1)
                .count(),
            1
        );
        assert_eq!(
            f.store
                .list_wake_runs(Some(&f.project))
                .unwrap()
                .iter()
                .filter(|row| row.occurrence == 1)
                .count(),
            1
        );
    }

    #[test]
    fn a_refusal_recorded_before_until_settles_failed_after_a_restart() {
        let mut f = fixture();
        let until = at(120).to_rfc3339();
        let wait = write_wake(
            &mut f,
            json!({"run": {"command": ["job"]}, "until": &until}),
        );
        // The launch is refused before `until`; the refusal is persisted, and
        // the crash keeps the `failed` firing from ever being appended.
        f.store
            .insert_wake_run(&WakeRunRow {
                project_id: f.project.clone(),
                wake_seq: wait.seq,
                occurrence: 1,
                name: term_name(&f, wait.seq),
                started_ms: 1_000,
                finished_ms: None,
                exit_code: None,
                signal: None,
                timed_out: false,
                settled: None,
                refusal: Some("the mock refuses this launch".into()),
            })
            .unwrap();
        // The restart is past `until`: the recorded decision is settled first
        // — failed, from the stored reason — and no deadline word follows.
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(121)).unwrap();
        assert_eq!(firings(&f), [(wait.seq, 1)]);
        assert_eq!(
            endings(&f),
            ["failed"],
            "the recorded refusal, never a deadline"
        );
        assert!(firing_text_of(&f, wait.seq).contains("the mock refuses this launch"));
        assert!(open_wakes(&mut f).is_empty());
        assert!(
            !wake_calls(&f)
                .iter()
                .any(|call| call.starts_with("wake-launch:")),
            "a refused occurrence is never launched again"
        );
    }

    #[test]
    fn a_failed_firing_already_committed_never_replays_under_a_changed_roster() {
        let mut f = fixture();
        let wait = write_wake(&mut f, json!({"run": {"command": ["job"]}}));
        // The `failed` firing is committed; the crash leaves the row
        // unfinished with its recorded refusal.
        f.store
            .insert_wake_run(&WakeRunRow {
                project_id: f.project.clone(),
                wake_seq: wait.seq,
                occurrence: 1,
                name: term_name(&f, wait.seq),
                started_ms: 1_000,
                finished_ms: None,
                exit_code: None,
                signal: None,
                timed_out: false,
                settled: None,
                refusal: Some("the mock refuses this launch".into()),
            })
            .unwrap();
        let bot = f.bot.clone();
        f.store
            .append_project(
                &f.project,
                AppendRequest {
                    author: RUNTIME_AUTHOR,
                    content: &json!({
                        "type": "wake_event", "source_seq": wait.seq,
                        "mentions": [bot.as_str()],
                        "text": "CI finished — job could not start (the mock refuses this launch)",
                        "wake_event": {"ending": "failed", "occurrence": 1}
                    })
                    .to_string(),
                    idempotency_key: &format!("wake:{}:{}:1", f.project, wait.seq),
                    allow_runtime_author: true,
                },
            )
            .unwrap();
        // The recipient then leaves the roster: a rebuild under the current
        // roster would carry different mentions under the committed key.
        set_roster(&mut f, false);
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(1)).unwrap();
        assert_eq!(firings(&f).len(), 1, "the committed firing is not rebuilt");
        assert_eq!(endings(&f), ["failed"]);
        assert!(
            !wake_calls(&f)
                .iter()
                .any(|call| call.starts_with("wake-launch:")),
            "a decided occurrence is never launched again"
        );
        assert!(open_wakes(&mut f).is_empty(), "no second wake");
    }

    #[test]
    fn a_timeout_stop_that_crashed_reports_a_natural_exit() {
        let mut f = fixture();
        let wait = write_wake(
            &mut f,
            json!({"run": {"command": ["slow"], "timeout_secs": 1}}),
        );
        let name = term_name(&f, wait.seq);
        tick(&mut f, &[], at(1));
        f.runtime.fail_kills(&name);
        // The stop intent is persisted; the kill is never sent (the tick
        // fails and memory resets), and the command then ends on its own.
        assert!(f.scheduler.tick(&f.store, &f.runtime, at(2)).is_err());
        assert!(f.store.list_wake_runs(Some(&f.project)).unwrap()[0].timed_out);
        f.runtime.allow_kills(&name);
        // It ends after the due time: 1.5 s after its start, the timeout being 1 s.
        let started_ms = f.store.list_wake_runs(Some(&f.project)).unwrap()[0].started_ms;
        f.runtime
            .finish_terminal_at(&name, Some(0), "exited", started_ms + 1_500);
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(3)).unwrap();
        assert_eq!(firings(&f), [(wait.seq, 1)]);
        let text = firing_text_of(&f, wait.seq);
        assert!(text.contains("exited 0"), "{text}");
        assert!(text.contains("past the timeout"), "{text}");
        assert!(!text.contains("killed"), "{text}");
    }

    #[test]
    fn a_gated_check_exiting_after_its_timeout_never_fires_the_gate() {
        let mut f = fixture();
        let routine = write_wake(
            &mut f,
            json!({"every": 600, "when": "success", "run": {"command": ["check"], "timeout_secs": 1}}),
        );
        let name = term_name(&f, routine.seq);
        tick(&mut f, &[], at(601));
        f.runtime.fail_kills(&name);
        assert!(f.scheduler.tick(&f.store, &f.runtime, at(602)).is_err());
        assert!(f.store.list_wake_runs(Some(&f.project)).unwrap()[0].timed_out);
        f.runtime.allow_kills(&name);
        // A success exit, but only after the stop was requested: the check
        // never completed, so the gate is not consulted.
        let started_ms = f.store.list_wake_runs(Some(&f.project)).unwrap()[0].started_ms;
        f.runtime
            .finish_terminal_at(&name, Some(0), "exited", started_ms + 1_500);
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(603)).unwrap();
        assert!(firings(&f).is_empty(), "a stopped check fires nothing");
        assert_eq!(
            f.store.list_wake_runs(Some(&f.project)).unwrap()[0].settled,
            Some(Settled::Skipped)
        );
        assert_eq!(open_wakes(&mut f), [routine.seq]);
    }

    #[test]
    fn a_timeout_stop_with_no_usable_evidence_says_so() {
        let mut f = fixture();
        let wait = write_wake(
            &mut f,
            json!({"run": {"command": ["slow"], "timeout_secs": 1}}),
        );
        let name = term_name(&f, wait.seq);
        tick(&mut f, &[], at(1));
        f.runtime.fail_kills(&name);
        assert!(f.scheduler.tick(&f.store, &f.runtime, at(2)).is_err());
        f.runtime.allow_kills(&name);
        // The terminal is never seen again: no exit, no kill report — the
        // stop is stated and the ending stays unconfirmed, never a kill.
        f.runtime.drop_terminal(&name);
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(40)).unwrap();
        assert_eq!(firings(&f), [(wait.seq, 1)]);
        let text = firing_text_of(&f, wait.seq);
        assert!(text.contains("how it ended is unconfirmed"), "{text}");
        assert!(!text.contains("killed"), "{text}");
    }

    #[test]
    fn a_failing_room_does_not_hold_another_room_s_cleanup_back() {
        let mut f = fixture();
        let elsewhere = f
            .store
            .create_project("Elsewhere", &[f.bot.clone()])
            .unwrap();
        let a = write_wake(&mut f, json!({"run": {"command": ["job"]}}));
        let bot = f.bot.clone();
        let b = f
            .store
            .append_project(
                &elsewhere.id,
                AppendRequest {
                    author: &bot,
                    content: &json!({
                        "text": "CI finished",
                        "wake": {"to": [bot.as_str()], "run": {"command": ["job"]}}
                    })
                    .to_string(),
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        tick(&mut f, &[], at(1)); // the start sync tracks both Projects; both launch
        let name_a = term_name(&f, a.seq);
        let name_b = wake_terminal_name(f.store.root(), &elsewhere.id, b.seq, 1).unwrap();
        let _cancel_b = f
            .store
            .append_project(
                &elsewhere.id,
                AppendRequest {
                    author: &bot,
                    content: &json!({
                        "text": "stop", "cancel": true,
                        "reply_to": b.seq
                    })
                    .to_string(),
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        let _cancel_a = write_record(
            &mut f,
            json!({"text": "stop", "reply_to": a.seq, "cancel": true}),
        );
        // One observation in one Project fails; the other Project's canceled
        // command is still stopped, and the failure is kept for the report.
        f.runtime.fail_facts(&name_b);
        assert!(
            f.scheduler.tick(&f.store, &f.runtime, at(2)).is_err(),
            "the failed lookup is retained"
        );
        assert!(wake_calls(&f).contains(&format!("wake-kill:{name_a}")));
        assert!(
            !wake_calls(&f).contains(&format!("wake-kill:{name_b}")),
            "the failing Project's rows are kept for a good tick"
        );
        f.runtime.allow_facts(&name_b);
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(3)).unwrap();
        assert!(wake_calls(&f).contains(&format!("wake-kill:{name_b}")));
    }

    #[test]
    fn a_failed_evaluation_keeps_its_terminals_from_the_sweep() {
        let mut f = fixture();
        let wait = write_wake(
            &mut f,
            json!({"run": {"command": ["longjob"], "timeout_secs": 3600}}),
        );
        let name = term_name(&f, wait.seq);
        tick(&mut f, &[], at(1));
        f.runtime.fail_facts(&name);
        // Past a sweep interval the observation still fails: the sweep has no
        // projection for the Project and leaves its claimed terminal alone.
        assert!(f.scheduler.tick(&f.store, &f.runtime, at(15)).is_err());
        assert!(f.runtime.terms.borrow()[&name].live);
        assert!(
            !wake_calls(&f)
                .iter()
                .any(|call| call.starts_with("wake-kill:")),
            "the sweep never acts without the projection"
        );
        f.runtime.allow_facts(&name);
        let mut fresh = WakeScheduler::default();
        fresh.tick(&f.store, &f.runtime, at(16)).unwrap();
        assert!(
            f.runtime.terms.borrow()[&name].live,
            "still claimed, still running"
        );
        assert_eq!(f.store.list_wake_runs(Some(&f.project)).unwrap().len(), 1);
    }

    #[test]
    fn worker_wake_respects_pause_trigger_and_on_failure_notify() {
        let mut f = fixture();
        let w = write_wake(
            &mut f,
            json!({
                "every": 60,
                "worker": {
                    "command": ["trae", "run", "{prompt}"],
                    "prompt": "check nightly metrics",
                    "notify": "on_failure"
                }
            }),
        );
        // Pause before the first scheduled tick: no Worker spawns on cadence.
        write_record(
            &mut f,
            json!({"text": "pause", "reply_to": w.seq, "wake_control": "pause"}),
        );
        tick(&mut f, &[], at(65));
        assert!(f.store.list_workers(None).unwrap().is_empty());

        // Manual trigger runs immediately even while paused, spawning an isolated Worker.
        write_record(
            &mut f,
            json!({"text": "run now", "reply_to": w.seq, "wake_control": "trigger"}),
        );
        tick(&mut f, &[], at(66));
        let workers = f.store.list_workers(None).unwrap();
        assert_eq!(workers.len(), 1);
        let first = &workers[0];
        assert_eq!(first.command, vec!["trae", "run", "{prompt}"]);

        // Settling Done with notify=on_failure leaves the caller inbox empty.
        f.store
            .settle_worker(
                &first.id,
                crate::core::WorkerState::Done,
                Some(0),
                None,
                Some("all green"),
            )
            .unwrap();
        assert!(
            f.store.inbox(&f.project, &f.bot, false).unwrap().is_empty(),
            "on_failure should stay quiet on WorkerState::Done"
        );

        // Resume, trigger again, and settle Failed: caller inbox receives worker_done.
        write_record(
            &mut f,
            json!({"text": "resume", "reply_to": w.seq, "wake_control": "resume"}),
        );
        write_record(
            &mut f,
            json!({"text": "run again", "reply_to": w.seq, "wake_control": "trigger"}),
        );
        tick(&mut f, &[], at(67));
        let workers = f.store.list_workers(None).unwrap();
        assert_eq!(workers.len(), 2);
        let second = workers.iter().find(|wk| wk.id != first.id).unwrap();
        f.store
            .settle_worker(
                &second.id,
                crate::core::WorkerState::Failed,
                Some(1),
                None,
                Some("boom"),
            )
            .unwrap();
        let unread = f.store.inbox(&f.project, &f.bot, false).unwrap();
        assert_eq!(unread.len(), 1, "on_failure must wake caller on failure");
    }

    #[test]
    fn a_manual_cron_precheck_uses_its_launch_time_not_a_cron_index() {
        let mut f = fixture();
        let wake = write_wake(
            &mut f,
            json!({
                "cron": "0 1 * * *",
                "tz": "Asia/Shanghai",
                "run": {"command": ["check"]}
            }),
        );
        let trigger = write_record(
            &mut f,
            json!({"text": "run now", "reply_to": wake.seq, "wake_control": "trigger"}),
        );
        tick(&mut f, &[], at(1));
        let row = f.store.list_wake_runs(Some(&f.project)).unwrap().remove(0);
        assert_eq!(row.occurrence, MANUAL_OCCURRENCE_BASE + trigger.seq);
        f.runtime
            .finish_terminal_at(&row.name, Some(0), "exited", row.started_ms + 100);
        tick(&mut f, &[], at(2));
        assert_eq!(firings(&f), [(wake.seq, row.occurrence)]);
        let firing = f
            .store
            .read_project(&f.project, 0, None)
            .unwrap()
            .into_iter()
            .find(|record| {
                serde_json::from_str::<serde_json::Value>(record.content.get())
                    .is_ok_and(|value| value["type"] == "wake_event")
            })
            .unwrap();
        let content: serde_json::Value = serde_json::from_str(firing.content.get()).unwrap();
        assert_eq!(
            content["wake_event"]["scheduled_for"],
            chrono::DateTime::<chrono::Utc>::from_timestamp_millis(row.started_ms as i64)
                .unwrap()
                .to_rfc3339()
        );
    }

    #[test]
    fn manual_triggers_do_not_shift_scheduled_progress_even_after_restart() {
        for command in [false, true] {
            for restart in [false, true] {
                let mut f = fixture();
                let mut clause = json!({"every": 60});
                if command {
                    clause["run"] = json!({"command": ["check"]});
                }
                let wake = write_wake(&mut f, clause);
                let trigger = write_record(
                    &mut f,
                    json!({"text": "run now", "reply_to": wake.seq, "wake_control": "trigger"}),
                );
                tick(&mut f, &[], at(1));
                if command {
                    let row = f.store.list_wake_runs(Some(&f.project)).unwrap().remove(0);
                    f.runtime.finish_terminal_at(
                        &row.name,
                        Some(0),
                        "exited",
                        row.started_ms + 100,
                    );
                }
                if restart {
                    // Simulate progress written by the old scheduler as well.
                    f.store
                        .set_wake_attempted(
                            &f.project,
                            wake.seq,
                            MANUAL_OCCURRENCE_BASE + trigger.seq,
                        )
                        .unwrap();
                    f.scheduler = WakeScheduler::default();
                }
                tick(&mut f, &[], at(2));
                tick(&mut f, &[], at(61));
                if command {
                    let rows = f.store.list_wake_runs(Some(&f.project)).unwrap();
                    assert!(
                        rows.iter().any(|row| row.occurrence == 1),
                        "scheduled command after manual trigger"
                    );
                } else {
                    assert!(
                        firings(&f).contains(&(wake.seq, 1)),
                        "scheduled firing after manual trigger"
                    );
                }
            }
        }
    }

    #[test]
    fn denied_wake_worker_fires_once_without_creating_a_task_or_retrying() {
        let mut f = fixture();
        let mut policy = crate::store::worker_policy::WorkerPolicy::default();
        f.store
            .save_worker_policy(&mut policy, crate::core::OWNER_AUTHOR)
            .unwrap();
        let wake = write_wake(
            &mut f,
            json!({
                "every": 60,
                "worker": {"command": ["unapproved-command"], "prompt": "Check"}
            }),
        );
        tick(&mut f, &[], at(61));
        tick(&mut f, &[], at(62));
        assert_eq!(firings(&f), [(wake.seq, 1)]);
        assert!(f.store.list_workers(None).unwrap().is_empty());
        assert!(f
            .store
            .list_tasks(Some(&f.project), None)
            .unwrap()
            .is_empty());
        assert!(firing_text_of(&f, wake.seq).contains("could not start Worker"));
    }

    #[test]
    fn a_closed_tagged_task_fails_the_wake_without_relaunching_or_retrying() {
        let mut f = fixture();
        let wake = write_wake(
            &mut f,
            json!({"every": 60, "worker": {"command": ["mock"], "prompt": "Check"}}),
        );
        let task = f
            .store
            .create_task(
                &f.project,
                "Previously created",
                "",
                &["wake".into(), format!("wake-{}-1", wake.seq)],
            )
            .unwrap();
        f.store
            .transition_task(
                &task.id,
                crate::core::TaskStatus::Canceled,
                "Owner canceled",
                crate::core::OWNER_AUTHOR,
                "",
            )
            .unwrap();
        tick(&mut f, &[], at(61));
        tick(&mut f, &[], at(62));
        assert_eq!(firings(&f), [(wake.seq, 1)]);
        assert_eq!(endings(&f), ["failed"]);
        assert!(firing_text_of(&f, wake.seq).contains("is closed"));
        assert!(f.store.list_workers(None).unwrap().is_empty());
        assert_eq!(f.store.list_tasks(Some(&f.project), None).unwrap().len(), 1);
        assert!(f
            .store
            .get_task(&task.id)
            .unwrap()
            .unwrap()
            .status
            .is_closed());
    }
}
