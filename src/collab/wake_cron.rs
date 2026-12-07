//! Standard 5-field POSIX cron parser and occurrence arithmetic for Wake
//! schedules (docs/architecture/wakes.md). Timezone loading lives in `wake_tz`.
use crate::collab::wake_tz::{self, WakeTz};
use crate::collab::wakes::{refuse, WakeRefusal};
use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, NaiveDateTime, Timelike, Utc};

pub use wake_tz::parse_tz;

/// Parsed 5-field POSIX cron schedule (`minute hour dom month dow`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CronSpec {
    minutes: u64,
    hours: u32,
    dom: u32,
    months: u16,
    dow: u8,
    dom_star: bool,
    dow_star: bool,
}

/// Parse a 5-field POSIX cron expression (`min hour dom month dow`).
pub fn parse_cron(expr: &str) -> Result<CronSpec, WakeRefusal> {
    let fields: Vec<&str> = expr.split_whitespace().collect();
    if fields.len() != 5 {
        return Err(refuse(
            "cron must have 5 whitespace-separated fields (min hour dom month dow)",
        ));
    }
    Ok(CronSpec {
        minutes: parse_field(fields[0], 0, 59, false)?,
        hours: parse_field(fields[1], 0, 23, false)? as u32,
        dom: parse_field(fields[2], 1, 31, false)? as u32,
        months: parse_field(fields[3], 1, 12, false)? as u16,
        dow: parse_field(fields[4], 0, 7, true)? as u8,
        dom_star: fields[2] == "*",
        dow_star: fields[4] == "*",
    })
}

/// Next cron match strictly after `after_utc`, bounded to 8 years so impossible
/// calendar dates (like Feb 31) return `None` cleanly instead of looping.
pub fn next_after(
    spec: &CronSpec,
    tz: &WakeTz,
    after_utc: DateTime<Utc>,
) -> Option<DateTime<FixedOffset>> {
    let start_utc = after_utc.with_nanosecond(0)? + Duration::minutes(1);
    let mut cur = tz.to_local(start_utc).naive_local();
    let max_year = cur.year() + 8;
    while cur.year() <= max_year {
        if !bit_set(spec.months as u64, cur.month()) {
            cur = next_month(cur)?;
            continue;
        }
        if !spec.day_matches(cur.date()) {
            cur = next_day(cur)?;
            continue;
        }
        if !bit_set(spec.hours as u64, cur.hour()) {
            cur = next_hour(cur)?;
            continue;
        }
        if !bit_set(spec.minutes, cur.minute()) {
            cur += Duration::minutes(1);
            continue;
        }
        if let Some(dt) = tz.resolve_local(cur) {
            if dt.with_timezone(&Utc) > after_utc {
                return Some(dt);
            }
        }
        cur += Duration::minutes(1);
    }
    None
}

/// Compute occurrence `index` (1-based) strictly after `written_at`.
pub fn occurrence_time(
    expr: &str,
    tz_name: Option<&str>,
    written_at: DateTime<FixedOffset>,
    index: u64,
) -> Option<DateTime<FixedOffset>> {
    if index == 0 {
        return None;
    }
    let spec = parse_cron(expr).ok()?;
    let tz = parse_tz(tz_name).ok()?;
    let mut cursor = written_at.with_timezone(&Utc);
    let mut hit = None;
    for _ in 0..index {
        let next = next_after(&spec, &tz, cursor)?;
        cursor = next.with_timezone(&Utc);
        hit = Some(next);
    }
    hit
}

/// Highest 1-based occurrence index at or before `now`.
pub fn latest_index(
    expr: &str,
    tz_name: Option<&str>,
    written_at: DateTime<FixedOffset>,
    now: DateTime<FixedOffset>,
) -> Option<u64> {
    let spec = parse_cron(expr).ok()?;
    let tz = parse_tz(tz_name).ok()?;
    let now_utc = now.with_timezone(&Utc);
    let mut cursor = written_at.with_timezone(&Utc);
    if now_utc <= cursor {
        return None;
    }
    let mut count = 0u64;
    while let Some(next) = next_after(&spec, &tz, cursor) {
        let next_utc = next.with_timezone(&Utc);
        if next_utc > now_utc {
            break;
        }
        count += 1;
        cursor = next_utc;
    }
    (count >= 1).then_some(count)
}

impl CronSpec {
    fn day_matches(&self, date: NaiveDate) -> bool {
        let dom_ok = bit_set(self.dom as u64, date.day());
        let dow_ok = bit_set(self.dow as u64, date.weekday().num_days_from_sunday());
        match (self.dom_star, self.dow_star) {
            (true, true) => true,
            (false, true) => dom_ok,
            (true, false) => dow_ok,
            (false, false) => dom_ok || dow_ok,
        }
    }
}

fn parse_field(raw: &str, min: u32, max: u32, is_dow: bool) -> Result<u64, WakeRefusal> {
    let mut mask = 0u64;
    for part in raw.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((lhs, rhs)) => {
                let step: u32 = rhs
                    .parse()
                    .map_err(|_| refuse(format!("invalid cron step {part:?}")))?;
                if step == 0 {
                    return Err(refuse(format!("cron step must be >= 1 in {part:?}")));
                }
                (lhs, step)
            }
            None => (part, 1),
        };
        let (start, end) = if range == "*" {
            (min, if is_dow { 6 } else { max })
        } else if let Some((a, b)) = range.split_once('-') {
            let a: u32 = a
                .parse()
                .map_err(|_| refuse(format!("invalid cron value {part:?}")))?;
            let b: u32 = b
                .parse()
                .map_err(|_| refuse(format!("invalid cron value {part:?}")))?;
            if a < min || b > max || a > b {
                return Err(refuse(format!("cron range out of bounds in {part:?}")));
            }
            (a, b)
        } else {
            let v: u32 = range
                .parse()
                .map_err(|_| refuse(format!("invalid cron value {part:?}")))?;
            if v < min || v > max {
                return Err(refuse(format!("cron value out of bounds in {part:?}")));
            }
            (v, if part.contains('/') { max } else { v })
        };
        let mut cur = start;
        while cur <= end {
            let bit = if is_dow && cur == 7 { 0 } else { cur };
            mask |= 1u64 << bit;
            cur += step;
        }
    }
    if mask == 0 {
        return Err(refuse(format!("empty cron field {raw:?}")));
    }
    Ok(mask)
}

fn bit_set(mask: u64, value: u32) -> bool {
    value < 64 && (mask & (1u64 << value)) != 0
}
fn next_month(dt: NaiveDateTime) -> Option<NaiveDateTime> {
    let (y, m) = if dt.month() == 12 {
        (dt.year() + 1, 1)
    } else {
        (dt.year(), dt.month() + 1)
    };
    NaiveDate::from_ymd_opt(y, m, 1)?.and_hms_opt(0, 0, 0)
}
fn next_day(dt: NaiveDateTime) -> Option<NaiveDateTime> {
    dt.date().succ_opt()?.and_hms_opt(0, 0, 0)
}
fn next_hour(dt: NaiveDateTime) -> Option<NaiveDateTime> {
    (dt + Duration::hours(1)).with_minute(0)?.with_second(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_daily_weekday_and_step_cron_in_shanghai_tz() {
        let written = DateTime::parse_from_rfc3339("2026-12-07T00:30:00+08:00").unwrap();
        let first = occurrence_time("0 1 * * *", Some("Asia/Shanghai"), written, 1).unwrap();
        assert_eq!(first.to_rfc3339(), "2026-12-07T01:00:00+08:00");
        let second = occurrence_time("0 1 * * *", Some("Asia/Shanghai"), written, 2).unwrap();
        assert_eq!(second.to_rfc3339(), "2026-12-08T01:00:00+08:00");

        let now = DateTime::parse_from_rfc3339("2026-12-09T01:05:00+08:00").unwrap();
        assert_eq!(
            latest_index("0 1 * * *", Some("Asia/Shanghai"), written, now),
            Some(3)
        );
        let fri = DateTime::parse_from_rfc3339("2026-12-11T09:00:00+08:00").unwrap();
        let mon = occurrence_time("45 8 * * 1-5", Some("Asia/Shanghai"), fri, 1).unwrap();
        assert_eq!(mon.to_rfc3339(), "2026-12-14T08:45:00+08:00");
    }

    #[test]
    fn refuses_bad_cron_and_unknown_timezone() {
        assert!(parse_cron("0 1 * *").is_err());
        assert!(parse_cron("60 1 * * *").is_err());
        assert!(parse_cron("*/0 * * * *").is_err());
        assert!(parse_tz(Some("Mars/Olympus")).is_err());
        assert!(parse_tz(Some("../etc/passwd")).is_err());
    }
}
