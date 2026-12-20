//! Recoverable command-launch bookkeeping for Project Wakes.
//!
//! A row is inserted before `hc` is called. Its primary key prevents a
//! replay from launching the same `(project, wake, occurrence)` twice, and a
//! row left unfinished by a crash is what the reconcile adopts or settles.
use super::wake_rows::{read_wake_run_row, WakeEnd, WakeRunRow};
use super::Store;
use anyhow::Result;
use rusqlite::{params, OptionalExtension};

/// The unfinished-run condition shared by the partial index and every query
/// that reconciles against it.
const UNFINISHED: &str = "finished_ms IS NULL OR settled IS NULL";

impl Store {
    pub fn insert_wake_run(&self, row: &WakeRunRow) -> Result<bool> {
        let inserted = self.conn()?.execute(
            "INSERT OR IGNORE INTO wake_runs
               (project_id,wake_seq,occurrence,name,started_ms,finished_ms,exit_code,signal,timed_out,settled,refusal)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                row.project_id,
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

    pub fn finish_wake_run(
        &self,
        project_id: &str,
        wake_seq: u64,
        occurrence: u64,
        end: WakeEnd,
    ) -> Result<()> {
        self.conn()?.execute(
            "UPDATE wake_runs SET finished_ms=?4,exit_code=?5,signal=?6,timed_out=?7,settled=?8
             WHERE project_id=?1 AND wake_seq=?2 AND occurrence=?3",
            params![
                project_id,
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

    pub fn record_wake_run_refusal(
        &self,
        project_id: &str,
        wake_seq: u64,
        occurrence: u64,
        reason: &str,
    ) -> Result<()> {
        self.conn()?.execute(
            "UPDATE wake_runs SET refusal=?4 WHERE project_id=?1 AND wake_seq=?2 AND occurrence=?3",
            params![project_id, wake_seq as i64, occurrence as i64, reason],
        )?;
        Ok(())
    }

    pub fn mark_wake_run_timed_out(
        &self,
        project_id: &str,
        wake_seq: u64,
        occurrence: u64,
    ) -> Result<()> {
        self.conn()?.execute(
            "UPDATE wake_runs SET timed_out=1 WHERE project_id=?1 AND wake_seq=?2 AND occurrence=?3",
            params![project_id, wake_seq as i64, occurrence as i64],
        )?;
        Ok(())
    }

    pub fn delete_wake_run(&self, project_id: &str, wake_seq: u64, occurrence: u64) -> Result<()> {
        self.conn()?.execute(
            "DELETE FROM wake_runs WHERE project_id=?1 AND wake_seq=?2 AND occurrence=?3",
            params![project_id, wake_seq as i64, occurrence as i64],
        )?;
        Ok(())
    }

    /// The oldest unfinished occurrence of one wake, if any.
    pub fn unfinished_wake_run(
        &self,
        project_id: &str,
        wake_seq: u64,
    ) -> Result<Option<WakeRunRow>> {
        self.run(
            &format!("WHERE project_id=?1 AND wake_seq=?2 AND ({UNFINISHED}) ORDER BY occurrence LIMIT 1"),
            params![project_id, wake_seq as i64],
        )
    }

    pub fn unfinished_wake_run_claiming(
        &self,
        project_id: &str,
        wake_seq: u64,
        occurrence: u64,
    ) -> Result<Option<WakeRunRow>> {
        self.run(
            &format!("WHERE project_id=?1 AND wake_seq=?2 AND occurrence=?3 AND ({UNFINISHED})"),
            params![project_id, wake_seq as i64, occurrence as i64],
        )
    }

    pub fn has_unfinished_wake_run(&self) -> Result<bool> {
        Ok(self.conn()?.query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM wake_runs WHERE {UNFINISHED})"),
            [],
            |r| r.get(0),
        )?)
    }

    pub fn unfinished_wake_runs(&self) -> Result<Vec<WakeRunRow>> {
        self.runs(
            &format!("WHERE {UNFINISHED} ORDER BY project_id,wake_seq,occurrence"),
            params![],
        )
    }

    pub fn list_wake_runs(&self, project_id: Option<&str>) -> Result<Vec<WakeRunRow>> {
        self.runs(
            "WHERE (?1 IS NULL OR project_id=?1) ORDER BY project_id,wake_seq,occurrence",
            params![project_id],
        )
    }

    pub fn wake_attempted(&self, project_id: &str, wake_seq: u64) -> Result<u64> {
        Ok(self.conn()?.query_row(
            "SELECT COALESCE((SELECT attempted FROM wake_progress WHERE project_id=?1 AND wake_seq=?2),0)",
            params![project_id, wake_seq as i64],
            |r| r.get::<_, i64>(0),
        )? as u64)
    }

    pub fn set_wake_attempted(
        &self,
        project_id: &str,
        wake_seq: u64,
        attempted: u64,
    ) -> Result<()> {
        self.conn()?.execute(
            "INSERT INTO wake_progress(project_id,wake_seq,attempted) VALUES(?1,?2,?3)
             ON CONFLICT(project_id,wake_seq) DO UPDATE SET attempted=MAX(attempted,excluded.attempted)",
            params![project_id, wake_seq as i64, attempted as i64],
        )?;
        Ok(())
    }

    /// Replace an invalid progress value only if it has not changed since read.
    pub(crate) fn repair_wake_attempted(
        &self,
        project_id: &str,
        wake_seq: u64,
        old: u64,
        scheduled: u64,
    ) -> Result<()> {
        self.conn()?.execute(
            "UPDATE wake_progress SET attempted=?4 WHERE project_id=?1 AND wake_seq=?2 AND attempted=?3",
            params![project_id, wake_seq as i64, old as i64, scheduled as i64],
        )?;
        Ok(())
    }

    fn run(&self, predicate: &str, args: impl rusqlite::Params) -> Result<Option<WakeRunRow>> {
        Ok(self
            .conn()?
            .query_row(&select(predicate), args, read_wake_run_row)
            .optional()?)
    }

    fn runs(&self, predicate: &str, args: impl rusqlite::Params) -> Result<Vec<WakeRunRow>> {
        let conn = self.conn()?;
        let mut statement = conn.prepare(&select(predicate))?;
        let rows = statement
            .query_map(args, read_wake_run_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(statement);
        Ok(rows)
    }
}

fn select(predicate: &str) -> String {
    format!(
        "SELECT project_id,wake_seq,occurrence,name,started_ms,finished_ms,exit_code,signal,timed_out,settled,refusal
         FROM wake_runs {predicate}"
    )
}
