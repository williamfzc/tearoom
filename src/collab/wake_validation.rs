//! Parsing and validating wake clauses: every clause refusal the write path
//! can produce, one per rule, each rendered as a `wake: …` message
//! (docs/architecture/wakes.md). `validate_wake_clause` is the boundary the
//! `send` write path calls before anything is stored; `stored_wake_clause`
//! reads a clause back leniently for `wake_records` and the scheduler. The
//! shape of the whole payload is `wake_payload.rs`'s.
use crate::collab::wakes::{refuse, WakeClause, WakeGate, WakeRefusal, WakeRun, WakeTrigger};
use crate::core::OWNER_AUTHOR;
use chrono::{DateTime, FixedOffset, Utc};
use serde_json::{Map, Value};
use std::path::{Component, Path};

/// Parse and validate a `wake` clause against the Project's roster and the
/// writing Bot, before anything is stored; `now` anchors the `until` check.
/// `resolve` maps a Bot name or id to its Bot id (the Store at the CLI
/// boundary, identity over stored ids).
pub fn validate_wake_clause(
    wake: &Value,
    author: &str,
    roster: &[String],
    now: DateTime<Utc>,
    resolve: &dyn Fn(&str) -> Option<String>,
) -> Result<WakeClause, WakeRefusal> {
    let clause = parse_wake_clause(wake, author, resolve)?;
    if let Some(id) = clause.to.iter().find(|id| !roster.contains(id)) {
        return Err(refuse(format!(
            "recipient {id:?} is not on the Project roster"
        )));
    }
    // A legal integer is not always a time: every arithmetic here is checked,
    // and a plan that cannot be placed on the calendar is refused now rather
    // than stored as a wake that could never fire.
    let first = clause
        .first_occurrence(now.fixed_offset())
        .ok_or_else(|| refuse("this plan cannot be placed on the calendar"))?;
    if matches!(clause.trigger, WakeTrigger::Every { .. })
        && clause.occurrence_time(now.fixed_offset(), 2).is_none()
    {
        return Err(refuse("every is too long to recur on the calendar"));
    }
    if let Some(until) = clause.until.filter(|until| *until < first) {
        return Err(refuse(format!(
            "until {} is earlier than the first occurrence",
            until.to_rfc3339()
        )));
    }
    Ok(clause)
}

/// Parse and validate one `wake` object into a clause: recipients, a valid
/// trigger, the floors, `once`/`when` placement, `run` shape, and `until`.
pub fn parse_wake_clause(
    wake: &Value,
    author: &str,
    resolve: &dyn Fn(&str) -> Option<String>,
) -> Result<WakeClause, WakeRefusal> {
    let Value::Object(obj) = wake else {
        return Err(refuse("the clause must be a JSON object"));
    };
    let task = match obj.get("task") {
        None => None,
        Some(value) => Some(
            value
                .as_str()
                .filter(|id| !id.trim().is_empty())
                .ok_or_else(|| refuse("task must be a non-empty Task reference"))?
                .to_owned(),
        ),
    };
    let to = resolve_recipients(obj.get("to"), author, resolve)?;
    let run = parse_run(obj.get("run"))?;
    let trigger = parse_trigger(obj)?;
    if matches!(trigger, WakeTrigger::Now) && run.is_none() {
        return Err(refuse(
            "a wake with no trigger must carry run; there is nothing to wait for",
        ));
    }
    let once = match obj.get("once") {
        None => false,
        Some(Value::Bool(once)) => *once,
        Some(_) => return Err(refuse("once must be a boolean")),
    };
    let gated = matches!(trigger, WakeTrigger::Every { .. }) && run.is_some();
    if once && !gated {
        return Err(refuse("once is only valid with every and run"));
    }
    let when = match obj.get("when") {
        None => gated.then_some(WakeGate::Success),
        Some(Value::String(gate)) if gate == "success" || gate == "failure" => {
            if !gated {
                return Err(refuse("when is only valid with every and run"));
            }
            Some(if gate == "success" {
                WakeGate::Success
            } else {
                WakeGate::Failure
            })
        }
        Some(_) => return Err(refuse("when must be \"success\" or \"failure\"")),
    };
    let until = obj
        .get("until")
        .map(|value| parse_time(value, "until"))
        .transpose()?;
    Ok(WakeClause {
        task,
        to,
        trigger,
        run,
        when,
        once,
        until,
    })
}

/// Parse one stored wake clause leniently; a clause that no longer parses is
/// not a wake the projection can reason about.
pub fn stored_wake_clause(wake: &Value, author: &str) -> Option<WakeClause> {
    parse_wake_clause(wake, author, &|token: &str| Some(token.to_owned())).ok()
}

fn resolve_recipients(
    to: Option<&Value>,
    author: &str,
    resolve: &dyn Fn(&str) -> Option<String>,
) -> Result<Vec<String>, WakeRefusal> {
    let required =
        || refuse("to is required: a non-empty array of recipients on the Project roster");
    let Some(Value::Array(items)) =
        to.filter(|to| !matches!(to, Value::Array(empty) if empty.is_empty()))
    else {
        return Err(required());
    };
    let mut ids = Vec::with_capacity(items.len());
    for item in items {
        let Some(token) = item.as_str() else {
            return Err(required());
        };
        let id = match token {
            "@owner" => return Err(refuse("@owner is not a wake recipient")),
            "@all" => return Err(refuse("@all is not a wake recipient")),
            "@self" if author.is_empty() || author == OWNER_AUTHOR => {
                return Err(refuse("@self is refused on an owner-written wake"))
            }
            "@self" => author.to_owned(),
            other => resolve(other.strip_prefix('@').unwrap_or(other)).ok_or_else(|| {
                refuse(format!("recipient {other:?} is not on the Project roster"))
            })?,
        };
        // Duplicates are refused the way `--to` refuses them, not deduplicated.
        if ids.contains(&id) {
            return Err(refuse(format!("recipient {id:?} mentioned more than once")));
        }
        ids.push(id);
    }
    Ok(ids)
}

fn parse_trigger(obj: &Map<String, Value>) -> Result<WakeTrigger, WakeRefusal> {
    let at = obj
        .get("at")
        .map(|value| parse_time(value, "at"))
        .transpose()?;
    let in_secs = parse_seconds(obj.get("in"), "in")?;
    let every = parse_seconds(obj.get("every"), "every")?;
    if in_secs.is_some() && every.is_some() {
        return Err(refuse("in never combines with every"));
    }
    if at.is_some() && in_secs.is_some() {
        return Err(refuse("at and in cannot combine"));
    }
    if let Some(seconds) = every {
        if seconds < 60 {
            return Err(refuse("every must be at least 60 seconds"));
        }
        return Ok(WakeTrigger::Every {
            seconds,
            anchor: at,
        });
    }
    if let Some(seconds) = in_secs {
        if seconds < 1 {
            return Err(refuse("in must be at least 1 second"));
        }
        return Ok(WakeTrigger::In { seconds });
    }
    Ok(match at {
        Some(at) => WakeTrigger::At { at },
        None => WakeTrigger::Now,
    })
}

/// Whole seconds, or a refusal: JSON floats carrying a fraction are refused.
fn parse_seconds(value: Option<&Value>, field: &str) -> Result<Option<i64>, WakeRefusal> {
    let Some(value) = value else {
        return Ok(None);
    };
    let whole = |fraction: f64| {
        (fraction.fract() == 0.0 && fraction.abs() <= 9.0e15).then_some(fraction as i64)
    };
    value
        .as_i64()
        .or_else(|| value.as_f64().and_then(whole))
        .map(Some)
        .ok_or_else(|| refuse(format!("{field} must be a whole number of seconds")))
}

fn parse_time(value: &Value, field: &str) -> Result<DateTime<FixedOffset>, WakeRefusal> {
    let bad = || {
        refuse(format!(
            "{field} must be an ISO 8601 timestamp with an explicit offset"
        ))
    };
    value
        .as_str()
        .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .ok_or_else(bad)
}

fn parse_run(value: Option<&Value>) -> Result<Option<WakeRun>, WakeRefusal> {
    let Some(value) = value else {
        return Ok(None);
    };
    let Value::Object(obj) = value else {
        return Err(refuse("run must be an object"));
    };
    let bad_command = || refuse("run.command must be a non-empty array of non-empty strings");
    let words = match obj.get("command") {
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .filter(|word| !word.is_empty())
                    .map(str::to_owned)
            })
            .collect::<Option<Vec<_>>>()
            .filter(|command| !command.is_empty()),
        _ => None,
    };
    let Some(command) = words else {
        return Err(bad_command());
    };
    let cwd = match obj.get("cwd") {
        None => None,
        Some(Value::String(cwd)) if !cwd.trim().is_empty() && cwd_stays_in_files_dir(cwd) => {
            Some(cwd.clone())
        }
        Some(_) => return Err(refuse(
            "run.cwd must be an absolute path or a relative path under the Project files directory",
        )),
    };
    let timeout_secs = match parse_seconds(obj.get("timeout_secs"), "run.timeout_secs")? {
        None => None,
        Some(secs) if secs >= 1 => Some(secs as u64),
        Some(_) => {
            return Err(refuse(
                "run.timeout_secs must be a positive whole number of seconds",
            ))
        }
    };
    Ok(Some(WakeRun {
        command,
        cwd,
        timeout_secs,
    }))
}

/// A relative `run.cwd` resolves against the Project files directory, so it
/// must not climb out of it; absolute paths are the writer's own ground.
fn cwd_stays_in_files_dir(cwd: &str) -> bool {
    let mut depth = 0i32;
    for component in Path::new(cwd).components() {
        match component {
            Component::Normal(_) => depth += 1,
            Component::ParentDir if depth > 0 => depth -= 1,
            Component::ParentDir => return false,
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) => return true,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const BOT: &str = "builder-1a2b3c4d";

    fn resolve(token: &str) -> Option<String> {
        match token {
            "Builder" | BOT => Some(BOT.to_owned()),
            "Peer" => Some("peer-1a2b3c4d".to_owned()),
            _ => None,
        }
    }

    fn parse(wake: Value, author: &str) -> Result<WakeClause, WakeRefusal> {
        parse_wake_clause(&wake, author, &resolve)
    }

    fn refusal(wake: Value) -> String {
        parse(wake, BOT).unwrap_err().to_string()
    }

    #[test]
    fn a_valid_clause_resolves_recipients_and_defaults_the_gate() {
        let clause = parse(
            json!({"to": ["@self", "Peer"], "every": 600.0, "until": "2026-12-05T18:00:00+08:00",
                   "once": true, "run": {"command": ["scripts/ci-status.sh"]}, "when": "success"}),
            BOT,
        )
        .unwrap();
        assert_eq!(clause.to, [BOT, "peer-1a2b3c4d"]);
        assert_eq!(
            clause.trigger,
            WakeTrigger::Every {
                seconds: 600,
                anchor: None
            }
        );
        assert_eq!(clause.when, Some(WakeGate::Success));
        assert!(clause.once);
        assert!(clause.until.is_some());
        assert!(clause.run.as_ref().unwrap().cwd.is_none());
    }

    #[test]
    fn every_refusal_reason_is_distinct_and_prefixed() {
        assert_eq!(
            refusal(json!({})),
            "wake: to is required: a non-empty array of recipients on the Project roster"
        );
        assert_eq!(
            refusal(json!({"to": []})),
            "wake: to is required: a non-empty array of recipients on the Project roster"
        );
        assert_eq!(
            refusal(json!({"to": ["@owner"]})),
            "wake: @owner is not a wake recipient"
        );
        assert_eq!(
            refusal(json!({"to": ["@all"]})),
            "wake: @all is not a wake recipient"
        );
        assert_eq!(
            parse(json!({"to": ["@self"]}), "owner")
                .unwrap_err()
                .to_string(),
            "wake: @self is refused on an owner-written wake"
        );
        assert_eq!(
            refusal(json!({"to": ["Ghost"]})),
            "wake: recipient \"Ghost\" is not on the Project roster"
        );
        assert_eq!(
            refusal(json!({"to": ["@nobody"]})),
            "wake: recipient \"@nobody\" is not on the Project roster"
        );
        assert_eq!(
            refusal(json!({"to": [BOT, "Builder"]})),
            "wake: recipient \"builder-1a2b3c4d\" mentioned more than once"
        );
        assert_eq!(
            refusal(json!({"to": [BOT]})),
            "wake: a wake with no trigger must carry run; there is nothing to wait for"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "at": "no offset"})),
            "wake: at must be an ISO 8601 timestamp with an explicit offset"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "at": 9})),
            "wake: at must be an ISO 8601 timestamp with an explicit offset"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "at": "2026-12-05T09:00:00+08:00", "in": 5})),
            "wake: at and in cannot combine"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "in": 5, "every": 600})),
            "wake: in never combines with every"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "every": 30})),
            "wake: every must be at least 60 seconds"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "in": 0})),
            "wake: in must be at least 1 second"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "in": 1.5})),
            "wake: in must be a whole number of seconds"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "every": 90.5})),
            "wake: every must be a whole number of seconds"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "in": 60, "once": true})),
            "wake: once is only valid with every and run"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "in": 60, "when": "success"})),
            "wake: when is only valid with every and run"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "in": 60, "when": "maybe"})),
            "wake: when must be \"success\" or \"failure\""
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "in": 60, "once": "yes"})),
            "wake: once must be a boolean"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "run": {}})),
            "wake: run.command must be a non-empty array of non-empty strings"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "run": {"command": []}})),
            "wake: run.command must be a non-empty array of non-empty strings"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "run": {"command": ["", "x"]}})),
            "wake: run.command must be a non-empty array of non-empty strings"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "run": {"command": [3]}})),
            "wake: run.command must be a non-empty array of non-empty strings"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "run": {"command": ["x"], "cwd": "../out"}})),
            "wake: run.cwd must be an absolute path or a relative path under the Project files directory"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "run": {"command": ["x"], "cwd": ""}})),
            "wake: run.cwd must be an absolute path or a relative path under the Project files directory"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "run": {"command": ["x"], "timeout_secs": 0}})),
            "wake: run.timeout_secs must be a positive whole number of seconds"
        );
        assert_eq!(
            refusal(json!({"to": [BOT], "run": 3})),
            "wake: run must be an object"
        );
        assert_eq!(
            refusal(json!("nope")),
            "wake: the clause must be a JSON object"
        );
    }

    #[test]
    fn validate_refuses_recipients_outside_the_roster() {
        let wake = json!({"to": ["Peer"], "in": 60});
        let roster = vec![BOT.to_owned()];
        let error = validate_wake_clause(&wake, BOT, &roster, Utc::now(), &resolve).unwrap_err();
        assert_eq!(
            error.to_string(),
            "wake: recipient \"peer-1a2b3c4d\" is not on the Project roster"
        );
        let wide = vec![BOT.to_owned(), "peer-1a2b3c4d".to_owned()];
        assert!(validate_wake_clause(&wake, BOT, &wide, Utc::now(), &resolve).is_ok());
    }

    #[test]
    fn validate_refuses_until_earlier_than_the_first_occurrence() {
        let roster = vec![BOT.to_owned()];
        let now = DateTime::parse_from_rfc3339("2026-12-04T09:00:00+08:00").unwrap();
        let now = now.with_timezone(&Utc);
        // The first occurrence of an `in` wake is written_at + in.
        let late_until = json!({"to": [BOT], "in": 3600, "until": "2026-12-04T09:30:00+08:00"});
        let error = validate_wake_clause(&late_until, BOT, &roster, now, &resolve).unwrap_err();
        assert_eq!(
            error.to_string(),
            "wake: until 2026-12-04T09:30:00+08:00 is earlier than the first occurrence"
        );
        // The first occurrence of an anchored `every` is the anchor itself.
        let anchored = json!({
            "to": [BOT], "at": "2026-12-05T09:00:00+08:00", "every": 600,
            "until": "2026-12-05T08:00:00+08:00"
        });
        assert_eq!(
            validate_wake_clause(&anchored, BOT, &roster, now, &resolve)
                .unwrap_err()
                .to_string(),
            "wake: until 2026-12-05T08:00:00+08:00 is earlier than the first occurrence"
        );
        // `until` at or after the first occurrence stands.
        let ok = json!({
            "to": [BOT], "at": "2026-12-05T09:00:00+08:00", "every": 600,
            "until": "2026-12-05T09:00:00+08:00"
        });
        assert!(validate_wake_clause(&ok, BOT, &roster, now, &resolve).is_ok());
    }

    #[test]
    fn triggers_take_the_five_legal_forms() {
        let at = "2026-12-05T09:00:00+08:00";
        assert_eq!(
            parse(json!({"to": [BOT], "at": at}), BOT).unwrap().trigger,
            WakeTrigger::At { at: parsed(at) }
        );
        assert_eq!(
            parse(json!({"to": [BOT], "in": 5}), BOT).unwrap().trigger,
            WakeTrigger::In { seconds: 5 }
        );
        assert_eq!(
            parse(json!({"to": [BOT], "at": at, "every": 600}), BOT)
                .unwrap()
                .trigger,
            WakeTrigger::Every {
                seconds: 600,
                anchor: Some(parsed(at))
            }
        );
        assert_eq!(
            parse(json!({"to": [BOT], "run": {"command": ["x"]}}), BOT)
                .unwrap()
                .trigger,
            WakeTrigger::Now
        );
        // An `at` in the past stays legal: a late or missed occurrence later.
        assert!(parse(json!({"to": [BOT], "at": "2020-01-01T00:00:00+00:00"}), BOT).is_ok());
    }

    #[test]
    fn stored_clauses_parse_leniently_and_drop_garbage() {
        let stored = json!({"to": [BOT], "in": 60});
        assert_eq!(
            stored_wake_clause(&stored, "owner").unwrap().trigger,
            WakeTrigger::In { seconds: 60 }
        );
        assert!(stored_wake_clause(&json!({"in": 60}), "owner").is_none());
    }

    fn parsed(raw: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(raw).unwrap()
    }

    #[test]
    fn a_plan_that_cannot_be_placed_is_refused_at_write() {
        for plan in [
            json!({"to": ["@self"], "in": 9_000_000_000_000_000_000i64}),
            json!({"to": ["@self"], "in": 9_000_000_000_000_000i64}),
            json!({"to": ["@self"], "every": 9_000_000_000_000_000i64}),
            json!({"to": ["@self"], "at": "2030-01-01T00:00:00+00:00", "every": 9_000_000_000_000_000i64}),
        ] {
            let refusal =
                validate_wake_clause(&plan, "b-1", &["b-1".to_owned()], Utc::now(), &resolve)
                    .unwrap_err()
                    .to_string();
            assert!(refusal.contains("calendar"), "{plan}: {refusal}");
        }
        // An anchored plan is placed at its anchor, and recurs from there.
        let placed = json!({"to": ["@self"], "at": "2030-01-01T00:00:00+00:00", "every": 600});
        assert!(
            validate_wake_clause(&placed, "b-1", &["b-1".to_owned()], Utc::now(), &resolve).is_ok()
        );
    }
}
