//! How a wake clause behaves against its Room's Records: the life
//! classification, the open-wake projection beside `project_open_asks`, and
//! the firing envelope (docs/architecture/wakes.md). Pure over Records and
//! instants — no processes; the scheduler in `dispatch/wakes.rs` acts on it.
use crate::collab::wake_validation::stored_wake_clause;
use crate::collab::wakes::{WakeClause, WakeTrigger};
use crate::core::{Record, RUNTIME_AUTHOR};
use chrono::{DateTime, Duration, FixedOffset, Utc};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// The `type` of a firing Record; the one `tearoom`-authored Record the progress projection reads.
pub use crate::core::WAKE_EVENT_TYPE;

/// The grace window: an occurrence more than this late is never run.
pub const WAKE_GRACE: Duration = Duration::hours(12);

/// True when `occurrence` is past the grace window at `now`.
pub fn later_than_grace(occurrence: DateTime<FixedOffset>, now: DateTime<Utc>) -> bool {
    occurrence.with_timezone(&Utc) + WAKE_GRACE < now
}

/// A wake with exactly one firing left, or a recurring routine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WakeLife {
    Wait,
    Routine,
}

impl WakeClause {
    /// A wait has exactly one firing left — a command wait, a one-shot, or a `once` check; a routine recurs.
    pub fn life(&self) -> WakeLife {
        let one_shot = !matches!(self.trigger, WakeTrigger::Every { .. } | WakeTrigger::Now);
        let command_wait = matches!(self.trigger, WakeTrigger::Now) && self.run.is_some();
        let once_check = matches!(self.trigger, WakeTrigger::Every { .. }) && self.once;
        if one_shot || command_wait || once_check {
            WakeLife::Wait
        } else {
            WakeLife::Routine
        }
    }
}

/// One open wake of a Room, in seq order, with stored facts only.
#[derive(Clone, Debug)]
pub struct OpenWake {
    pub seq: u64,
    pub author: String,
    pub text: String,
    pub clause: WakeClause,
    /// Seq of the latest firing of this wake, if one has fired.
    pub last_firing: Option<u64>,
}

impl OpenWake {
    /// The recipients still on the roster — nobody when that is nobody.
    pub fn recipients(&self, roster: &[String]) -> Vec<String> {
        self.clause
            .to
            .iter()
            .filter(|id| roster.contains(id))
            .cloned()
            .collect()
    }

    /// Dormant: `to` names nobody on the roster; it comes back if one does.
    pub fn is_dormant(&self, roster: &[String]) -> bool {
        !self.clause.to.iter().any(|id| roster.contains(id))
    }

    /// Past its `until`; the CLI's open views stop counting it, the scheduler still closes it.
    pub fn expired(&self, now: DateTime<Utc>) -> bool {
        self.clause
            .until
            .is_some_and(|until| until <= now.fixed_offset())
    }

    /// The read-side entry `room show` prints under `openWakes`.
    pub fn entry_json(&self) -> Value {
        let scheduled_check = matches!(self.clause.trigger, WakeTrigger::Every { .. });
        let schedule = match &self.clause.trigger {
            WakeTrigger::Now => json!({"kind": "now"}),
            WakeTrigger::At { at } => json!({"kind": "at", "at": at.to_rfc3339()}),
            WakeTrigger::In { seconds } => json!({"kind": "in", "seconds": seconds}),
            WakeTrigger::Every { seconds, anchor } => json!({
                "kind": "every",
                "seconds": seconds,
                "anchor": anchor.map(|t| t.to_rfc3339()),
            }),
        };
        let run = self.clause.run.as_ref().map(|run| {
            json!({
                "command": &run.command,
                "cwd": &run.cwd,
                "timeout_secs": run.effective_timeout_secs(scheduled_check),
            })
        });
        json!({
            "seq": self.seq,
            "author": &self.author,
            "text": &self.text,
            "life": if self.clause.life() == WakeLife::Wait { "wait" } else { "routine" },
            "to": &self.clause.to,
            "schedule": schedule,
            "run": run,
            "until": self.clause.until.map(|t| t.to_rfc3339()),
            "lastFiring": self.last_firing,
        })
    }
}

/// The wake Records of a Room that no closure has ended, in seq order
/// (docs/architecture/wakes.md, "How a wake closes"), read from the Records
/// alone: a wait closes on the runtime's firing; a cancel — `reply_to`
/// naming the wake with `"cancel": true` — closes any wake and a plain reply
/// none; the task's `delivered`/`canceled` closes earlier waits; a
/// recipient-less wake stays open, dormant ([`OpenWake::is_dormant`]).
pub fn project_open_wakes(records: &[Record]) -> Vec<OpenWake> {
    let mut open: Vec<OpenWake> = Vec::new();
    let mut firings: BTreeMap<u64, u64> = BTreeMap::new();
    for record in records {
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(record.content.get()) else {
            continue;
        };
        if record.author == RUNTIME_AUTHOR {
            // Only the runtime's own event is a firing, never a look-alike.
            if obj.get("type").and_then(Value::as_str) == Some(WAKE_EVENT_TYPE) {
                if let Some(source) = obj.get("source_seq").and_then(Value::as_u64) {
                    firings.insert(source, record.seq);
                    open.retain(|wake| wake.seq != source || wake.clause.life() != WakeLife::Wait);
                }
            }
            continue;
        }
        if closes_the_task(&obj) {
            open.retain(|wake| !(wake.clause.life() == WakeLife::Wait && wake.seq < record.seq));
            continue;
        }
        if obj.get("cancel").and_then(Value::as_bool) == Some(true) {
            if let Some(seq) = reply_in_this_room(record, &obj) {
                // A cancel may also carry the wake that replaces what it
                // ends, so this falls through to the wake below.
                open.retain(|wake| wake.seq != seq);
            }
        }
        if let Some(clause) = obj
            .get("wake")
            .and_then(|wake| stored_wake_clause(wake, &record.author))
        {
            let text = obj.get("text").and_then(Value::as_str).unwrap_or_default();
            open.push(OpenWake {
                seq: record.seq,
                author: record.author.clone(),
                text: text.to_owned(),
                clause,
                last_firing: None,
            });
        }
    }
    for wake in &mut open {
        wake.last_firing = firings.get(&wake.seq).copied();
    }
    open
}

/// A task-closing Record as `project_progress` reads it: a delivered/canceled word on a Record that says something and addresses nobody.
fn closes_the_task(obj: &Map<String, Value>) -> bool {
    let said = obj
        .get("text")
        .and_then(Value::as_str)
        .is_some_and(|text| !text.trim().is_empty());
    let addresses_nobody = obj
        .get("mentions")
        .is_none_or(|mentions| mentions.as_array().is_some_and(Vec::is_empty));
    said && addresses_nobody
        && matches!(
            obj.get("room_progress").and_then(Value::as_str),
            Some("delivered" | "canceled")
        )
}

/// The seq a Record's `reply_to` names in its own Room, if it names one.
fn reply_in_this_room(record: &Record, obj: &Map<String, Value>) -> Option<u64> {
    let reply = obj.get("reply_to")?;
    (reply.get("room").and_then(Value::as_str) == Some(record.room.as_str()))
        .then(|| reply.get("seq").and_then(Value::as_u64))
        .flatten()
}

/// What kind of wake-up a firing delivered: `fired`, `deadline`, `missed`, `failed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WakeEnding {
    Fired,
    Deadline,
    Missed,
    Failed,
}

impl WakeEnding {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fired => "fired",
            Self::Deadline => "deadline",
            Self::Missed => "missed",
            Self::Failed => "failed",
        }
    }
}

/// What the scheduler observed for one occurrence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WakeOutcome {
    pub ending: WakeEnding,
    pub scheduled_for: DateTime<FixedOffset>,
    pub exit_code: Option<i64>,
    /// Why a command was killed (`timeout`, `deadline`) or could not start (`failed`).
    pub signal: Option<String>,
    pub duration_ms: Option<u64>,
    /// Last lines of the command's output (the scheduler passes 20).
    pub tail: Option<String>,
    /// For an occurrence whose finish was observed past its timeout due
    /// time: the status the termination evidence supports, worded by
    /// `wake_settle.rs` — the stop intent alone words no kill. `None` on
    /// every other outcome.
    pub timeout_status: Option<String>,
}

/// Build the firing's Record content JSON and its key `wake:{room}:{wake seq}:{occurrence}`; mentions are the resolved `to`.
pub fn firing_content(
    room_id: &str,
    wake_seq: u64,
    occurrence: u64,
    text: &str,
    clause: &WakeClause,
    outcome: &WakeOutcome,
) -> (String, String) {
    let content = json!({
        "type": WAKE_EVENT_TYPE,
        "source_seq": wake_seq,
        "mentions": &clause.to,
        "text": firing_text(text, clause, outcome),
        "wake_event": {
            "ending": outcome.ending.as_str(),
            "scheduled_for": outcome.scheduled_for.to_rfc3339(),
            "occurrence": occurrence,
            "exit_code": outcome.exit_code,
            "signal": &outcome.signal,
            "duration_ms": outcome.duration_ms,
            "tail": &outcome.tail,
        },
    });
    (
        content.to_string(),
        format!("wake:{room_id}:{wake_seq}:{occurrence}"),
    )
}

/// The firing text: the wake's own text without a command; with one, that
/// plus the outcome (`exited …`, `killed (…)`, `could not start (…)`, the
/// deadline — which never claims a kill that has not happened — and the
/// timeout, whose status arrives evidence-derived from `wake_settle.rs`: a
/// stop intent alone words no kill, and nothing but hc's reason attributes
/// an end to the stop.
pub fn firing_text(text: &str, clause: &WakeClause, outcome: &WakeOutcome) -> String {
    let Some(run) = &clause.run else {
        return text.to_owned();
    };
    let after = format_hms(outcome.duration_ms.unwrap_or(0));
    let status = match outcome.ending {
        WakeEnding::Failed => {
            let reason = outcome.signal.as_deref().unwrap_or("launch refused");
            format!("could not start ({reason})")
        }
        WakeEnding::Deadline => match outcome.exit_code {
            Some(code) => format!("exited {code} after {after}, past the deadline"),
            None => "deadline passed; the command is being stopped".to_owned(),
        },
        _ => match outcome.timeout_status.as_deref() {
            Some(status) => status.to_owned(),
            None => match (&outcome.signal, outcome.exit_code) {
                (Some(reason), _) => format!("killed ({reason})"),
                (None, Some(code)) => format!("exited {code} after {after}"),
                (None, None) => "lost: exit code unknown".to_owned(),
            },
        },
    };
    format!("{} — {} {}", text, run.command.join(" "), status)
}

/// `H:MM:SS` as the page's example formats a command duration.
pub fn format_hms(duration_ms: u64) -> String {
    let total = duration_ms / 1000;
    format!(
        "{:02}:{:02}:{:02}",
        total / 3600,
        (total % 3600) / 60,
        total % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collab::wake_validation::parse_wake_clause;
    use crate::core::OWNER_AUTHOR;

    const BOT: &str = "builder-1a2b3c4d";
    const PEER: &str = "peer-1a2b3c4d";

    fn resolve(token: &str) -> Option<String> {
        (token == "Builder")
            .then(|| BOT.to_owned())
            .or((token == BOT).then(|| BOT.to_owned()))
    }

    fn clause(wake: serde_json::Value) -> WakeClause {
        parse_wake_clause(&wake, "owner", &resolve).unwrap()
    }

    fn rec(seq: u64, author: &str, content: serde_json::Value) -> Record {
        Record {
            room: "r".into(),
            seq,
            author: author.into(),
            at: "2026-12-04T09:00:00+00:00".into(),
            content: serde_json::value::RawValue::from_string(content.to_string()).unwrap(),
        }
    }

    fn wake_record(seq: u64, author: &str, wake: serde_json::Value) -> Record {
        rec(
            seq,
            author,
            serde_json::json!({"text": "CI finished", "wake": wake}),
        )
    }

    fn firing(seq: u64, source: u64) -> Record {
        rec(
            seq,
            RUNTIME_AUTHOR,
            serde_json::json!({"type": "wake_event", "source_seq": source, "text": "fired"}),
        )
    }

    fn open_seqs(records: &[Record]) -> Vec<u64> {
        project_open_wakes(records)
            .into_iter()
            .map(|wake| wake.seq)
            .collect()
    }

    fn cancel(seq: u64, author: &str, of: u64) -> Record {
        rec(
            seq,
            author,
            serde_json::json!({"text": "cancel", "reply_to": {"room": "r", "seq": of}, "cancel": true}),
        )
    }

    fn every_routine() -> Record {
        wake_record(1, BOT, serde_json::json!({"to": [BOT], "every": 600}))
    }

    fn in_wait(seq: u64) -> Record {
        wake_record(seq, BOT, serde_json::json!({"to": [BOT], "in": 3600}))
    }

    #[test]
    fn a_wait_closes_on_its_firing_but_a_routine_survives_it() {
        let wait = [in_wait(1)];
        assert_eq!(open_seqs(&wait), [1]);
        let wait_fired = [in_wait(1), firing(2, 1)];
        assert_eq!(open_seqs(&wait_fired), Vec::<u64>::new());

        let routine = [every_routine()];
        assert_eq!(open_seqs(&routine), [1]);
        let routine_fired = [every_routine(), firing(2, 1)];
        assert_eq!(open_seqs(&routine_fired), [1]);
        let fired = project_open_wakes(&routine_fired).remove(0);
        assert_eq!(fired.last_firing, Some(2));
    }

    #[test]
    fn only_the_runtime_fires_a_wake() {
        let look_alike = rec(
            2,
            BOT,
            serde_json::json!({"type": "wake_event", "source_seq": 1, "text": "fired"}),
        );
        // A user-authored event of the reserved type is an ordinary Record:
        // it fires nothing and leaves the wait open.
        assert_eq!(open_seqs(&[in_wait(1), look_alike]), [1]);
        // A runtime event that names no known wake closes nothing either.
        assert_eq!(open_seqs(&[in_wait(1), firing(2, 7)]), [1]);
    }

    #[test]
    fn only_an_explicit_cancel_closes_a_wake() {
        for author in [OWNER_AUTHOR, BOT, PEER] {
            let plain = [
                every_routine(),
                rec(
                    2,
                    author,
                    serde_json::json!({"text": "why this command?", "reply_to": {"room": "r", "seq": 1}}),
                ),
            ];
            assert_eq!(
                open_seqs(&plain),
                [1],
                "a plain reply by {author} closes nothing"
            );
            assert_eq!(
                open_seqs(&[every_routine(), cancel(2, author, 1)]),
                Vec::<u64>::new()
            );
        }
        // A cancel names a wake of its own Room only.
        let elsewhere = rec(
            2,
            OWNER_AUTHOR,
            serde_json::json!({"text": "x", "reply_to": {"room": "other", "seq": 1}, "cancel": true}),
        );
        assert_eq!(open_seqs(&[every_routine(), elsewhere]), [1]);
        // `cancel` must say true.
        let not_cancel = rec(
            2,
            OWNER_AUTHOR,
            serde_json::json!({"text": "x", "reply_to": {"room": "r", "seq": 1}, "cancel": false}),
        );
        assert_eq!(open_seqs(&[every_routine(), not_cancel]), [1]);
    }

    #[test]
    fn a_cancel_that_carries_a_wake_replaces_the_old_one() {
        let replacement = rec(
            2,
            BOT,
            serde_json::json!({
                "text": "CI finished",
                "wake": {"to": [BOT], "every": 1200},
                "reply_to": {"room": "r", "seq": 1},
                "cancel": true,
            }),
        );
        let open = project_open_wakes(&[every_routine(), replacement]);
        assert_eq!(
            open.iter()
                .map(|wake| (wake.seq, wake.clause.trigger.clone()))
                .collect::<Vec<_>>(),
            [(2, clause(json!({"to": [BOT], "every": 1200})).trigger)]
        );
    }

    #[test]
    fn delivered_and_canceled_close_only_the_earlier_waits() {
        let records = [
            in_wait(1),
            rec(
                2,
                BOT,
                serde_json::json!({"text": "done", "room_progress": "delivered"}),
            ),
            in_wait(3),
        ];
        assert_eq!(open_seqs(&records), [3]);
        let canceled = [
            in_wait(1),
            rec(
                2,
                OWNER_AUTHOR,
                serde_json::json!({"text": "no", "room_progress": "canceled"}),
            ),
        ];
        assert_eq!(open_seqs(&canceled), Vec::<u64>::new());
        // A routine keeps running through the task's end.
        let routine_after = [
            every_routine(),
            rec(
                2,
                BOT,
                serde_json::json!({"text": "done", "room_progress": "delivered"}),
            ),
        ];
        assert_eq!(open_seqs(&routine_after), [1]);
    }

    #[test]
    fn a_progress_word_alone_does_not_close_a_wait() {
        // The way `project_progress` reads it: a blank Record, or one
        // addressed to someone, records no stage — and ends no wait.
        for content in [
            serde_json::json!({"room_progress": "delivered"}),
            serde_json::json!({"text": "  ", "room_progress": "delivered"}),
            serde_json::json!({"text": "done", "room_progress": "delivered", "mentions": [PEER]}),
            serde_json::json!({"text": "later", "room_progress": "reopened"}),
        ] {
            let records = [in_wait(1), rec(2, BOT, content.clone())];
            assert_eq!(open_seqs(&records), [1], "{content}");
        }
        // An empty `mentions` addresses nobody, so this one does close it.
        let records = [
            in_wait(1),
            rec(
                2,
                BOT,
                serde_json::json!({"text": "done", "room_progress": "delivered", "mentions": []}),
            ),
        ];
        assert_eq!(open_seqs(&records), Vec::<u64>::new());
    }

    #[test]
    fn a_wake_with_no_recipient_left_is_dormant_not_closed() {
        let wake = project_open_wakes(&[every_routine()]).remove(0);
        let roster = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        assert_eq!(wake.recipients(&roster(&[BOT, PEER])), [BOT]);
        assert!(!wake.is_dormant(&roster(&[PEER, BOT])));
        // Removed from the roster: dormant, and still an open wake — it comes
        // back unchanged when the Bot is added again.
        assert!(wake.is_dormant(&roster(&[PEER])));
        assert!(wake.recipients(&roster(&[PEER])).is_empty());
    }

    #[test]
    fn life_splits_waits_from_routines() {
        let wait_shapes = [
            json!({"to": [BOT], "run": {"command": ["x"]}}),
            json!({"to": [BOT], "at": "2026-12-05T09:00:00+08:00"}),
            json!({"to": [BOT], "in": 60}),
            json!({"to": [BOT], "every": 600, "once": true, "run": {"command": ["x"]}}),
        ];
        for shape in &wait_shapes {
            assert_eq!(clause(shape.clone()).life(), WakeLife::Wait, "{shape}");
        }
        let routine_shapes = [
            json!({"to": [BOT], "every": 600}),
            json!({"to": [BOT], "at": "2026-12-05T09:00:00+08:00", "every": 600}),
            json!({"to": [BOT], "every": 600, "run": {"command": ["x"]}}),
        ];
        for shape in &routine_shapes {
            assert_eq!(clause(shape.clone()).life(), WakeLife::Routine, "{shape}");
        }
    }

    #[test]
    fn an_anchored_routine_counts_from_its_anchor() {
        let written = DateTime::parse_from_rfc3339("2026-12-04T09:00:00+08:00").unwrap();
        let anchored =
            clause(json!({"to": [BOT], "at": "2026-12-04T09:00:00+08:00", "every": 600}));
        let at = |raw: &str| DateTime::parse_from_rfc3339(raw).unwrap();
        assert_eq!(anchored.first_occurrence(written), Some(written));
        assert_eq!(
            anchored.occurrence_time(written, 2),
            Some(at("2026-12-04T09:10:00+08:00"))
        );
        // The unanchored one starts one interval after it was written.
        let unanchored = clause(json!({"to": [BOT], "every": 600}));
        assert_eq!(
            unanchored.occurrence_time(written, 1),
            Some(at("2026-12-04T09:10:00+08:00"))
        );
        // A one-shot has only its first occurrence.
        let once = clause(json!({"to": [BOT], "in": 3600}));
        assert_eq!(
            once.occurrence_time(written, 1),
            Some(at("2026-12-04T10:00:00+08:00"))
        );
        assert_eq!(once.occurrence_time(written, 2), None);
    }

    #[test]
    fn the_grace_predicate_splits_late_from_missed() {
        let due = DateTime::parse_from_rfc3339("2026-12-04T09:00:00+08:00").unwrap();
        let almost = DateTime::parse_from_rfc3339("2026-12-04T20:59:00+08:00").unwrap();
        let past = DateTime::parse_from_rfc3339("2026-12-04T21:01:00+08:00").unwrap();
        assert!(!later_than_grace(due, almost.with_timezone(&Utc)));
        assert!(later_than_grace(due, past.with_timezone(&Utc)));
    }

    fn outcome(ending: WakeEnding, exit_code: Option<i64>, signal: Option<&str>) -> WakeOutcome {
        WakeOutcome {
            ending,
            scheduled_for: DateTime::parse_from_rfc3339("2026-12-05T09:10:00+08:00").unwrap(),
            exit_code,
            signal: signal.map(str::to_owned),
            duration_ms: Some(4100),
            tail: Some("ok\ndone".into()),
            timeout_status: None,
        }
    }

    #[test]
    fn a_timeout_status_is_rendered_verbatim_and_the_intent_words_no_kill() {
        let run = clause(json!({"to": [BOT], "every": 600, "run": {"command": ["ci.sh"]}}));
        let text = |outcome: WakeOutcome| firing_text("CI finished", &run, &outcome);
        // The evidence-derived status from `wake_settle.rs` travels as worded.
        let mut stopped = outcome(WakeEnding::Fired, None, Some("timeout"));
        stopped.timeout_status = Some("killed (timeout)".into());
        assert_eq!(text(stopped), "CI finished — ci.sh killed (timeout)");
        let mut natural = outcome(WakeEnding::Fired, Some(0), None);
        natural.timeout_status = Some("exited 0 after 00:00:04, past the timeout".into());
        assert_eq!(
            text(natural),
            "CI finished — ci.sh exited 0 after 00:00:04, past the timeout"
        );
        // Without a status the plain arms hold: an exit is never worded as a kill.
        assert_eq!(
            text(outcome(WakeEnding::Fired, Some(0), None)),
            "CI finished — ci.sh exited 0 after 00:00:04"
        );
    }

    #[test]
    fn firing_text_covers_each_ending_and_command_outcome() {
        let plain = clause(json!({"to": [BOT], "at": "2026-12-05T09:00:00+08:00"}));
        assert_eq!(
            firing_text(
                "CI finished",
                &plain,
                &outcome(WakeEnding::Fired, None, None)
            ),
            "CI finished"
        );
        assert_eq!(
            firing_text(
                "CI finished",
                &plain,
                &outcome(WakeEnding::Deadline, None, None)
            ),
            "CI finished"
        );
        assert_eq!(
            firing_text(
                "CI finished",
                &plain,
                &outcome(WakeEnding::Missed, None, None)
            ),
            "CI finished"
        );
        let run = clause(
            json!({"to": [BOT], "every": 600, "run": {"command": ["scripts/ci-status.sh", "--quiet"]}}),
        );
        assert_eq!(
            firing_text(
                "CI finished",
                &run,
                &outcome(WakeEnding::Fired, Some(0), None)
            ),
            "CI finished — scripts/ci-status.sh --quiet exited 0 after 00:00:04"
        );
        assert_eq!(
            firing_text(
                "CI finished",
                &run,
                &outcome(WakeEnding::Fired, Some(137), Some("timeout"))
            ),
            "CI finished — scripts/ci-status.sh --quiet killed (timeout)"
        );
        // A deadline never claims a kill that has not happened.
        assert_eq!(
            firing_text(
                "CI finished",
                &run,
                &outcome(WakeEnding::Deadline, None, Some("deadline"))
            ),
            "CI finished — scripts/ci-status.sh --quiet deadline passed; the command is being stopped"
        );
        assert_eq!(
            firing_text(
                "CI finished",
                &run,
                &outcome(WakeEnding::Deadline, Some(0), Some("deadline"))
            ),
            "CI finished — scripts/ci-status.sh --quiet exited 0 after 00:00:04, past the deadline"
        );
        assert_eq!(
            firing_text(
                "CI finished",
                &run,
                &outcome(WakeEnding::Fired, Some(15), Some("owner"))
            ),
            "CI finished — scripts/ci-status.sh --quiet killed (owner)"
        );
        assert_eq!(
            firing_text("CI finished", &run, &outcome(WakeEnding::Fired, None, None)),
            "CI finished — scripts/ci-status.sh --quiet lost: exit code unknown"
        );
        let refused = WakeOutcome {
            ending: WakeEnding::Failed,
            signal: Some("hc refused the launch: no such command".into()),
            ..outcome(WakeEnding::Failed, None, None)
        };
        assert_eq!(
            firing_text("CI finished", &run, &refused),
            "CI finished — scripts/ci-status.sh --quiet could not start (hc refused the launch: no such command)"
        );
    }

    #[test]
    fn the_firing_envelope_names_the_wake_and_its_key() {
        let run = clause(json!({"to": [BOT], "every": 600, "run": {"command": ["ci.sh"]}}));
        let (content, key) = firing_content(
            "room-1",
            12,
            3,
            "CI finished",
            &run,
            &outcome(WakeEnding::Fired, Some(0), None),
        );
        assert_eq!(key, "wake:room-1:12:3");
        let envelope: serde_json::Value = serde_json::from_str(&content).unwrap();
        assert_eq!(envelope["type"], "wake_event");
        assert_eq!(envelope["source_seq"], 12);
        assert_eq!(envelope["wake_event"]["occurrence"], 3);
        assert_eq!(envelope["mentions"], serde_json::json!([BOT]));
        assert_eq!(
            envelope["text"],
            "CI finished — ci.sh exited 0 after 00:00:04"
        );
        assert_eq!(envelope["wake_event"]["ending"], "fired");
        assert_eq!(
            envelope["wake_event"]["scheduled_for"],
            "2026-12-05T09:10:00+08:00"
        );
        assert_eq!(envelope["wake_event"]["exit_code"], 0);
        assert_eq!(envelope["wake_event"]["signal"], serde_json::Value::Null);
        assert_eq!(envelope["wake_event"]["duration_ms"], 4100);
        assert_eq!(envelope["wake_event"]["tail"], "ok\ndone");
    }

    #[test]
    fn tails_and_durations_render_as_the_page_shows() {
        assert_eq!(format_hms(4100), "00:00:04");
        assert_eq!(format_hms(3_661_000), "01:01:01");
    }

    #[test]
    fn entry_json_stores_facts_only() {
        let records = [wake_record(
            1,
            BOT,
            json!({"to": [BOT], "every": 600, "until": "2026-12-05T18:00:00+08:00", "run": {"command": ["ci.sh"]}}),
        )];
        let entry = project_open_wakes(&records).remove(0).entry_json();
        assert_eq!(entry["seq"], 1);
        assert_eq!(entry["author"], BOT);
        assert_eq!(entry["text"], "CI finished");
        assert_eq!(entry["life"], "routine");
        assert_eq!(entry["to"], serde_json::json!([BOT]));
        assert_eq!(entry["schedule"]["kind"], "every");
        assert_eq!(entry["schedule"]["seconds"], 600);
        assert_eq!(entry["schedule"]["anchor"], serde_json::Value::Null);
        assert_eq!(entry["run"]["command"], serde_json::json!(["ci.sh"]));
        assert_eq!(entry["run"]["timeout_secs"], 60);
        assert_eq!(entry["run"]["cwd"], serde_json::Value::Null);
        assert_eq!(entry["until"], "2026-12-05T18:00:00+08:00");
        assert_eq!(entry["lastFiring"], serde_json::Value::Null);
    }
}
