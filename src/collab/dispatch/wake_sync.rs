//! The scheduler's memory of the Room streams (docs/architecture/wakes.md):
//! the per-Room cache of Records that can define, fire, or close a wake, the
//! tracked open wakes with how far each has run, and the resync that
//! re-derives them from the open-wake projection. `tick` in `wakes.rs` feeds
//! this module only new Records, so the per-tick cost follows new Records;
//! the only full read is at service start, whose row reconcile lives in
//! `wake_reconcile.rs`.

use super::super::wake_records::{project_open_wakes, OpenWake, WAKE_EVENT_TYPE};
use super::wake_reconcile::start_attempted;
use crate::core::{Record, Room};
use crate::store::Store;
use anyhow::Result;
use chrono::{DateTime, FixedOffset, Utc};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Scheduler state: the open wakes per Room and how far each has run, plus
/// the Records each tracked Room has seen. Built once at service start, then
/// advanced only from new Records. `rows_outstanding` is re-derived from the
/// `wake_runs` rows on every tick by the cleanup pass — any unfinished row
/// is in-flight work and keeps the service alive; `last_sweep` paces the
/// terminal sweep, which runs at every start and at least every ten seconds.
#[derive(Default)]
pub struct WakeScheduler {
    pub(super) rooms: BTreeMap<String, Vec<Tracked>>,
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

/// One command out in the Room.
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
            || self
                .rooms
                .values()
                .any(|wakes| wakes.iter().any(|t| !t.dormant || t.running.is_some()))
    }

    /// Clears every cached Room, Record, and sync mark. Memory never runs
    /// ahead of the Store: after a failed tick or a failed dispatcher pump,
    /// everything is re-read from the Store, as at a start — the pending
    /// cleanups included, which the next tick's pass re-derives from the
    /// `wake_runs` rows, and the sweep with them, re-observing its orphans.
    pub fn reset(&mut self) {
        self.rooms.clear();
        self.records.clear();
        self.synced = None;
        self.rows_outstanding = false;
        self.last_sweep = None;
        self.orphans.clear();
    }

    /// Extends the Room's cache with the closing/firing/defining Records it
    /// has not seen; seeing a Record twice is harmless.
    pub(super) fn absorb(&mut self, room_id: &str, records: &[Record]) {
        let cache = self.records.entry(room_id.to_owned()).or_default();
        for record in records {
            if matters(record) && cache.iter().all(|seen| seen.seq != record.seq) {
                cache.push(record.clone());
            }
        }
    }

    /// Re-derives the Room's tracked wakes from its cached Records: a wake
    /// that appeared is tracked from its own timestamp and from how far the
    /// Store says it has run, and the seqs of wakes that left the projection
    /// come back for the caller to drop — their unfinished rows carry the
    /// cleanup, which the pass recovers from the rows.
    pub(super) fn resync(
        &mut self,
        store: &Store,
        room: &Room,
        now: DateTime<Utc>,
    ) -> Result<Vec<u64>> {
        let records = self.records.get(&room.id).cloned().unwrap_or_default();
        let open = project_open_wakes(&records);
        for wake in open.iter() {
            if self.tracked(&room.id, wake.seq).is_none() {
                let written_at = records
                    .iter()
                    .find(|record| record.seq == wake.seq)
                    .and_then(|record| DateTime::parse_from_rfc3339(&record.at).ok())
                    .unwrap_or_else(|| now.fixed_offset());
                let attempted = start_attempted(store, &records, &room.id, wake.seq)?;
                self.rooms
                    .entry(room.id.clone())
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
            .open_seqs(&room.id)
            .into_iter()
            .filter(|seq| !open_seqs.contains(seq))
            .collect())
    }

    /// The one full read at service start: cache every Room's Records, track
    /// its open wakes, and report the closed ones as `(room, wake seq)`.
    pub(super) fn sync_at_start(
        sched: &mut Self,
        store: &Store,
        now: DateTime<Utc>,
    ) -> Result<Vec<(String, u64)>> {
        let mut gone = Vec::new();
        for room in store.list_rooms(&Default::default())? {
            let records = store.read(&room.id, 0, None)?;
            sched.absorb(&room.id, &records);
            gone.extend(
                sched
                    .resync(store, &room, now)?
                    .into_iter()
                    .map(|seq| (room.id.clone(), seq)),
            );
        }
        Ok(gone)
    }

    pub(super) fn tracked(&self, room_id: &str, seq: u64) -> Option<&Tracked> {
        self.rooms.get(room_id)?.iter().find(|t| t.wake.seq == seq)
    }

    pub(super) fn tracked_mut(&mut self, room_id: &str, seq: u64) -> Option<&mut Tracked> {
        self.rooms
            .get_mut(room_id)?
            .iter_mut()
            .find(|t| t.wake.seq == seq)
    }

    /// Records how far a wake has run — its highest handled occurrence in
    /// memory and in the Store, and the command now out for it, if any.
    pub(super) fn advance(
        &mut self,
        store: &Store,
        room_id: &str,
        seq: u64,
        attempted: u64,
        running: Option<Running>,
    ) -> Result<()> {
        if let Some(t) = self.tracked_mut(room_id, seq) {
            t.attempted = t.attempted.max(attempted);
            t.running = running;
        }
        store.set_wake_attempted(room_id, seq, attempted)
    }

    /// Drops a closed wake's tracking, after its command was dealt with.
    pub(super) fn drop_wake(&mut self, room_id: &str, seq: u64) {
        if let Some(wakes) = self.rooms.get_mut(room_id) {
            wakes.retain(|t| t.wake.seq != seq);
        }
    }

    pub(super) fn open_seqs(&self, room_id: &str) -> Vec<u64> {
        self.rooms
            .get(room_id)
            .map(|wakes| wakes.iter().map(|t| t.wake.seq).collect())
            .unwrap_or_default()
    }

    /// The Room's cached Records, for the reconcile's already-fired check.
    pub(super) fn cached(&self, room_id: &str) -> Vec<Record> {
        self.records.get(room_id).cloned().unwrap_or_default()
    }
}

/// Whether a Record can define, fire, or close a wake — the only Records the
/// scheduler keeps in its per-Room cache.
fn matters(record: &Record) -> bool {
    serde_json::from_str::<Value>(record.content.get())
        .map(|value| {
            value.get("wake").is_some()
                || value["type"] == WAKE_EVENT_TYPE
                || value.get("room_progress").is_some()
                || value.get("reply_to").is_some()
        })
        .unwrap_or(false)
}
