//! The `project show --json` openWakes entry (docs/architecture/wakes.md): one
//! open wake's stored clause facts beside its runtime rows — the running
//! command, the newest finished check, and how many firings it has. Read
//! from Store facts only; the scheduler's tick policy lives in `wakes.rs`.

use super::super::wake_records::{project_open_wakes, OpenWake, WAKE_EVENT_TYPE};
use super::wake_runtime::WakeRunRow;
use crate::core::{Record, RUNTIME_AUTHOR};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};

/// Open, unexpired Wake cards backed by the Project's durable records.
pub fn open_wake_entries(records: &[Record], runs: &[WakeRunRow], bots: &[String]) -> Vec<Value> {
    let now = Utc::now();
    project_open_wakes(records)
        .iter()
        .filter(|wake| !wake.expired(now))
        .map(|wake| open_wake_entry(records, runs, bots, wake))
        .collect()
}

/// One `project show --json` openWakes entry: the stored clause facts, whether
/// the wake is dormant on the current roster, and this wake's runtime rows —
/// the running command and the newest finished check — and how many firings
/// it has. Store facts only.
fn open_wake_entry(
    records: &[Record],
    runs: &[WakeRunRow],
    roster: &[String],
    wake: &OpenWake,
) -> Value {
    let mut entry = wake.entry_json();
    entry["dormant"] = json!(wake.is_dormant(roster));
    let mine: Vec<&WakeRunRow> = runs.iter().filter(|row| row.wake_seq == wake.seq).collect();
    entry["running"] = json!(mine
        .iter()
        .find(|row| row.finished_ms.is_none())
        .map(|row| {
            json!({"occurrence": row.occurrence, "name": row.name, "startedMs": row.started_ms})
        }));
    entry["lastCheck"] = json!(mine
        .iter()
        .filter_map(|row| Some((row.finished_ms?, row)))
        .max_by_key(|(finished, _)| *finished)
        .map(|(finished, row)| json!({"at": ms_text(finished), "exitCode": row.exit_code})));
    entry["occurrences"] = json!(records
        .iter()
        .filter(|r| has_any_firing(r, wake.seq))
        .count());
    entry
}

fn ms_text(finished_ms: u64) -> String {
    DateTime::from_timestamp_millis(finished_ms as i64)
        .unwrap_or(DateTime::UNIX_EPOCH)
        .fixed_offset()
        .to_rfc3339()
}

/// Whether the Records already carry the runtime's firing of this wake.
fn has_any_firing(record: &Record, wake_seq: u64) -> bool {
    record.author == RUNTIME_AUTHOR
        && serde_json::from_str::<Value>(record.content.get())
            .map(|value| value["type"] == WAKE_EVENT_TYPE && value["source_seq"] == wake_seq)
            .unwrap_or(false)
}
