//! The scheduler's memory of the Project streams (docs/architecture/wakes.md):
//! the per-Project cache of Records that can define, fire, or close a wake, the
//! tracked open wakes with how far each has run, and the resync that
//! re-derives them from the open-wake projection. `tick` in `wakes.rs` feeds
//! this module only new Records, so the per-tick cost follows new Records;
//! the only full read is at service start, whose row reconcile lives in
//! `wake_reconcile.rs`.

use super::super::wake_records::{
    project_open_wakes, OpenWake, MANUAL_OCCURRENCE_BASE, WAKE_EVENT_TYPE,
};
use super::wake_reconcile::start_attempted;
use crate::core::{Project, Record};
use crate::store::Store;
use anyhow::Result;
use chrono::{DateTime, FixedOffset, Utc};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Scheduler state: the open wakes per Project and how far each has run, plus
/// the Records each tracked Project has seen. Built once at service start, then
/// advanced only from new Records. `rows_outstanding` is re-derived from the
/// `wake_runs` rows on every tick by the cleanup pass — any unfinished row
/// is in-flight work and keeps the service alive; `last_sweep` paces the
/// terminal sweep, which runs at every start and at least every ten seconds.
#[derive(Default)]
pub struct WakeScheduler {
    pub(super) projects: BTreeMap<String, Vec<Tracked>>,
    cursors: BTreeMap<String, u64>,
    pub(super) records: BTreeMap<String, Vec<Record>>,
    pub(super) synced: Option<std::path::PathBuf>,
    pub(super) rows_outstanding: bool,
    pub(super) last_sweep: Option<u64>,
    /// Orphan terminals the sweep has observed live, by address: kept until
    /// a later successful list shows them no longer live — an OK reply to a
    /// kill does not confirm the process has exited.
    pub(super) orphans: BTreeSet<String>,
}

/// What a finished-or-missing command reported.
pub(super) struct Ended {
    pub(super) run: Running,
    pub(super) exit_code: Option<i64>,
    pub(super) signal: Option<i64>,
    /// hc's own termination classification (`killed`, `exited`, `signaled`),
    /// carried beside the exit code and the signal as termination evidence.
    pub(super) reason: Option<String>,
    /// Whether `finished_ms` is hc's observed finish time rather than the
    /// observation instant a missing finish falls back to.
    pub(super) finish_observed: bool,
    pub(super) finished_ms: u64,
    pub(super) timed_out: bool,
    pub(super) output: Option<String>,
}

/// One command out in the Project.
#[derive(Clone, Copy, Debug)]
pub(super) struct Running {
    pub(super) occurrence: u64,
    pub(super) started_ms: u64,
    /// Set once this run was killed for exceeding its `timeout_secs`.
    pub(super) timed_out: bool,
}

/// One open wake and how far it has run.
#[derive(Debug)]
pub(super) struct Tracked {
    pub(super) wake: OpenWake,
    pub(super) written_at: DateTime<FixedOffset>,
    /// Highest occurrence index already fired, launched, or skipped past.
    pub(super) attempted: u64,
    pub(super) running: Option<Running>,
    /// No recipient left on the roster at the last tick: launches nothing,
    /// fires only its own end, and is never closed by a roster change.
    pub(super) dormant: bool,
}

impl WakeScheduler {
    /// Whether any wake still needs the service: the service must not
    /// idle-exit while a wake has a recipient or a command out, while any
    /// `wake_runs` row is unfinished — a running command, or a launch inside
    /// its grace, is in-flight work — or while an orphan the sweep has
    /// observed is still live. A settled row fences nothing: a late terminal
    /// is stopped by the sweep on the next activation.
    pub fn has_open(&self) -> bool {
        self.rows_outstanding
            || !self.orphans.is_empty()
            || self.projects.values().any(|wakes| {
                wakes.iter().any(|t| {
                    (!t.dormant && !t.wake.paused)
                        || !t.wake.pending_triggers.is_empty()
                        || t.running.is_some()
                })
            })
    }

    /// Whether any wake currently has a command running or an unfinished
    /// `wake_runs` row in flight (distinct from quiet standing schedules).
    pub fn has_running(&self) -> bool {
        self.rows_outstanding
            || self
                .projects
                .values()
                .any(|wakes| wakes.iter().any(|t| t.running.is_some()))
    }

    /// Clears every cached Project, Record, and sync mark. Memory never runs
    /// ahead of the Store: after a failed tick or a failed dispatcher pump,
    /// everything is re-read from the Store, as at a start — the pending
    /// cleanups included, which the next tick's pass re-derives from the
    /// `wake_runs` rows, and the sweep with them, re-observing its orphans.
    pub fn reset(&mut self) {
        self.projects.clear();
        self.cursors.clear();
        self.records.clear();
        self.synced = None;
        self.rows_outstanding = false;
        self.last_sweep = None;
        self.orphans.clear();
    }

    /// Extends the Project's cache with the closing/firing/defining Records it
    /// has not seen; seeing a Record twice is harmless.
    pub(super) fn absorb(&mut self, project_id: &str, records: &[Record]) {
        let cache = self.records.entry(project_id.to_owned()).or_default();
        for record in records {
            if matters(record) && cache.iter().all(|seen| seen.seq != record.seq) {
                cache.push(record.clone());
            }
        }
    }

    /// Re-derives the Project's tracked wakes from its cached Records: a wake
    /// that appeared is tracked from its own timestamp and from how far the
    /// Store says it has run, and the seqs of wakes that left the projection
    /// come back for the caller to drop — their unfinished rows carry the
    /// cleanup, which the pass recovers from the rows.
    pub(super) fn resync(
        &mut self,
        store: &Store,
        project: &Project,
        now: DateTime<Utc>,
    ) -> Result<Vec<u64>> {
        let records = self.records.get(&project.id).cloned().unwrap_or_default();
        let open = project_open_wakes(&records);
        for wake in open.iter() {
            if let Some(existing) = self.tracked_mut(&project.id, wake.seq) {
                existing.wake = wake.clone();
            } else {
                let written_at = records
                    .iter()
                    .find(|record| record.seq == wake.seq)
                    .and_then(|record| DateTime::parse_from_rfc3339(&record.at).ok())
                    .unwrap_or_else(|| now.fixed_offset());
                let attempted = start_attempted(store, &records, &project.id, wake.seq)?;
                self.projects
                    .entry(project.id.clone())
                    .or_default()
                    .push(Tracked {
                        wake: wake.clone(),
                        written_at,
                        attempted,
                        running: None,
                        dormant: false,
                    });
            }
        }
        let open_seqs: Vec<u64> = open.iter().map(|wake| wake.seq).collect();
        Ok(self
            .open_seqs(&project.id)
            .into_iter()
            .filter(|seq| !open_seqs.contains(seq))
            .collect())
    }

    /// Read new Project Records and report wakes that left the projection.
    pub(super) fn sync_projects(
        &mut self,
        store: &Store,
        now: DateTime<Utc>,
    ) -> Result<Vec<(String, u64)>> {
        let mut gone = Vec::new();
        for project in store.list_all_projects()? {
            let after = self.cursors.get(&project.id).copied().unwrap_or_default();
            let records = store.read_project(&project.id, after, None)?;
            let Some(last) = records.last() else { continue };
            self.cursors.insert(project.id.clone(), last.seq);
            self.absorb(&project.id, &records);
            gone.extend(
                self.resync(store, &project, now)?
                    .into_iter()
                    .map(|seq| (project.id.clone(), seq)),
            );
        }
        Ok(gone)
    }

    pub(super) fn tracked(&self, project_id: &str, seq: u64) -> Option<&Tracked> {
        self.projects
            .get(project_id)?
            .iter()
            .find(|t| t.wake.seq == seq)
    }

    pub(super) fn tracked_mut(&mut self, project_id: &str, seq: u64) -> Option<&mut Tracked> {
        self.projects
            .get_mut(project_id)?
            .iter_mut()
            .find(|t| t.wake.seq == seq)
    }

    /// Records how far a wake has run — its highest handled occurrence in
    /// memory and in the Store, and the command now out for it, if any.
    pub(super) fn advance(
        &mut self,
        store: &Store,
        project_id: &str,
        seq: u64,
        attempted: u64,
        running: Option<Running>,
    ) -> Result<()> {
        if let Some(t) = self.tracked_mut(project_id, seq) {
            if attempted < MANUAL_OCCURRENCE_BASE {
                t.attempted = t.attempted.max(attempted);
            }
            t.running = running;
        }
        if attempted < MANUAL_OCCURRENCE_BASE {
            store.set_wake_attempted(project_id, seq, attempted)?;
        }
        Ok(())
    }

    /// Drops a closed wake's tracking, after its command was dealt with.
    pub(super) fn drop_wake(&mut self, project_id: &str, seq: u64) {
        if let Some(wakes) = self.projects.get_mut(project_id) {
            wakes.retain(|t| t.wake.seq != seq);
        }
    }

    pub(super) fn open_seqs(&self, project_id: &str) -> Vec<u64> {
        self.projects
            .get(project_id)
            .map(|wakes| wakes.iter().map(|t| t.wake.seq).collect())
            .unwrap_or_default()
    }

    /// The Project's cached Records, for the reconcile's already-fired check.
    pub(super) fn cached(&self, project_id: &str) -> Vec<Record> {
        self.records.get(project_id).cloned().unwrap_or_default()
    }
}

/// Resolve reachable recipients and dormancy for a wake. For Task-bound wakes,
/// deleted Bots are filtered out, and one-shot Task waits still fire so a
/// deleted Bot never strands the Task in `waiting`.
pub(super) fn resolve_wake_recipients(
    store: &Store,
    wake: &OpenWake,
    roster: &[String],
    wait: bool,
) -> Result<(Vec<String>, bool)> {
    let on_task = wake.clause.task.is_some();
    let mut recipients = wake.recipients(roster);
    if on_task {
        let mut live = Vec::with_capacity(recipients.len());
        for id in recipients {
            if store.get_bot(&id)?.is_some() {
                live.push(id);
            }
        }
        recipients = live;
    }
    let dormant = !(on_task && wait) && wake.clause.worker.is_none() && recipients.is_empty();
    Ok((recipients, dormant))
}

/// Whether a Record can define, fire, or close a wake — the only Records the
/// scheduler keeps in its per-Project cache.
fn matters(record: &Record) -> bool {
    serde_json::from_str::<Value>(record.content.get())
        .map(|value| {
            value.get("wake").is_some()
                || value["type"] == WAKE_EVENT_TYPE
                || value.get("reply_to").is_some()
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collab::wake_validation::parse_wake_clause;

    #[test]
    fn has_running_ignores_quiet_standing_wakes() {
        let mut scheduler = WakeScheduler::default();
        let clause = parse_wake_clause(
            &serde_json::json!({
                "every": 600,
                "to": ["bot-1"],
            }),
            "bot-1",
            &|name| Some(name.to_owned()),
        )
        .unwrap();
        let wake = OpenWake {
            seq: 1,
            author: "bot-1".into(),
            text: "check ci".into(),
            clause,
            last_firing: None,
            paused: false,
            pending_triggers: Vec::new(),
        };
        let written_at = DateTime::parse_from_rfc3339("2026-12-19T00:00:00Z").unwrap();
        scheduler.projects.insert(
            "p-1".into(),
            vec![Tracked {
                wake,
                written_at,
                attempted: 0,
                running: None,
                dormant: false,
            }],
        );
        assert!(scheduler.has_open());
        assert!(!scheduler.has_running());

        scheduler.rows_outstanding = true;
        assert!(scheduler.has_running());
        scheduler.rows_outstanding = false;
        assert!(!scheduler.has_running());

        scheduler.projects.get_mut("p-1").unwrap()[0].running = Some(Running {
            occurrence: 1,
            started_ms: 1_000,
            timed_out: false,
        });
        assert!(scheduler.has_running());
    }
}
