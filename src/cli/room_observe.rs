//! Live panel observation for `room show --observe`: each roster Bot's panel
//! status read from `hc`, and the delivery states that decide whether a
//! silent panel counts as blocked. The Store projection around it lives in
//! `room_info.rs`.
use crate::collab::{panel_name, terminal_report};
use crate::core::Room;
use crate::hc::{HcClient, HcError};
use crate::store::dispatch_db::DeliveryState;
use crate::store::Store;
use anyhow::Result;
use serde_json::json;
use std::collections::BTreeSet;
use std::time::Duration;

/// How long a live panel may stay silent before a delivery waiting on it
/// counts as stuck.
const UNREPORTED_GRACE_MS: u64 = 30_000;

/// Deliveries still owed a panel trip: queued, submitting, or submitted.
pub(super) fn in_flight(state: DeliveryState) -> bool {
    matches!(
        state,
        DeliveryState::Pending | DeliveryState::Submitting | DeliveryState::Submitted
    )
}

pub(super) fn observe_panels(store: &Store, room: &Room) -> Result<Vec<serde_json::Value>> {
    let client = HcClient::from_env().ok();
    let delivering: BTreeSet<String> = store
        .list_deliveries(Some(&room.id))?
        .into_iter()
        .filter(|d| in_flight(d.state))
        .map(|d| d.bot_id)
        .collect();
    let mut panels = Vec::with_capacity(room.roster.len());
    for bot_id in &room.roster {
        let name = store
            .get_bot(bot_id)?
            .map(|b| b.name)
            .unwrap_or_else(|| bot_id.clone());
        let panel = panel_name(store.root(), &room.id, bot_id)?;
        panels.push(json!({
            "id": bot_id,
            "name": name,
            "panel": panel,
            "status": observe_panel(
                client.as_ref(),
                &panel,
                delivering.contains(bot_id.as_str()),
            ),
        }));
    }
    Ok(panels)
}

fn observe_panel(client: Option<&HcClient>, panel: &str, delivering: bool) -> serde_json::Value {
    let Some(client) = client else {
        return json!("unknown");
    };
    match client.call_existing(
        "terminal.get",
        json!({"terminal": panel}),
        Duration::from_secs(3),
    ) {
        Ok(term) if term["state"] == "live" => {
            let report = terminal_report(&term);
            json!(if stuck_unreported(
                report.reported,
                delivering,
                term["created_ms"].as_u64(),
                now_ms(),
            ) {
                "blocked"
            } else {
                report.state.unwrap_or(if report.reported {
                    "unknown"
                } else {
                    "unreported"
                })
            })
        }
        Ok(_) => json!("not running"),
        Err(e) if e.is_not_found() => json!("not running"),
        Err(HcError::Connect(_)) => json!("not running"),
        Err(_) => json!("unknown"),
    }
}

/// A live panel that has not reported any status while a delivery to it is in
/// flight is, past the grace window, a prompt nobody is answering: it counts
/// as blocked. A panel that just started (or has no delivery waiting on it,
/// or already reported) does not.
fn stuck_unreported(
    reported: bool,
    delivering: bool,
    created_ms: Option<u64>,
    now_ms: u64,
) -> bool {
    !reported
        && delivering
        && created_ms.is_some_and(|created| now_ms.saturating_sub(created) > UNREPORTED_GRACE_MS)
}

fn now_ms() -> u64 {
    chrono::Utc::now().timestamp_millis().max(0) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silent_panel_with_a_delivery_in_flight_turns_blocked_after_the_grace() {
        let now = now_ms();
        // Just started: still within the grace window.
        assert!(!stuck_unreported(false, true, Some(now - 1_000), now));
        // Past the grace window with a delivery waiting: stuck.
        assert!(stuck_unreported(false, true, Some(now - 31_000), now));
        // No delivery in flight, or the panel already reported: not stuck.
        assert!(!stuck_unreported(false, false, Some(now - 31_000), now));
        assert!(!stuck_unreported(true, true, Some(now - 31_000), now));
        // A terminal without a creation stamp is never judged stuck.
        assert!(!stuck_unreported(false, true, None, now));
    }
}
