//! The wake scheduler's runtime bookkeeping in SQLite
//! (docs/architecture/wakes.md), beside `dispatch_db.rs`: the `wake_runs`
//! and `wake_progress` methods — the intent persisted before a launch, its
//! observed end, any recorded refusal, its settle decision, and how far
//! each wake has run. The rows' shapes live in `wake_rows.rs`; the
//! scheduler owns the decisions, this file only keeps them recoverable.

use super::wake_rows::{read_wake_run_row, WakeEnd, WakeRunRow};
use super::Store;
use anyhow::Result;
use rusqlite::{params, OptionalExtension};

/// Existing workspaces already carry user_version 5, so the tables are
/// created idempotently from the scheduler's start sync rather than the
/// schema. The partial index carries the unfinished-or-unsettled predicate
/// the per-tick and cleanup queries search, in the existing key order.
const WAKE_TABLES: &str = "CREATE TABLE IF NOT EXISTS wake_runs (\
     room_id TEXT NOT NULL, wake_seq INTEGER NOT NULL, occurrence INTEGER NOT NULL, \
     name TEXT NOT NULL, started_ms INTEGER NOT NULL, finished_ms INTEGER, \
     exit_code INTEGER, signal INTEGER, timed_out INTEGER NOT NULL DEFAULT 0, \
     settled TEXT, refusal TEXT, \
     PRIMARY KEY (room_id, wake_seq, occurrence));\
     CREATE TABLE IF NOT EXISTS wake_progress (\
     room_id TEXT NOT NULL, wake_seq INTEGER NOT NULL, attempted INTEGER NOT NULL, \
     PRIMARY KEY (room_id, wake_seq))";

const WAKE_INDEX: &str = "CREATE INDEX IF NOT EXISTS wake_runs_unfinished ON wake_runs (\
     room_id, wake_seq, occurrence) \
     WHERE finished_ms IS NULL OR settled IS NULL";

impl Store {
    /// Creates the wake tables on workspaces opened before they existed:
    /// tables first, then the compat columns, then the index that needs
    /// them. Each step takes its own connection guard — the guard must never
    /// be held across the other steps, which lock it again.
    pub fn ensure_wake_runs(&self) -> Result<()> {
        self.conn()?.execute_batch(WAKE_TABLES)?;
        self.migrate_wake_run_columns()?;
        self.conn()?.execute_batch(WAKE_INDEX)?;
        Ok(())
    }

    /// Adds `timed_out`, `settled`, and `refusal` to a `wake_runs` table
    /// created before they existed, as `migrate_deliveries_attempts` does
    /// for `deliveries.attempts`. No row is backfilled: a finished legacy
    /// row stays unsettled and is reconciled once by the scheduler — a
    /// closed wake settles silently, an open wake recovers its firing if
    /// the Records lack it.
    fn migrate_wake_run_columns(&self) -> Result<()> {
        let conn = self.conn()?;
        let columns: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_info('wake_runs')")?
            .query_map([], |r| r.get(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for (column, decl) in [
            ("timed_out", "INTEGER NOT NULL DEFAULT 0"),
            ("settled", "TEXT"),
            ("refusal", "TEXT"),
        ] {
            if !columns.iter().any(|name| name == column) {
                conn.execute(
                    &format!("ALTER TABLE wake_runs ADD COLUMN {column} {decl}"),
                    [],
                )?;
            }
        }
        Ok(())
    }

    /// Persists a launch intent before the launch; false when a row for this
    /// `(room, wake, occurrence)` already exists, so a replay never re-launches.
    pub fn insert_wake_run(&self, row: &WakeRunRow) -> Result<bool> {
        self.ensure_wake_runs()?;
        let inserted = self.conn()?.execute(
            "INSERT OR IGNORE INTO wake_runs \
             (room_id, wake_seq, occurrence, name, started_ms, finished_ms, exit_code, \
              signal, timed_out, settled, refusal) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                row.room_id,
                row.wake_seq as i64,
                row.occurrence as i64,
                row.name,
                row.started_ms as i64,
                row.finished_ms.map(|ms| ms as i64),
                row.exit_code,
                row.signal,
                row.timed_out as i64,
                row.settled.map(|settled| settled.as_str()),
                row.refusal,
            ],
        )?;
        Ok(inserted == 1)
    }

    /// Records one occurrence's observed end and the decision it settled on.
    pub fn finish_wake_run(
        &self,
        room_id: &str,
        wake_seq: u64,
        occurrence: u64,
        end: WakeEnd,
    ) -> Result<()> {
        self.ensure_wake_runs()?;
        self.conn()?.execute(
            "UPDATE wake_runs SET finished_ms = ?4, exit_code = ?5, signal = ?6, \
             timed_out = ?7, settled = ?8 \
             WHERE room_id = ?1 AND wake_seq = ?2 AND occurrence = ?3",
            params![
                room_id,
                wake_seq as i64,
                occurrence as i64,
                end.finished_ms.map(|ms| ms as i64),
                end.exit_code,
                end.signal,
                end.timed_out as i64,
                end.settled.as_str(),
            ],
        )?;
        Ok(())
    }

    /// Records on the intent row that this launch provably started nothing:
    /// the refusal and its reason become the durable decision, and the row is
    /// never launched again — the `failed` firing is appended from it.
    pub fn record_wake_run_refusal(
        &self,
        room_id: &str,
        wake_seq: u64,
        occurrence: u64,
        reason: &str,
    ) -> Result<()> {
        self.ensure_wake_runs()?;
        self.conn()?.execute(
            "UPDATE wake_runs SET refusal = ?4 \
             WHERE room_id = ?1 AND wake_seq = ?2 AND occurrence = ?3",
            params![room_id, wake_seq as i64, occurrence as i64, reason],
        )?;
        Ok(())
    }

    /// Marks that this run was killed for exceeding its `timeout_secs`, so a
    /// restart settles it as skipped instead of judging it lost.
    pub fn mark_wake_run_timed_out(
        &self,
        room_id: &str,
        wake_seq: u64,
        occurrence: u64,
    ) -> Result<()> {
        self.ensure_wake_runs()?;
        self.conn()?.execute(
            "UPDATE wake_runs SET timed_out = 1 \
             WHERE room_id = ?1 AND wake_seq = ?2 AND occurrence = ?3",
            params![room_id, wake_seq as i64, occurrence as i64],
        )?;
        Ok(())
    }

    /// Removes a launch row that never started: a refused launch leaves no
    /// row behind, the `failed` firing is the trace.
    pub fn delete_wake_run(&self, room_id: &str, wake_seq: u64, occurrence: u64) -> Result<()> {
        self.ensure_wake_runs()?;
        self.conn()?.execute(
            "DELETE FROM wake_runs WHERE room_id = ?1 AND wake_seq = ?2 AND occurrence = ?3",
            params![room_id, wake_seq as i64, occurrence as i64],
        )?;
        Ok(())
    }

    /// The one row of this wake that is unfinished or unsettled — the launch
    /// whose answer is owed, or the command still out — searched on the
    /// partial index of what is unfinished, so the per-tick path neither
    /// scans the table nor walks settled history. `None` when every launch
    /// of the wake is settled history.
    pub fn unfinished_wake_run(&self, room_id: &str, wake_seq: u64) -> Result<Option<WakeRunRow>> {
        self.ensure_wake_runs()?;
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT room_id, wake_seq, occurrence, name, started_ms, finished_ms, exit_code, \
             signal, timed_out, settled, refusal FROM wake_runs \
             WHERE room_id = ?1 AND wake_seq = ?2 AND (finished_ms IS NULL OR settled IS NULL) \
             ORDER BY occurrence LIMIT 1",
        )?;
        stmt.query_row(params![room_id, wake_seq as i64], read_wake_run_row)
            .optional()
            .map_err(Into::into)
    }

    /// Whether an unfinished row claims this exact occurrence — the sweep's
    /// ownership test: a claimed terminal belongs to its row's own flow; an
    /// unclaimed one nobody may still need. Searched on the same partial
    /// index by the full key.
    pub fn unfinished_wake_run_claiming(
        &self,
        room_id: &str,
        wake_seq: u64,
        occurrence: u64,
    ) -> Result<Option<WakeRunRow>> {
        self.ensure_wake_runs()?;
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT room_id, wake_seq, occurrence, name, started_ms, finished_ms, exit_code, \
             signal, timed_out, settled, refusal FROM wake_runs \
             WHERE room_id = ?1 AND wake_seq = ?2 AND occurrence = ?3 \
             AND (finished_ms IS NULL OR settled IS NULL)",
        )?;
        stmt.query_row(
            params![room_id, wake_seq as i64, occurrence as i64],
            read_wake_run_row,
        )
        .optional()
        .map_err(Into::into)
    }

    /// Whether any launch row is unfinished or unsettled — the idle exit's
    /// in-flight-work test, searched on the partial index.
    pub fn has_unfinished_wake_run(&self) -> Result<bool> {
        self.ensure_wake_runs()?;
        let conn = self.conn()?;
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM wake_runs \
             WHERE finished_ms IS NULL OR settled IS NULL)",
            [],
            |row| row.get(0),
        )
        .map_err(Into::into)
    }

    /// Every row the unfinished-or-unsettled predicate claims, across the
    /// Rooms, in launch order: what the row-driven cleanup reconciles — a
    /// finished-but-unsettled legacy row included, so a closed wake settles
    /// silently and an open wake still recovers its firing.
    pub fn unfinished_wake_runs(&self) -> Result<Vec<WakeRunRow>> {
        self.ensure_wake_runs()?;
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT room_id, wake_seq, occurrence, name, started_ms, finished_ms, exit_code, \
             signal, timed_out, settled, refusal FROM wake_runs \
             WHERE finished_ms IS NULL OR settled IS NULL \
             ORDER BY room_id, wake_seq, occurrence",
        )?;
        let rows = stmt.query_map([], read_wake_run_row)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    /// Every launch row, one Room's when filtered, in launch order.
    pub fn list_wake_runs(&self, room_filter: Option<&str>) -> Result<Vec<WakeRunRow>> {
        self.ensure_wake_runs()?;
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT room_id, wake_seq, occurrence, name, started_ms, finished_ms, exit_code, \
             signal, timed_out, settled, refusal FROM wake_runs \
             WHERE (?1 IS NULL OR room_id = ?1) ORDER BY room_id, wake_seq, occurrence",
        )?;
        let rows = stmt.query_map(params![room_filter], read_wake_run_row)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    /// How far a wake has run, across restarts; 0 when it never advanced.
    pub fn wake_attempted(&self, room_id: &str, wake_seq: u64) -> Result<u64> {
        self.ensure_wake_runs()?;
        let attempted: Option<i64> = self
            .conn()?
            .query_row(
                "SELECT attempted FROM wake_progress WHERE room_id = ?1 AND wake_seq = ?2",
                params![room_id, wake_seq as i64],
                |r| r.get(0),
            )
            .optional()?;
        Ok(attempted.unwrap_or(0) as u64)
    }

    /// Records how far a wake has run; monotonically takes the maximum.
    pub fn set_wake_attempted(&self, room_id: &str, wake_seq: u64, attempted: u64) -> Result<()> {
        self.ensure_wake_runs()?;
        self.conn()?.execute(
            "INSERT INTO wake_progress (room_id, wake_seq, attempted) VALUES (?1, ?2, ?3) \
             ON CONFLICT(room_id, wake_seq) \
             DO UPDATE SET attempted = MAX(attempted, excluded.attempted)",
            params![room_id, wake_seq as i64, attempted as i64],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::wake_rows::Settled;
    use super::*;

    #[test]
    fn wake_run_rows_round_trip_and_guard_their_key() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let row = WakeRunRow {
            room_id: "room-1".into(),
            wake_seq: 12,
            occurrence: 3,
            name: "tr-wake-ab".into(),
            started_ms: 1_000,
            finished_ms: None,
            exit_code: None,
            signal: None,
            timed_out: false,
            settled: None,
            refusal: None,
        };
        assert!(store.insert_wake_run(&row).unwrap());
        assert!(!store.insert_wake_run(&row).unwrap());
        // The unfinished row is found by wake, and only the unfinished one.
        assert_eq!(
            store.unfinished_wake_run("room-1", 12).unwrap().unwrap(),
            row
        );
        assert!(store.unfinished_wake_run("room-1", 13).unwrap().is_none());
        assert!(
            store
                .unfinished_wake_run_claiming("room-1", 12, 3)
                .unwrap()
                .is_some(),
            "an unsettled row claims its occurrence"
        );
        store
            .record_wake_run_refusal("room-1", 12, 3, "hc refused the launch: no such file")
            .unwrap();
        assert_eq!(
            store
                .unfinished_wake_run("room-1", 12)
                .unwrap()
                .unwrap()
                .refusal
                .as_deref(),
            Some("hc refused the launch: no such file")
        );
        store
            .finish_wake_run(
                "room-1",
                12,
                3,
                WakeEnd {
                    finished_ms: Some(1_500),
                    exit_code: Some(0),
                    signal: Some(9),
                    timed_out: true,
                    settled: Settled::Fired,
                },
            )
            .unwrap();
        assert!(store.unfinished_wake_run("room-1", 12).unwrap().is_none());
        // The claim lookup answers for the exact occurrence: claimed while
        // unsettled, unclaimed once the decision is persisted.
        assert!(
            store
                .unfinished_wake_run_claiming("room-1", 12, 3)
                .unwrap()
                .is_none(),
            "a settled row claims nothing"
        );
        let listed = store.list_wake_runs(Some("room-1")).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].finished_ms, Some(1_500));
        assert_eq!(listed[0].exit_code, Some(0));
        assert_eq!(listed[0].signal, Some(9));
        assert!(listed[0].timed_out);
        assert_eq!(listed[0].settled, Some(Settled::Fired));
        assert!(store.list_wake_runs(Some("other")).unwrap().is_empty());
        // The progress line survives on its own and only ever moves forward.
        assert_eq!(store.wake_attempted("room-1", 12).unwrap(), 0);
        store.set_wake_attempted("room-1", 12, 3).unwrap();
        store.set_wake_attempted("room-1", 12, 2).unwrap();
        assert_eq!(store.wake_attempted("room-1", 12).unwrap(), 3);
        assert_eq!(store.wake_attempted("room-1", 13).unwrap(), 0);
        // A row that never started leaves no evidence behind.
        store.delete_wake_run("room-1", 12, 3).unwrap();
        assert!(store.list_wake_runs(Some("room-1")).unwrap().is_empty());
    }

    #[test]
    fn a_wake_runs_table_in_the_old_shape_gains_the_new_columns() {
        let dir = tempfile::tempdir().unwrap();
        {
            // A workspace that ran the earlier wake scheduler: no `timed_out`,
            // `settled`, or `refusal` column yet.
            let conn = rusqlite::Connection::open(dir.path().join("tearoom.sqlite")).unwrap();
            conn.pragma_update(None, "user_version", 5u32).unwrap();
            conn.execute_batch(
                "CREATE TABLE counters (name TEXT PRIMARY KEY, value INTEGER NOT NULL);
                 CREATE TABLE room_tags (room_id TEXT NOT NULL, tag TEXT NOT NULL, PRIMARY KEY (room_id, tag));
                 CREATE TABLE rooms (
                     id TEXT PRIMARY KEY, number INTEGER NOT NULL UNIQUE, title TEXT NOT NULL,
                     kind TEXT NOT NULL DEFAULT 'project', parent TEXT NULL,
                     coordinator TEXT NULL, created TEXT NOT NULL
                 );
                 CREATE TABLE wake_runs (
                     room_id TEXT NOT NULL, wake_seq INTEGER NOT NULL, occurrence INTEGER NOT NULL,
                     name TEXT NOT NULL, started_ms INTEGER NOT NULL, finished_ms INTEGER,
                     exit_code INTEGER, signal INTEGER,
                     PRIMARY KEY (room_id, wake_seq, occurrence)
                 );
                 INSERT INTO wake_runs VALUES ('r', 7, 1, 'tr-wake-x', 10, NULL, NULL, NULL);",
            )
            .unwrap();
        }
        let store = Store::open(dir.path()).unwrap();
        store.ensure_wake_runs().unwrap();
        let row = store.unfinished_wake_run("r", 7).unwrap().unwrap();
        assert_eq!(row.occurrence, 1);
        assert!(!row.timed_out);
        assert_eq!(row.settled, None);
        assert_eq!(row.refusal, None);
        store.record_wake_run_refusal("r", 7, 1, "gone").unwrap();
        store
            .finish_wake_run(
                "r",
                7,
                1,
                WakeEnd {
                    finished_ms: Some(20),
                    exit_code: None,
                    signal: None,
                    timed_out: false,
                    settled: Settled::Skipped,
                },
            )
            .unwrap();
        let listed = store.list_wake_runs(Some("r")).unwrap();
        assert_eq!(listed[0].settled, Some(Settled::Skipped));
        assert_eq!(listed[0].refusal.as_deref(), Some("gone"));
    }

    /// A finished row of the old shape is not backfilled: it stays
    /// unsettled, the one predicate counts it, and the scheduler — not the
    /// migration — decides what its outcome was.
    #[test]
    fn a_finished_row_of_the_old_shape_is_reconciled_not_backfilled() {
        let dir = tempfile::tempdir().unwrap();
        {
            // A workspace that ran the earlier wake scheduler, with one
            // launch already finished under the old shape: no `settled`
            // column, so nothing says the row was decided.
            let conn = rusqlite::Connection::open(dir.path().join("tearoom.sqlite")).unwrap();
            conn.pragma_update(None, "user_version", 5u32).unwrap();
            conn.execute_batch(
                "CREATE TABLE counters (name TEXT PRIMARY KEY, value INTEGER NOT NULL);
                 CREATE TABLE room_tags (room_id TEXT NOT NULL, tag TEXT NOT NULL, PRIMARY KEY (room_id, tag));
                 CREATE TABLE rooms (
                     id TEXT PRIMARY KEY, number INTEGER NOT NULL UNIQUE, title TEXT NOT NULL,
                     kind TEXT NOT NULL DEFAULT 'project', parent TEXT NULL,
                     coordinator TEXT NULL, created TEXT NOT NULL
                 );
                 CREATE TABLE wake_runs (
                     room_id TEXT NOT NULL, wake_seq INTEGER NOT NULL, occurrence INTEGER NOT NULL,
                     name TEXT NOT NULL, started_ms INTEGER NOT NULL, finished_ms INTEGER,
                     exit_code INTEGER, signal INTEGER,
                     PRIMARY KEY (room_id, wake_seq, occurrence)
                 );
                 INSERT INTO wake_runs VALUES ('r', 7, 1, 'tr-wake-x', 10, 20, 0, NULL);",
            )
            .unwrap();
        }
        let store = Store::open(dir.path()).unwrap();
        store.ensure_wake_runs().unwrap();
        let listed = store.list_wake_runs(Some("r")).unwrap();
        assert_eq!(listed[0].finished_ms, Some(20));
        assert_eq!(listed[0].settled, None, "nothing was decided for it");
        assert!(
            store.has_unfinished_wake_run().unwrap(),
            "the one predicate counts it for the reconcile"
        );
        assert_eq!(
            store.unfinished_wake_runs().unwrap().len(),
            1,
            "the cleanup selection reaches it too"
        );
    }

    /// The unfinished-or-unsettled queries search the partial index, never
    /// the table or the whole primary key: the hot path per wake, and the
    /// global cleanup pass per tick.
    #[test]
    fn the_unfinished_queries_search_the_partial_index() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        store.ensure_wake_runs().unwrap();
        let plan = |sql: &str| -> Vec<String> {
            store
                .conn()
                .unwrap()
                .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
                .unwrap()
                .query_map([], |row| row.get::<_, String>(3))
                .unwrap()
                .collect::<std::result::Result<Vec<_>, _>>()
                .unwrap()
        };
        let per_wake = plan(
            "SELECT occurrence FROM wake_runs WHERE room_id = 'r' AND wake_seq = 1 \
             AND (finished_ms IS NULL OR settled IS NULL) ORDER BY occurrence LIMIT 1",
        );
        assert!(
            per_wake
                .iter()
                .any(|line| line.contains("wake_runs_unfinished")),
            "{per_wake:?}"
        );
        let global = plan(
            "SELECT room_id FROM wake_runs WHERE finished_ms IS NULL \
             ORDER BY room_id, wake_seq, occurrence",
        );
        assert!(
            global
                .iter()
                .any(|line| line.contains("wake_runs_unfinished")),
            "{global:?}"
        );
    }
}
