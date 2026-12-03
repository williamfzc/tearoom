//! Projects a child task Room's progress stage from its append-only Record stream.
use crate::core::{Record, OWNER_AUTHOR, RUNTIME_AUTHOR};
use crate::mentions::valid_bot_name;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressStage {
    Todo,
    InProgress,
    Waiting,
    Delivered,
    Canceled,
}

impl ProgressStage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::InProgress => "in_progress",
            Self::Waiting => "waiting",
            Self::Delivered => "delivered",
            Self::Canceled => "canceled",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RoomProgress {
    pub stage: ProgressStage,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting_on: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery_seq: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome_text: Option<String>,
}

pub fn project_progress(is_child_room: bool, records: &[Record]) -> Option<RoomProgress> {
    if !is_child_room {
        return None;
    }
    let mut progress = RoomProgress {
        stage: ProgressStage::Todo,
        waiting_on: None,
        delivery_seq: None,
        outcome_text: None,
    };
    for record in records {
        if record.author == RUNTIME_AUTHOR {
            continue;
        }
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(record.content.get()) else {
            continue;
        };
        let Some(text) = obj.get("text").and_then(Value::as_str) else {
            continue;
        };
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        if has_valid_bot_mentions(obj.get("mentions")) {
            if matches!(progress.stage, ProgressStage::Todo | ProgressStage::Waiting) {
                progress.stage = ProgressStage::InProgress;
                progress.waiting_on = None;
            }
            continue;
        }
        if has_recipients(obj.get("mentions")) {
            continue;
        }
        match obj.get("room_progress").and_then(Value::as_str) {
            Some("waiting") => {
                let note = obj
                    .get("waiting_on")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(trimmed);
                progress.stage = ProgressStage::Waiting;
                progress.waiting_on = Some(note.to_owned());
            }
            Some("delivered") => {
                progress.stage = ProgressStage::Delivered;
                progress.waiting_on = None;
                progress.delivery_seq = Some(record.seq);
                progress.outcome_text = Some(trimmed.to_owned());
            }
            Some("canceled") => {
                progress.stage = ProgressStage::Canceled;
                progress.waiting_on = None;
                progress.delivery_seq = Some(record.seq);
                progress.outcome_text = Some(trimmed.to_owned());
            }
            Some("reopened")
                if matches!(
                    progress.stage,
                    ProgressStage::Delivered | ProgressStage::Canceled | ProgressStage::Waiting
                ) =>
            {
                progress.stage = ProgressStage::InProgress;
                progress.waiting_on = None;
                progress.delivery_seq = None;
                progress.outcome_text = None;
            }
            _ => {}
        }
    }
    Some(progress)
}

/// Latest unresolved explicit `--to @owner` seq in any Room (cleared on owner reply or close).
pub fn project_owner_ask(records: &[Record]) -> Option<u64> {
    let mut ask_seq = None;
    for record in records {
        if record.author == OWNER_AUTHOR {
            ask_seq = None;
            continue;
        }
        if record.author == RUNTIME_AUTHOR {
            continue;
        }
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(record.content.get()) else {
            continue;
        };
        if obj
            .get("mentions")
            .and_then(Value::as_array)
            .is_some_and(|vals| vals.iter().any(|v| v.as_str() == Some(OWNER_AUTHOR)))
        {
            ask_seq = Some(record.seq);
        } else if matches!(
            obj.get("room_progress").and_then(Value::as_str),
            Some("delivered" | "canceled")
        ) {
            ask_seq = None;
        }
    }
    ask_seq
}

fn has_recipients(mentions: Option<&Value>) -> bool {
    match mentions {
        None => false,
        Some(Value::Array(values)) if values.is_empty() => false,
        _ => true,
    }
}

fn has_valid_bot_mentions(mentions: Option<&Value>) -> bool {
    let Some(Value::Array(values)) = mentions else {
        return false;
    };
    let mut has_bot = false;
    let mut seen = HashSet::new();
    for v in values {
        let Some(name) = v.as_str() else {
            return false;
        };
        if name == OWNER_AUTHOR {
            if !seen.insert(name) {
                return false;
            }
            continue;
        }
        if !valid_bot_name(name) || !seen.insert(name) {
            return false;
        }
        has_bot = true;
    }
    has_bot
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::value::RawValue;

    fn rec(seq: u64, author: &str, content: &str) -> Record {
        Record {
            room: "r".into(),
            seq,
            author: author.into(),
            at: String::new(),
            content: RawValue::from_string(content.into()).unwrap(),
        }
    }

    #[test]
    fn projects_todo_waiting_delivered_and_reopened() {
        assert!(project_progress(false, &[]).is_none());
        let records = vec![
            rec(1, "owner", r#"{"text":"assign","mentions":["b-1"]}"#),
            rec(
                2,
                "b-1",
                r#"{"text":"Waiting for CI","room_progress":"waiting"}"#,
            ),
            rec(3, "owner", r#"{"text":"CI green","mentions":["b-1"]}"#),
            rec(
                4,
                "b-1",
                r#"{"text":"All tests pass","room_progress":"delivered"}"#,
            ),
            rec(
                5,
                "owner",
                r#"{"text":"Need edge case","room_progress":"reopened"}"#,
            ),
        ];
        assert_eq!(
            project_progress(true, &records[..1]).unwrap().stage,
            ProgressStage::InProgress
        );
        let waiting = project_progress(true, &records[..2]).unwrap();
        assert_eq!(waiting.stage, ProgressStage::Waiting);
        assert_eq!(waiting.waiting_on.as_deref(), Some("Waiting for CI"));
        assert_eq!(
            project_progress(true, &records[..3]).unwrap().stage,
            ProgressStage::InProgress
        );
        let delivered = project_progress(true, &records[..4]).unwrap();
        assert_eq!(delivered.stage, ProgressStage::Delivered);
        assert_eq!(delivered.delivery_seq, Some(4));
        assert_eq!(
            project_progress(true, &records).unwrap().stage,
            ProgressStage::InProgress
        );

        let canceled = vec![
            rec(1, "b-1", r#"{"text":"Need input","mentions":["owner"]}"#),
            rec(
                2,
                "b-1",
                r#"{"text":"Superseded","room_progress":"canceled"}"#,
            ),
        ];
        assert_eq!(
            project_progress(true, &canceled[..1]).unwrap().stage,
            ProgressStage::Todo
        );
        assert_eq!(project_owner_ask(&canceled[..1]), Some(1));
        assert_eq!(
            project_progress(true, &canceled).unwrap().stage,
            ProgressStage::Canceled
        );
        assert_eq!(project_owner_ask(&canceled), None);
    }
}
