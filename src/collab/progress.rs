//! Projects a Room's progress stage, open asks, and Needs-you reasons from its Records.
use crate::collab::wake_records::{project_open_wakes, WakeLife, WAKE_EVENT_TYPE};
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

/// The Room's projected stage and its open outcome. Besides the explicit
/// `room_progress` Records, a `wake_event` firing reads like the addressed
/// message it is, and a task holding an open *wait* while recorded
/// `in_progress` projects as `waiting` (docs/architecture/wakes.md).
pub fn project_progress(
    is_child_room: bool,
    records: &[Record],
    roster: &[String],
) -> Option<RoomProgress> {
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
        if record.author == RUNTIME_AUTHOR && !is_wake_event_firing(record) {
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
    if progress.stage == ProgressStage::InProgress {
        // A dormant wake waits on nobody, so it implies no waiting.
        if let Some(wait) = project_open_wakes(records)
            .into_iter()
            .find(|wake| wake.clause.life() == WakeLife::Wait && !wake.is_dormant(roster))
        {
            progress.stage = ProgressStage::Waiting;
            let note = wait.text.trim().to_owned();
            progress.waiting_on = (!note.is_empty()).then_some(note);
        }
    }
    Some(progress)
}

/// A `wake_event` firing is the one `tearoom`-authored Record the stage
/// reads: resuming a `waiting` Room is the purpose of a firing.
fn is_wake_event_firing(record: &Record) -> bool {
    serde_json::from_str::<Value>(record.content.get())
        .map(|value| value.get("type").and_then(Value::as_str) == Some(WAKE_EVENT_TYPE))
        .unwrap_or(false)
}

/// One `--to @owner` ask that still waits for the owner, oldest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OpenAsk {
    pub seq: u64,
    pub author: String,
    pub text: String,
    /// Choices a structured ask offered, in order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
}

/// Every `--to @owner` ask still unresolved, in order.
///
/// An owner reply that references an ask (`reply_to`) resolves that ask only;
/// an owner record with no such reference resolves the latest open one; a task
/// that records `delivered` or `canceled` resolves all of them.
pub fn project_open_asks(records: &[Record]) -> Vec<OpenAsk> {
    project_asks(records).0
}

/// Open asks and the owner response sequence for each answered ask.
pub fn project_asks(records: &[Record]) -> (Vec<OpenAsk>, std::collections::BTreeMap<u64, u64>) {
    let mut open: Vec<OpenAsk> = Vec::new();
    let mut answered = std::collections::BTreeMap::new();
    for record in records {
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(record.content.get()) else {
            if record.author == OWNER_AUTHOR {
                if let Some(ask) = open.pop() {
                    answered.insert(ask.seq, record.seq);
                }
            }
            continue;
        };
        let mentions_owner = obj
            .get("mentions")
            .and_then(Value::as_array)
            .is_some_and(|vals| vals.iter().any(|v| v.as_str() == Some(OWNER_AUTHOR)));
        let closed = matches!(
            obj.get("room_progress").and_then(Value::as_str),
            Some("delivered" | "canceled")
        );
        if record.author == OWNER_AUTHOR {
            if closed {
                open.clear();
            } else if let Some(reply) = obj.get("reply_to") {
                if reply.get("room").and_then(Value::as_str) == Some(record.room.as_str()) {
                    if let Some(seq) = reply.get("seq").and_then(Value::as_u64) {
                        if let Some(index) = open.iter().position(|ask| ask.seq == seq) {
                            answered.insert(open.remove(index).seq, record.seq);
                        }
                    }
                }
            } else if let Some(ask) = open.pop() {
                answered.insert(ask.seq, record.seq);
            }
        } else if record.author != RUNTIME_AUTHOR {
            if closed {
                open.clear();
            } else if mentions_owner {
                open.push(OpenAsk {
                    seq: record.seq,
                    author: record.author.clone(),
                    text: obj
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    options: obj
                        .get("ask")
                        .and_then(|ask| ask.get("options"))
                        .and_then(Value::as_array)
                        .map(|vals| {
                            vals.iter()
                                .filter_map(Value::as_str)
                                .filter(|s| !s.trim().is_empty())
                                .map(str::to_owned)
                                .collect()
                        })
                        .unwrap_or_default(),
                });
            }
        }
    }
    (open, answered)
}

/// Latest unresolved explicit `--to @owner` seq in any Room (cleared on owner reply or close).
pub fn project_owner_ask(records: &[Record]) -> Option<u64> {
    project_open_asks(records).last().map(|ask| ask.seq)
}

/// Why a Room still needs the owner. Several can hold at once, and each is
/// cleared by its own action: answering, unblocking the terminal, adjudicating.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NeedsYou {
    Ask,
    Blocked,
    Unknown,
}

/// The reasons a Room needs the owner right now, in a fixed order.
pub fn needs_you_reasons(
    records: &[Record],
    blocked_panel: bool,
    unknown_delivery: bool,
) -> Vec<NeedsYou> {
    let mut reasons = Vec::new();
    if project_owner_ask(records).is_some() {
        reasons.push(NeedsYou::Ask);
    }
    if blocked_panel {
        reasons.push(NeedsYou::Blocked);
    }
    if unknown_delivery {
        reasons.push(NeedsYou::Unknown);
    }
    reasons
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
        assert!(project_progress(false, &[], &[]).is_none());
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
            project_progress(true, &records[..1], &[]).unwrap().stage,
            ProgressStage::InProgress
        );
        let waiting = project_progress(true, &records[..2], &[]).unwrap();
        assert_eq!(waiting.stage, ProgressStage::Waiting);
        assert_eq!(waiting.waiting_on.as_deref(), Some("Waiting for CI"));
        assert_eq!(
            project_progress(true, &records[..3], &[]).unwrap().stage,
            ProgressStage::InProgress
        );
        let delivered = project_progress(true, &records[..4], &[]).unwrap();
        assert_eq!(delivered.stage, ProgressStage::Delivered);
        assert_eq!(delivered.delivery_seq, Some(4));
        assert_eq!(
            project_progress(true, &records, &[]).unwrap().stage,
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
            project_progress(true, &canceled[..1], &[]).unwrap().stage,
            ProgressStage::Todo
        );
        assert_eq!(project_owner_ask(&canceled[..1]), Some(1));
        assert_eq!(
            project_progress(true, &canceled, &[]).unwrap().stage,
            ProgressStage::Canceled
        );
        assert_eq!(project_owner_ask(&canceled), None);
    }

    fn ask(seq: u64, author: &str, text: &str, options: &str) -> Record {
        rec(
            seq,
            author,
            &format!(r#"{{"text":"{text}","mentions":["owner"],"ask":{{"options":[{options}]}}}}"#),
        )
    }

    fn owner(seq: u64, content: &str) -> Record {
        rec(seq, OWNER_AUTHOR, content)
    }

    fn open_seqs(records: &[Record]) -> Vec<u64> {
        project_open_asks(records)
            .into_iter()
            .map(|ask| ask.seq)
            .collect()
    }

    #[test]
    fn an_owner_reply_resolves_only_the_ask_it_references() {
        let records = vec![
            ask(1, "b-1", "A or B?", r#""A","B""#),
            ask(2, "b-2", "C or D?", r#""C","D""#),
        ];
        let asks = project_open_asks(&records);
        assert_eq!(open_seqs(&records), [1, 2]);
        assert_eq!(asks[0].text, "A or B?");
        assert_eq!(asks[0].options, ["A", "B"]);
        assert_eq!(asks[1].author, "b-2");
        assert_eq!(asks[1].options, ["C", "D"]);
        assert_eq!(project_owner_ask(&records), Some(2));

        let first_answered = [
            records[..2].to_vec(),
            vec![owner(
                3,
                r#"{"text":"A","mentions":["b-1"],"reply_to":{"room":"r","seq":1}}"#,
            )],
        ]
        .concat();
        assert_eq!(open_seqs(&first_answered), [2]);
    }

    #[test]
    fn an_owner_reply_without_a_reference_resolves_the_latest_ask() {
        let records = [
            ask(1, "b-1", "A or B?", r#""A","B""#),
            ask(2, "b-2", "Ready?", ""),
            owner(3, r#"{"text":"go on","mentions":["b-2"]}"#),
        ];
        assert_eq!(open_seqs(&records), [1]);
        let unreferenced = [records.as_slice(), &[owner(4, r#""done""#)]].concat();
        assert_eq!(open_seqs(&unreferenced), Vec::<u64>::new());
    }

    #[test]
    fn a_reference_to_something_else_answers_no_ask() {
        let records = [
            rec(1, "b-1", r#"{"text":"notes"}"#),
            ask(2, "b-1", "A or B?", r#""A","B""#),
            owner(
                3,
                r#"{"text":"thanks","mentions":["b-1"],"reply_to":{"room":"r","seq":1}}"#,
            ),
        ];
        assert_eq!(open_seqs(&records), [2]);
    }

    #[test]
    fn cross_room_or_invalid_references_do_not_answer_a_local_ask() {
        let records = [
            ask(1, "b-1", "A or B?", r#""A","B""#),
            owner(2, r#"{"text":"A","reply_to":{"room":"other","seq":1}}"#),
            owner(3, r#"{"text":"A","reply_to":{"room":"r","seq":"1"}}"#),
        ];
        assert_eq!(open_seqs(&records), [1]);
    }

    #[test]
    fn receipts_pair_explicit_and_plain_replies_with_the_correct_asks() {
        let records = [
            ask(1, "b-1", "First?", ""),
            ask(2, "b-1", "Second?", ""),
            owner(3, r#"{"text":"first","reply_to":{"room":"r","seq":1}}"#),
            owner(4, r#""second""#),
            owner(5, r#"{"text":"follow-up","reply_to":{"room":"r","seq":1}}"#),
        ];
        let (open, answered) = project_asks(&records);
        assert!(open.is_empty());
        assert_eq!(answered.into_iter().collect::<Vec<_>>(), [(1, 3), (2, 4)]);
    }

    #[test]
    fn closing_the_task_resolves_every_ask() {
        for outcome in ["delivered", "canceled"] {
            let records = [
                ask(1, "b-1", "A or B?", r#""A","B""#),
                ask(2, "b-2", "Ready?", ""),
                rec(
                    3,
                    "b-1",
                    &format!(r#"{{"text":"done","room_progress":"{outcome}"}}"#),
                ),
            ];
            assert_eq!(open_seqs(&records), Vec::<u64>::new(), "{outcome}");
        }
    }

    #[test]
    fn blank_ask_options_are_dropped() {
        let records = [ask(1, "b-1", "A or B?", r#""A","","  ""#)];
        assert_eq!(project_open_asks(&records)[0].options, ["A"]);
    }

    #[test]
    fn needs_you_reasons_hold_several_sources_at_once() {
        assert_eq!(needs_you_reasons(&[], false, false), Vec::<NeedsYou>::new());
        let asked = [ask(1, "b-1", "A or B?", "")];
        assert_eq!(
            needs_you_reasons(&asked, true, true),
            [NeedsYou::Ask, NeedsYou::Blocked, NeedsYou::Unknown]
        );
        let answered = [asked.as_slice(), &[owner(2, r#"{"text":"A"}"#)]].concat();
        assert_eq!(
            needs_you_reasons(&answered, false, true),
            [NeedsYou::Unknown]
        );
    }

    #[test]
    fn a_wake_event_firing_is_the_one_runtime_record_the_stage_reads() {
        let firing = rec(
            1,
            RUNTIME_AUTHOR,
            r#"{"type":"wake_event","source_seq":3,"mentions":["b-1"],"text":"CI finished"}"#,
        );
        assert_eq!(
            project_progress(true, std::slice::from_ref(&firing), &[])
                .unwrap()
                .stage,
            ProgressStage::InProgress
        );
        let child_progress = rec(
            2,
            RUNTIME_AUTHOR,
            r#"{"type":"child_progress","text":"child delivered"}"#,
        );
        assert_eq!(
            project_progress(true, &[child_progress], &[])
                .unwrap()
                .stage,
            ProgressStage::Todo
        );
        // The firing resumes an explicitly waiting Room like any message.
        let resumed = vec![
            rec(1, "owner", r#"{"text":"assign","mentions":["b-1"]}"#),
            rec(
                2,
                "b-1",
                r#"{"text":"Waiting for CI","room_progress":"waiting"}"#,
            ),
            firing,
        ];
        let progress = project_progress(true, &resumed, &[]).unwrap();
        assert_eq!(progress.stage, ProgressStage::InProgress);
        assert!(progress.waiting_on.is_none());
    }

    #[test]
    fn an_open_wait_implies_waiting_but_explicit_and_closed_stages_win() {
        let roster = ["b-1".to_owned()];
        let assign = rec(1, "owner", r#"{"text":"assign","mentions":["b-1"]}"#);
        let wait = rec(
            2,
            "b-1",
            r#"{"text":"Parked on CI","wake":{"to":["b-1"],"in":3600}}"#,
        );
        let routine = rec(
            2,
            "b-1",
            r#"{"text":"Checking CI","wake":{"to":["b-1"],"every":600}}"#,
        );
        // A task holding an open wait while recorded in_progress is waiting.
        let with_wait = [assign.clone(), wait.clone()];
        let progress = project_progress(true, &with_wait, &roster).unwrap();
        assert_eq!(progress.stage, ProgressStage::Waiting);
        assert_eq!(progress.waiting_on.as_deref(), Some("Parked on CI"));
        // A routine never implies waiting.
        let with_routine = [assign.clone(), routine];
        assert_eq!(
            project_progress(true, &with_routine, &roster)
                .unwrap()
                .stage,
            ProgressStage::InProgress
        );
        // Explicit waiting keeps its own note.
        let explicit = [
            assign.clone(),
            rec(
                2,
                "b-1",
                r#"{"text":"Waiting on review","room_progress":"waiting"}"#,
            ),
            wait.clone(),
        ];
        let progress = project_progress(true, &explicit, &roster).unwrap();
        assert_eq!(progress.stage, ProgressStage::Waiting);
        assert_eq!(progress.waiting_on.as_deref(), Some("Waiting on review"));
        // Delivered wins over an open wait.
        let delivered = [
            assign,
            wait,
            rec(3, "b-1", r#"{"text":"done","room_progress":"delivered"}"#),
        ];
        assert_eq!(
            project_progress(true, &delivered, &roster).unwrap().stage,
            ProgressStage::Delivered
        );
    }

    #[test]
    fn a_firing_closes_its_wait_and_unblocks_the_stage() {
        let roster = ["b-1".to_owned()];
        let records = [
            rec(1, "owner", r#"{"text":"assign","mentions":["b-1"]}"#),
            rec(
                2,
                "b-1",
                r#"{"text":"Parked on CI","wake":{"to":["b-1"],"in":3600}}"#,
            ),
            rec(
                3,
                RUNTIME_AUTHOR,
                r#"{"type":"wake_event","source_seq":2,"mentions":["b-1"],"text":"Parked on CI"}"#,
            ),
        ];
        let progress = project_progress(true, &records, &roster).unwrap();
        assert_eq!(progress.stage, ProgressStage::InProgress);
        assert!(progress.waiting_on.is_none());
    }
}
