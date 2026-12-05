//! The persisted shapes of the wake scheduler's runtime bookkeeping
//! (docs/architecture/wakes.md), beside the `wake_runs` methods in
//! `wake_db.rs`: one row per launched occurrence — the intent persisted
//! before the command starts, its observed end, any recorded refusal, and
//! whether it settled as `skipped` or `fired`.

use serde::Serialize;

/// How one occurrence settled, persisted with its run row; `NULL` in the
/// table means the occurrence has not settled yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Settled {
    /// The exit was observed and fired nothing (a non-matching exit, a
    /// timeout, or a close by cancel or deadline).
    Skipped,
    /// The firing was appended under the occurrence's key.
    Fired,
}

impl Settled {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Skipped => "skipped",
            Self::Fired => "fired",
        }
    }

    pub(super) fn parse(raw: &str) -> Result<Self, rusqlite::Error> {
        match raw {
            "skipped" => Ok(Self::Skipped),
            "fired" => Ok(Self::Fired),
            _ => Err(rusqlite::Error::FromSqlConversionFailure(
                9,
                rusqlite::types::Type::Text,
                format!("unknown wake settle {raw:?}").into(),
            )),
        }
    }
}

/// The observed end of one launch and the decision it settled on: the facts
/// one `Store::finish_wake_run` persists together, so a restart reads the
/// decision exactly as it was made.
#[derive(Clone, Copy, Debug)]
pub struct WakeEnd {
    pub finished_ms: Option<u64>,
    pub exit_code: Option<i64>,
    pub signal: Option<i64>,
    pub timed_out: bool,
    pub settled: Settled,
}

/// One launch of one wake occurrence: runtime bookkeeping beside
/// `deliveries` and `active_panels`; the plan itself stays in Records.
/// `finished_ms` is null while the command runs, `settled` null until its
/// firing decision is persisted, and `refusal` set only once hc provably
/// started nothing — a decided occurrence is then never launched again.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WakeRunRow {
    pub room_id: String,
    pub wake_seq: u64,
    pub occurrence: u64,
    pub name: String,
    pub started_ms: u64,
    pub finished_ms: Option<u64>,
    pub exit_code: Option<i64>,
    pub signal: Option<i64>,
    pub timed_out: bool,
    pub settled: Option<Settled>,
    pub refusal: Option<String>,
}

/// Reads one `wake_runs` row in the shared column order.
pub(super) fn read_wake_run_row(
    row: &rusqlite::Row<'_>,
) -> std::result::Result<WakeRunRow, rusqlite::Error> {
    let settled: Option<String> = row.get(9)?;
    Ok(WakeRunRow {
        room_id: row.get(0)?,
        wake_seq: row.get::<_, i64>(1)? as u64,
        occurrence: row.get::<_, i64>(2)? as u64,
        name: row.get(3)?,
        started_ms: row.get::<_, i64>(4)? as u64,
        finished_ms: row.get::<_, Option<i64>>(5)?.map(|ms| ms as u64),
        exit_code: row.get(6)?,
        signal: row.get(7)?,
        timed_out: row.get::<_, i64>(8)? != 0,
        settled: settled.map(|raw| Settled::parse(&raw)).transpose()?,
        refusal: row.get(10)?,
    })
}
