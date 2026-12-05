//! Format-6 persisted wake-run values.
//! The wake plan remains a Project Record; these rows make command launches
//! recoverable across service restarts.
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Settled {
    Skipped,
    Fired,
}

impl Settled {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Skipped => "skipped",
            Self::Fired => "fired",
        }
    }

    fn parse(raw: &str) -> Result<Self, rusqlite::Error> {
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

#[derive(Clone, Copy, Debug)]
pub struct WakeEnd {
    pub finished_ms: Option<u64>,
    pub exit_code: Option<i64>,
    pub signal: Option<i64>,
    pub timed_out: bool,
    pub settled: Settled,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WakeRunRow {
    pub project_id: String,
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

pub(super) fn read_wake_run_row(row: &rusqlite::Row<'_>) -> Result<WakeRunRow, rusqlite::Error> {
    let settled: Option<String> = row.get(9)?;
    Ok(WakeRunRow {
        project_id: row.get(0)?,
        wake_seq: row.get::<_, i64>(1)? as u64,
        occurrence: row.get::<_, i64>(2)? as u64,
        name: row.get(3)?,
        started_ms: row.get::<_, i64>(4)? as u64,
        finished_ms: row.get::<_, Option<i64>>(5)?.map(|ms| ms as u64),
        exit_code: row.get(6)?,
        signal: row.get(7)?,
        timed_out: row.get::<_, i64>(8)? != 0,
        settled: settled.as_deref().map(Settled::parse).transpose()?,
        refusal: row.get(10)?,
    })
}
