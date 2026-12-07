//! What a `send --json` payload may carry beside its `text`
//! (docs/architecture/wakes.md): the write path's rules for a standing
//! Record, checked before anything is stored. A clause's own refusals live in
//! `wake_validation.rs`; this file refuses the Record that mixes purposes —
//! a wake that is also a message or a progress note, a cancel that wakes
//! somebody, a hand-written system event — and keeps the Project's wake cap.
use crate::collab::wakes::{refuse, WakeRefusal};
use crate::core::RUNTIME_EVENT_TYPES;
use serde_json::{Map, Value};

/// The most wakes a Project may hold open. Checked before the append and not
/// inside it: the cap stops runaway writing, and simultaneous writers may
/// overshoot it by a few.
pub const OPEN_WAKE_CAP: usize = 32;

/// What a `send --json` payload may carry beside its `text`, checked before
/// anything is stored (docs/architecture/wakes.md): a Record of a reserved
/// `type` is the runtime's alone; a wake is its own Record; a cancel is
/// explicit and wakes nobody; and `reply_to` beside a `wake` is only a
/// replacement — a cancel of the open wake it names, carrying the new plan.
/// `open_wakes` are the seqs of the Project's open wakes, so a cancel is checked
/// against what is still open — an expired one the scheduler has not closed
/// yet is still a valid target — and `unexpired_wakes` are what the cap
/// counts: a replacement frees the slot the old wake held, so it needs no new
/// one, and an expired wake takes no slot either.
pub fn check_payload(
    map: &Map<String, Value>,
    _project_id: &str,
    unexpired_wakes: &[u64],
    open_wakes: &[u64],
) -> Result<(), WakeRefusal> {
    if let Some(kind) = map
        .get("type")
        .and_then(Value::as_str)
        .filter(|kind| RUNTIME_EVENT_TYPES.contains(kind))
    {
        return Err(refuse(format!(
            "type {kind:?} is written by Tearoom alone; a Record cannot pose as a system event"
        )));
    }
    let addressees = |map: &Map<String, Value>| {
        map.get("mentions")
            .and_then(Value::as_array)
            .is_some_and(|mentions| !mentions.is_empty())
    };
    let own_record = |map: &Map<String, Value>| map.contains_key("ask");
    let canceled = match map.get("cancel") {
        None => None,
        Some(Value::Bool(true)) => {
            let target = map.get("reply_to").and_then(Value::as_u64);
            match target {
                Some(seq) if open_wakes.contains(&seq) => Some(seq),
                _ => {
                    return Err(refuse(
                        "a cancel needs reply_to naming an open wake of this Project; a plain reply ends nothing",
                    ));
                }
            }
        }
        Some(_) => return Err(refuse("cancel must be true")),
    };
    if canceled.is_some() {
        if addressees(map) {
            return Err(refuse(
                "a cancel wakes nobody — the cancel Record is the trace — so it carries no mentions",
            ));
        }
        if own_record(map) {
            return Err(refuse("a cancel is its own Record: it carries no ask"));
        }
    }
    if let Some(control) = map.get("wake_control") {
        let Some(action) = control.as_str() else {
            return Err(refuse("wake_control must be pause, resume, or trigger"));
        };
        if !matches!(action, "pause" | "resume" | "trigger") {
            return Err(refuse("wake_control must be pause, resume, or trigger"));
        }
        let target = map.get("reply_to").and_then(Value::as_u64);
        if !target.is_some_and(|seq| open_wakes.contains(&seq)) {
            return Err(refuse(
                "wake_control needs reply_to naming an open wake of this Project",
            ));
        }
        if addressees(map) || own_record(map) || map.contains_key("wake") || canceled.is_some() {
            return Err(refuse(
                "wake_control is its own Record: no mentions, ask, wake, or cancel",
            ));
        }
    }
    if map.contains_key("wake") {
        if addressees(map) {
            return Err(refuse(
                "a wake carries no mentions; address its firings through wake.to",
            ));
        }
        if own_record(map) {
            return Err(refuse("a wake is its own Record: it carries no ask"));
        }
        if map.contains_key("reply_to") && canceled.is_none() {
            return Err(refuse(
                "reply_to beside a wake is only a replacement: add \"cancel\": true naming the wake it ends",
            ));
        }
        // A replacement frees the old wake's slot; anything else needs one,
        // and only unexpired wakes hold one.
        if canceled.is_none() && unexpired_wakes.len() >= OPEN_WAKE_CAP {
            return Err(refuse(format!(
                "this Project already holds {OPEN_WAKE_CAP} open wakes; cancel one first"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn payload(value: serde_json::Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    fn checked(
        value: serde_json::Value,
        unexpired: &[u64],
        open: &[u64],
    ) -> Result<(), WakeRefusal> {
        check_payload(&payload(value), "r", unexpired, open)
    }

    #[test]
    fn a_record_that_mixes_purposes_is_refused() {
        let open = &[1, 2];
        let wake = json!({"text": "x", "wake": {"to": ["@self"], "in": 60}});
        assert!(checked(wake.clone(), open, open).is_ok());
        for mixed in [
            json!({"text": "x", "mentions": ["b-1"], "wake": {"to": ["@self"], "in": 60}}),
            json!({"text": "x", "ask": {"options": ["a", "b"]}, "wake": {"to": ["@self"], "in": 60}}),
            json!({"text": "x", "wake": {"to": ["@self"], "in": 60},
                   "reply_to": 1}),
        ] {
            assert!(checked(mixed.clone(), open, open).is_err(), "{mixed}");
        }
        // A cancel is explicit, names an open wake of its own Project, addresses
        // nobody, and is its own Record.
        let cancel = |seq: u64| json!({"text": "stop", "reply_to": seq, "cancel": true});
        assert!(checked(cancel(1), open, open).is_ok());
        for refused in [
            json!({"text": "stop", "reply_to": 1, "cancel": false}),
            json!({"text": "stop", "reply_to": 9, "cancel": true}),
            json!({"text": "stop", "reply_to": {"project": "elsewhere", "seq": 1}, "cancel": true}),
            json!({"text": "stop", "mentions": ["b-1"], "reply_to": 1, "cancel": true}),
        ] {
            assert!(checked(refused.clone(), open, open).is_err(), "{refused}");
        }
        // The runtime's event types are its alone.
        for kind in ["wake_event", "worker_done"] {
            let posed = json!({"text": "x", "type": kind, "source_seq": 1});
            assert!(checked(posed.clone(), &[], &[]).is_err(), "{posed}");
        }
    }

    #[test]
    fn the_cap_is_by_net_increase_so_a_replacement_needs_no_new_slot() {
        let full: Vec<u64> = (1..=32).collect();
        let new = json!({"text": "x", "wake": {"to": ["@self"], "in": 60}});
        let replacing = |canceled: u64| {
            json!({"text": "x", "wake": {"to": ["@self"], "every": 60},
                   "reply_to": canceled, "cancel": true})
        };
        assert!(checked(new.clone(), &full, &full).is_err());
        assert!(checked(new.clone(), &[1, 2], &[1, 2]).is_ok());
        // It frees the slot the canceled wake held; naming nothing open, it
        // needs one like any new wake.
        assert!(checked(replacing(3), &full, &full).is_ok());
        assert!(checked(replacing(99), &full, &full).is_err());
    }

    #[test]
    fn an_expired_open_wake_is_a_cancel_target_but_does_not_fill_the_cap() {
        // Sixteen wakes are still open, but all but one have expired: the
        // scheduler owns closing them, so they hold no cap slot.
        let all: Vec<u64> = (1..=32).collect();
        let unexpired: &[u64] = &[1];
        let new = json!({"text": "x", "wake": {"to": ["@self"], "in": 60}});
        assert!(checked(new.clone(), unexpired, &all).is_ok());
        // A cancel may name an expired wake the scheduler has not closed yet.
        let cancel = |seq: u64| json!({"text": "stop", "reply_to": seq, "cancel": true});
        assert!(checked(cancel(9), unexpired, &all).is_ok());
        // A seq nothing keeps open is still refused.
        assert!(checked(cancel(99), unexpired, &all).is_err());
    }
}
