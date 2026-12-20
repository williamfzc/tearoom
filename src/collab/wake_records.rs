//! How a wake clause behaves against its Project's Records: the life
//! classification, the open-wake projection beside `project_open_asks`, and
//! the firing envelope (docs/architecture/wakes.md). Pure over Records and
//! instants — no processes; the scheduler in `dispatch/wakes.rs` acts on it.
use crate::collab::wake_validation::stored_wake_clause;
use crate::collab::wakes::{WakeClause, WakeGate, WakeTrigger};
use crate::core::{Record, RUNTIME_AUTHOR};
use chrono::{DateTime, Duration, FixedOffset, Utc};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The `type` of a firing Record; the one `tearoom`-authored Record the progress projection reads.
pub use crate::core::WAKE_EVENT_TYPE;

/// Occurrence index base reserved for explicit `wake_control: "trigger"` runs
/// so manual runs never collide with scheduled indices or shift cadence.
pub const MANUAL_OCCURRENCE_BASE: u64 = 1_000_000_000;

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
    pub fn life(&self) -> WakeLife {
        let one_shot = !self.trigger.is_recurring() && !matches!(self.trigger, WakeTrigger::Now);
        let command_wait = matches!(self.trigger, WakeTrigger::Now) && self.run.is_some();
        let once_check = self.trigger.is_recurring() && self.once;
        if one_shot || command_wait || once_check {
            WakeLife::Wait
        } else {
            WakeLife::Routine
        }
    }
}

/// One open wake of a Project, in seq order, with stored facts only.
#[derive(Clone, Debug)]
pub struct OpenWake {
    pub seq: u64,
    pub author: String,
    pub text: String,
    pub clause: WakeClause,
    /// Seq of the latest firing of this wake, if one has fired.
    pub last_firing: Option<u64>,
    /// Suspended by a `wake_control: "pause"` Record until `"resume"`.
    pub paused: bool,
    /// Control Record seqs requesting an immediate ad-hoc run not yet fired.
    pub pending_triggers: Vec<u64>,
}

impl OpenWake {
    /// The recipients still on the roster (or any Bot on a Task-bound wait).
    pub fn recipients(&self, roster: &[String]) -> Vec<String> {
        let on_task = self.clause.task.is_some();
        self.clause
            .to
            .iter()
            .filter(|id| on_task || roster.contains(id))
            .cloned()
            .collect()
    }

    /// Dormant: no Worker target and `to` names nobody reachable.
    pub fn is_dormant(&self, roster: &[String]) -> bool {
        self.clause.worker.is_none() && self.recipients(roster).is_empty()
    }

    /// Past its `until`; the CLI's open views stop counting it, the scheduler still closes it.
    pub fn expired(&self, now: DateTime<Utc>) -> bool {
        self.clause
            .until
            .is_some_and(|until| until <= now.fixed_offset())
    }

    pub fn entry_json(&self) -> Value {
        let scheduled_check = self.clause.trigger.is_recurring();
        let schedule = match &self.clause.trigger {
            WakeTrigger::Now => json!({"kind": "now"}),
            WakeTrigger::At { at } => json!({"kind": "at", "at": at.to_rfc3339()}),
            WakeTrigger::In { seconds } => json!({"kind": "in", "seconds": seconds}),
            WakeTrigger::Every { seconds, anchor } => json!({
                "kind": "every", "seconds": seconds, "anchor": anchor.map(|t| t.to_rfc3339()),
            }),
            WakeTrigger::Cron { expr, tz } => json!({"kind": "cron", "cron": expr, "tz": tz}),
        };
        let run = self.clause.run.as_ref().map(|r| {
            json!({"command": &r.command, "cwd": &r.cwd, "timeout_secs": r.effective_timeout_secs(scheduled_check)})
        });
        let worker = self.clause.worker.as_ref().map(|w| {
            json!({"command": &w.command, "cwd": &w.cwd, "prompt": &w.prompt, "notify": w.notify.as_str()})
        });
        json!({
            "seq": self.seq, "author": &self.author, "text": &self.text,
            "life": if self.clause.life() == WakeLife::Wait { "wait" } else { "routine" },
            "task": &self.clause.task, "paused": self.paused, "to": &self.clause.to,
            "worker": worker, "schedule": schedule, "run": run,
            "when": self.clause.when.map(WakeGate::as_str), "once": self.clause.once,
            "until": self.clause.until.map(|t| t.to_rfc3339()), "lastFiring": self.last_firing,
        })
    }
}

pub fn project_open_wakes(records: &[Record]) -> Vec<OpenWake> {
    let mut open: Vec<OpenWake> = Vec::new();
    let mut firings: BTreeMap<u64, u64> = BTreeMap::new();
    let mut fired_manual: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for record in records {
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(record.content.get()) else {
            continue;
        };
        if obj.get("cancel").and_then(Value::as_bool) == Some(true) {
            if let Some(seq) = obj.get("reply_to").and_then(Value::as_u64) {
                open.retain(|wake| wake.seq != seq);
            }
        }
        if record.author == RUNTIME_AUTHOR {
            if obj.get("type").and_then(Value::as_str) == Some(WAKE_EVENT_TYPE) {
                if let Some(source) = obj.get("source_seq").and_then(Value::as_u64) {
                    firings.insert(source, record.seq);
                    if let Some(occ) = obj
                        .get("wake_event")
                        .and_then(|e| e.get("occurrence"))
                        .and_then(Value::as_u64)
                    {
                        if occ >= MANUAL_OCCURRENCE_BASE {
                            fired_manual
                                .entry(source)
                                .or_default()
                                .push(occ - MANUAL_OCCURRENCE_BASE);
                        }
                    }
                    open.retain(|wake| wake.seq != source || wake.clause.life() != WakeLife::Wait);
                }
            }
            continue;
        }
        if let Some(action) = obj.get("wake_control").and_then(Value::as_str) {
            if let Some(seq) = obj.get("reply_to").and_then(Value::as_u64) {
                if let Some(wake) = open.iter_mut().find(|w| w.seq == seq) {
                    match action {
                        "pause" => wake.paused = true,
                        "resume" => wake.paused = false,
                        "trigger" => wake.pending_triggers.push(record.seq),
                        _ => {}
                    }
                }
            }
            continue;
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
                paused: false,
                pending_triggers: Vec::new(),
            });
        }
    }
    for wake in &mut open {
        wake.last_firing = firings.get(&wake.seq).copied();
        if let Some(done) = fired_manual.get(&wake.seq) {
            wake.pending_triggers.retain(|seq| !done.contains(seq));
        }
    }
    open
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

/// Build the firing's Record content JSON and its key `wake:{project}:{wake seq}:{occurrence}`; mentions are the resolved `to`.
pub fn firing_content(
    project_id: &str,
    wake_seq: u64,
    occurrence: u64,
    text: &str,
    clause: &WakeClause,
    outcome: &WakeOutcome,
) -> (String, String) {
    let mentions: &[String] = if clause.worker.is_some() {
        &[]
    } else {
        &clause.to
    };
    let content = json!({
        "type": WAKE_EVENT_TYPE,
        "source_seq": wake_seq,
        "mentions": mentions,
        "text": firing_text(text, clause, outcome),
        "wake_event": {
            "ending": outcome.ending.as_str(),
            "task": &clause.task,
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
        format!("wake:{project_id}:{wake_seq}:{occurrence}"),
    )
}

/// Include command outcomes and Worker refusals. Only hc evidence from
/// `wake_settle` may attribute an exit to a timeout, never stop intent alone.
pub fn firing_text(text: &str, clause: &WakeClause, outcome: &WakeOutcome) -> String {
    let Some(run) = &clause.run else {
        if outcome.ending == WakeEnding::Failed && clause.worker.is_some() {
            return format!(
                "{text} — could not start Worker ({})",
                outcome.signal.as_deref().unwrap_or("launch refused")
            );
        }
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
    let t = duration_ms / 1000;
    format!("{:02}:{:02}:{:02}", t / 3600, (t % 3600) / 60, t % 60)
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
            scope_id: "r".into(),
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
            serde_json::json!({"text": "cancel", "reply_to": of, "cancel": true}),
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
                    serde_json::json!({"text": "why this command?", "reply_to": 1}),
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
        // A cancel names a wake of its own Project only.
        let elsewhere = rec(
            2,
            OWNER_AUTHOR,
            serde_json::json!({"text": "x", "reply_to": {"project": "other", "seq": 1}, "cancel": true}),
        );
        assert_eq!(open_seqs(&[every_routine(), elsewhere]), [1]);
        // `cancel` must say true.
        let not_cancel = rec(
            2,
            OWNER_AUTHOR,
            serde_json::json!({"text": "x", "reply_to": 1, "cancel": false}),
        );
        assert_eq!(open_seqs(&[every_routine(), not_cancel]), [1]);

        // Task closure writes its linked-wake cancel as a runtime Record. It
        // must have the same projection effect as an explicit user cancel.
        assert_eq!(
            open_seqs(&[every_routine(), cancel(2, RUNTIME_AUTHOR, 1)]),
            Vec::<u64>::new()
        );
    }

    #[test]
    fn a_cancel_that_carries_a_wake_replaces_the_old_one() {
        let replacement = rec(
            2,
            BOT,
            serde_json::json!({
                "text": "CI finished",
                "wake": {"to": [BOT], "every": 1200},
                "reply_to": 1,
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
            "project-1",
            12,
            3,
            "CI finished",
            &run,
            &outcome(WakeEnding::Fired, Some(0), None),
        );
        assert_eq!(key, "wake:project-1:12:3");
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
        assert_eq!(entry["run"]["timeout_secs"], 120);
        assert_eq!(entry["run"]["cwd"], serde_json::Value::Null);
        assert_eq!(entry["until"], "2026-12-05T18:00:00+08:00");
        assert_eq!(entry["lastFiring"], serde_json::Value::Null);
    }
}
