//! The wake clause: the plan a Bot or the owner parks in one Record
//! (docs/architecture/wakes.md). This file owns the clause types and the
//! clause's own occurrence arithmetic; their parsing and validation live in
//! `wake_validation.rs`, and a clause's life against its Project's Records —
//! the open-wake projection and the firing envelope — in `wake_records.rs`.
//! The stored clause is kept as written except `wake.to`, rewritten to
//! resolved Bot ids before the Record is stored: Bots can be renamed, ids
//! cannot.
use chrono::{DateTime, Duration, FixedOffset};

/// A refusal to store a wake clause; Display prefixes the user-facing
/// message with `wake: ` at the boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WakeRefusal(pub String);

impl std::fmt::Display for WakeRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "wake: {}", self.0)
    }
}

pub(crate) fn refuse(message: impl Into<String>) -> WakeRefusal {
    WakeRefusal(message.into())
}

/// The command exit a recurring check lets fire (the clause's `when`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WakeGate {
    Success,
    Failure,
}

/// The optional command run before a firing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WakeRun {
    pub command: Vec<String>,
    /// As written; a relative path resolves against Task files or Project files.
    pub cwd: Option<String>,
    pub timeout_secs: Option<u64>,
}

impl WakeRun {
    /// 60 s by default on a scheduled check (`every` + `run`), none on a wait.
    pub fn effective_timeout_secs(&self, scheduled_check: bool) -> Option<u64> {
        self.timeout_secs.or_else(|| scheduled_check.then_some(60))
    }
}

/// The trigger: none (now), `at`, `in`, `every` alone, `every` anchored at
/// `at`. `in` never combines with `every`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WakeTrigger {
    Now,
    At {
        at: DateTime<FixedOffset>,
    },
    In {
        seconds: i64,
    },
    Every {
        seconds: i64,
        anchor: Option<DateTime<FixedOffset>>,
    },
}

/// One parsed `wake` clause; `to` holds resolved Bot ids.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WakeClause {
    pub task: Option<String>,
    pub to: Vec<String>,
    pub trigger: WakeTrigger,
    pub run: Option<WakeRun>,
    /// `Some` only on a recurring check, defaulting to `Success` there.
    pub when: Option<WakeGate>,
    pub once: bool,
    pub until: Option<DateTime<FixedOffset>>,
}

impl WakeClause {
    /// The wake's first occurrence, from the Record's own timestamp; the
    /// anchor itself for an `every` written with one. `None` when the plan
    /// cannot be placed on the calendar — the write path refuses it there.
    pub fn first_occurrence(
        &self,
        written_at: DateTime<FixedOffset>,
    ) -> Option<DateTime<FixedOffset>> {
        match self.trigger {
            WakeTrigger::Now => Some(written_at),
            WakeTrigger::At { at } => Some(at),
            WakeTrigger::In { seconds } => {
                written_at.checked_add_signed(Duration::try_seconds(seconds)?)
            }
            WakeTrigger::Every { seconds, anchor } => match anchor {
                Some(at) => Some(at),
                None => written_at.checked_add_signed(Duration::try_seconds(seconds)?),
            },
        }
    }

    /// When occurrence `index` (from 1) falls, counted from `written_at`:
    /// a one-shot has only the first; an unanchored `every` starts one
    /// interval after the wake was written, an anchored one at its anchor.
    /// Every step is checked — the interval itself, its multiples, and the
    /// date — so a plan that leaves the calendar is `None`, never a panic.
    pub fn occurrence_time(
        &self,
        written_at: DateTime<FixedOffset>,
        index: u64,
    ) -> Option<DateTime<FixedOffset>> {
        match self.trigger {
            WakeTrigger::Now | WakeTrigger::At { .. } | WakeTrigger::In { .. } => (index == 1)
                .then(|| self.first_occurrence(written_at))
                .flatten(),
            WakeTrigger::Every { seconds, anchor } => {
                let base = anchor.unwrap_or(written_at);
                let steps = if anchor.is_some() {
                    index.checked_sub(1)?
                } else {
                    index
                };
                base.checked_add_signed(
                    Duration::try_seconds(seconds)?.checked_mul(i32::try_from(steps).ok()?)?,
                )
            }
        }
    }

    /// The latest occurrence at or before `now` — exact to the sub-second:
    /// the candidate comes from checked whole-second division (no loop over
    /// occurrences), then steps back while its `occurrence_time` is after
    /// `now`, which the truncated difference can overcount by one. An
    /// unanchored `every` puts occurrence k at base + k·interval, an anchored
    /// one puts occurrence 1 at its anchor, and a one-shot has only its
    /// first. `None` before the first occurrence falls due.
    pub fn latest_index(
        &self,
        written_at: DateTime<FixedOffset>,
        now: DateTime<FixedOffset>,
    ) -> Option<u64> {
        match self.trigger {
            WakeTrigger::Now | WakeTrigger::At { .. } | WakeTrigger::In { .. } => self
                .first_occurrence(written_at)
                .filter(|first| *first <= now)
                .map(|_| 1),
            WakeTrigger::Every { seconds, anchor } => {
                if seconds <= 0 {
                    return None;
                }
                let base = anchor.unwrap_or(written_at);
                if now < base {
                    return None; // even the first occurrence is in the future
                }
                let elapsed = u64::try_from(now.timestamp().checked_sub(base.timestamp())?).ok()?;
                let seconds = u64::try_from(seconds).ok()?;
                // An interval of centuries stays on the calendar: clamp the
                // candidate to what `occurrence_time` can compute, and the
                // step-back below settles the exact index in O(1).
                let steps = (elapsed / seconds).min(i32::MAX as u64);
                let mut index = if anchor.is_some() {
                    steps.checked_add(1)?
                } else {
                    steps
                };
                while index >= 1
                    && self
                        .occurrence_time(written_at, index)
                        .is_none_or(|time| time > now)
                {
                    index -= 1;
                }
                (index >= 1).then_some(index)
            }
        }
    }

    /// The latest occurrence at or before `now` past the `attempted` ones:
    /// the one a late wake catches up with, never more than one per tick.
    pub fn latest_due(
        &self,
        written_at: DateTime<FixedOffset>,
        attempted: u64,
        now: DateTime<FixedOffset>,
    ) -> Option<(u64, DateTime<FixedOffset>)> {
        let latest = self.latest_index(written_at, now)?;
        (latest > attempted)
            .then(|| self.occurrence_time(written_at, latest))
            .flatten()
            .map(|at| (latest, at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clause(trigger: WakeTrigger) -> WakeClause {
        WakeClause {
            task: None,
            to: vec!["b-1".into()],
            trigger,
            run: None,
            when: None,
            once: false,
            until: None,
        }
    }

    fn at(raw: &str) -> chrono::DateTime<chrono::FixedOffset> {
        DateTime::parse_from_rfc3339(raw).unwrap()
    }

    #[test]
    fn first_occurrence_comes_from_the_wake_itself_or_the_anchor() {
        let written = at("2026-12-04T09:00:00+08:00");
        let first = |trigger| clause(trigger).first_occurrence(written);
        assert_eq!(first(WakeTrigger::Now), Some(written));
        assert_eq!(
            first(WakeTrigger::At {
                at: at("2026-12-06T09:00:00+08:00")
            }),
            Some(at("2026-12-06T09:00:00+08:00"))
        );
        assert_eq!(
            first(WakeTrigger::In { seconds: 3600 }),
            Some(at("2026-12-04T10:00:00+08:00"))
        );
        assert_eq!(
            first(WakeTrigger::Every {
                seconds: 600,
                anchor: None
            }),
            Some(at("2026-12-04T09:10:00+08:00"))
        );
    }

    #[test]
    fn a_plan_that_leaves_the_calendar_is_none_never_a_panic() {
        let written = at("2026-12-04T09:00:00+08:00");
        let far = clause(WakeTrigger::In { seconds: i64::MAX });
        assert_eq!(far.first_occurrence(written), None);
        let routine = clause(WakeTrigger::Every {
            seconds: 600,
            anchor: None,
        });
        assert!(routine.occurrence_time(written, 2).is_some());
        assert_eq!(routine.occurrence_time(written, u64::MAX), None);
        // A one-shot has only its first occurrence.
        assert_eq!(far.occurrence_time(written, 2), None);
    }

    #[test]
    fn the_latest_due_occurrence_is_the_newest_one_not_past_attempted() {
        let written = at("2026-12-04T09:00:00+08:00");
        let routine = clause(WakeTrigger::Every {
            seconds: 600,
            anchor: None,
        });
        let due = |attempted: u64, now: &str| routine.latest_due(written, attempted, at(now));
        // Nothing is due before the first interval has passed.
        assert_eq!(due(0, "2026-12-04T09:05:00+08:00"), None);
        assert_eq!(
            due(0, "2026-12-04T09:10:00+08:00"),
            Some((1, at("2026-12-04T09:10:00+08:00")))
        );
        // Three intervals missed: only the newest is due, once.
        assert_eq!(
            due(0, "2026-12-04T09:31:00+08:00"),
            Some((3, at("2026-12-04T09:30:00+08:00")))
        );
        assert_eq!(due(3, "2026-12-04T09:31:00+08:00"), None);
    }

    #[test]
    fn an_anchor_centuries_back_jumps_straight_to_its_occurrence() {
        let written = at("2026-12-04T09:00:00+08:00");
        let anchor = at("1926-12-04T09:00:00+08:00");
        let anchored = clause(WakeTrigger::Every {
            seconds: 60,
            anchor: Some(anchor),
        });
        let now = at("2026-12-04T09:01:00+08:00");
        // The occurrence a century of minutes lands on, computed by division.
        let expected = (now.timestamp() - anchor.timestamp()) / 60 + 1;
        assert_eq!(
            anchored.latest_index(written, now),
            Some(expected as u64),
            "occurrence {expected} is the newest one at or before now"
        );
        let (index, scheduled_for) = anchored.latest_due(written, 0, now).unwrap();
        assert_eq!(index, expected as u64);
        assert_eq!(
            scheduled_for,
            anchored.occurrence_time(written, expected as u64).unwrap()
        );
        // Before the anchor even the first occurrence is in the future.
        let early = at("1926-12-04T08:59:00+08:00");
        assert_eq!(anchored.latest_index(written, early), None);
        assert_eq!(anchored.latest_due(written, 0, early), None);
    }

    #[test]
    fn the_latest_index_is_exact_at_a_fractional_minute_boundary() {
        // Anchor 12:00:00.900, every 60 s: at 12:01:00.100 occurrence 2 has
        // not fallen due yet — the truncated second difference would say 2.
        let written = at("2026-12-04T12:00:00.900+08:00");
        let anchor = at("2026-12-04T12:00:00.900+08:00");
        let anchored = clause(WakeTrigger::Every {
            seconds: 60,
            anchor: Some(anchor),
        });
        let now = at("2026-12-04T12:01:00.100+08:00");
        assert_eq!(anchored.latest_index(written, now), Some(1));
        assert_eq!(
            anchored.latest_index(written, at("2026-12-04T12:01:00.900+08:00")),
            Some(2)
        );
        // Unanchored, the first occurrence is one interval after it was
        // written: at the same instants nothing, then occurrence 1.
        let unanchored = clause(WakeTrigger::Every {
            seconds: 60,
            anchor: None,
        });
        assert_eq!(unanchored.latest_index(written, now), None);
        assert_eq!(
            unanchored.latest_index(written, at("2026-12-04T12:01:00.900+08:00")),
            Some(1)
        );
    }

    #[test]
    fn timeout_defaults_to_sixty_only_for_a_scheduled_check() {
        let run = WakeRun {
            command: vec!["x".into()],
            cwd: None,
            timeout_secs: None,
        };
        assert_eq!(run.effective_timeout_secs(true), Some(60));
        assert_eq!(run.effective_timeout_secs(false), None);
        let tuned = WakeRun {
            command: vec!["x".into()],
            cwd: None,
            timeout_secs: Some(5),
        };
        assert_eq!(tuned.effective_timeout_secs(true), Some(5));
    }
}
