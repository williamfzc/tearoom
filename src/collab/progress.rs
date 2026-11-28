//! Derives a Room's task progress from its ordered Record history.
//! This projection is read-only; only ordinary Room records can change it.

use super::RUNTIME_AUTHOR;
use crate::core::Record;
use crate::mentions::valid_role_name;
use serde_json::Value;
use std::collections::HashSet;

const TODO: &str = "todo";
const IN_PROGRESS: &str = "in_progress";
const DELIVERED: &str = "delivered";

/// Return the current progress derived from a Room's records in stream order.
pub fn room_progress(records: &[Record]) -> &'static str {
    room_progress_with_delivery(records).0
}

/// Return task progress with the Record carrying the current delivery evidence.
pub fn room_progress_with_delivery(records: &[Record]) -> (&'static str, Option<&Record>) {
    let mut progress = TODO;
    let mut delivery = None;
    for record in records {
        if record.author == RUNTIME_AUTHOR {
            continue;
        }
        let Ok(content) = serde_json::from_str::<Value>(record.content.get()) else {
            continue;
        };
        let Some(object) = content.as_object() else {
            continue;
        };
        let Some(text) = object.get("text").and_then(Value::as_str) else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }

        if has_valid_mentions(object.get("mentions")) {
            if progress == TODO {
                progress = IN_PROGRESS;
            }
            continue;
        }
        if has_recipients(object.get("mentions")) {
            continue;
        }

        match object.get("room_progress").and_then(Value::as_str) {
            Some(DELIVERED) => {
                progress = DELIVERED;
                delivery = Some(record);
            }
            Some("reopened") if progress == DELIVERED => {
                progress = IN_PROGRESS;
                delivery = None;
            }
            _ => {}
        }
    }
    (progress, delivery)
}

fn has_recipients(mentions: Option<&Value>) -> bool {
    match mentions {
        None => false,
        Some(Value::Array(values)) if values.is_empty() => false,
        _ => true,
    }
}

fn has_valid_mentions(mentions: Option<&Value>) -> bool {
    let Some(Value::Array(values)) = mentions else {
        return false;
    };
    if values.is_empty() {
        return false;
    }
    let mut seen = HashSet::new();
    values.iter().all(|value| {
        value
            .as_str()
            .is_some_and(|name| valid_role_name(name) && seen.insert(name))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::value::RawValue;

    fn record(seq: u64, author: &str, content: &str) -> Record {
        Record {
            room: "room".into(),
            seq,
            author: author.into(),
            at: String::new(),
            content: RawValue::from_string(content.into()).unwrap(),
        }
    }

    #[test]
    fn progress_follows_ordered_markers_and_explicit_reopening() {
        let records = vec![
            record(1, "person", r#"{"text":"assign","mentions":["builder"]}"#),
            record(
                2,
                "person",
                r#"{"text":"evidence","room_progress":"delivered"}"#,
            ),
            record(
                3,
                "person",
                r#"{"text":"new reason","room_progress":"reopened"}"#,
            ),
            record(
                4,
                "person",
                r#"{"text":"later evidence","room_progress":"delivered"}"#,
            ),
        ];
        assert_eq!(room_progress(&records), DELIVERED);
    }

    #[test]
    fn malformed_and_unaddressed_messages_do_not_start_progress() {
        let records = vec![
            record(1, "person", r#"{"text":"plain note"}"#),
            record(2, "person", r#"{"text":"bad mention","mentions":[""]}"#),
            record(
                3,
                "person",
                r#"{"text":"bad role","mentions":["not a role"]}"#,
            ),
            record(4, "person", r#"{"text":"malformed","mentions":"builder"}"#),
            record(5, "tearoom", r#"{"text":"wake","mentions":["builder"]}"#),
            record(
                6,
                "person",
                r#"{"text":"not delivered","room_progress":"reopened"}"#,
            ),
        ];
        assert_eq!(room_progress(&records), TODO);
    }

    #[test]
    fn delivered_does_not_reopen_from_an_addressed_message() {
        let records = vec![
            record(
                1,
                "person",
                r#"{"text":"done","room_progress":"delivered"}"#,
            ),
            record(
                2,
                "person",
                r#"{"text":"follow-up","mentions":["builder"]}"#,
            ),
        ];
        assert_eq!(room_progress(&records), DELIVERED);
    }
}
