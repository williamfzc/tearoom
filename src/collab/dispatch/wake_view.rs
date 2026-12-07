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
    let now = Utc::now();
    let written_at = records
        .iter()
        .find(|r| r.seq == wake.seq)
        .and_then(|r| DateTime::parse_from_rfc3339(&r.at).ok())
        .unwrap_or_else(|| now.fixed_offset());
    let mut entry = wake.entry_json();
    entry["dormant"] = json!(wake.is_dormant(roster));
    entry["nextRun"] = json!((!wake.paused)
        .then(|| wake.clause.next_occurrence(written_at, now))
        .flatten()
        .map(|dt| dt.to_rfc3339()));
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
    let last_event = records
        .iter()
        .rev()
        .filter(|r| r.author == RUNTIME_AUTHOR)
        .filter_map(|r| serde_json::from_str::<Value>(r.content.get()).ok())
        .find(|v| v["type"] == WAKE_EVENT_TYPE && v["source_seq"] == wake.seq);
    entry["lastOutcome"] = json!(last_event.map(|v| {
        json!({
            "ending": v["wake_event"]["ending"],
            "at": v["wake_event"]["scheduled_for"],
            "text": v["text"],
            "tail": v["wake_event"]["tail"],
        })
    }));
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
