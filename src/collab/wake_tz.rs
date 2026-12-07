//! IANA TZif v2/v3 and fixed-offset timezone resolution for Wake `cron`
//! schedules (docs/architecture/wakes.md). Zero external dependencies.
use crate::collab::wakes::{refuse, WakeRefusal};
use chrono::{DateTime, FixedOffset, Local, NaiveDateTime, TimeZone, Utc};

/// Resolved timezone for evaluating a cron expression.
#[derive(Clone, Debug)]
pub enum WakeTz {
    Local,
    Fixed(FixedOffset),
    Tzif(TzifZone),
}

#[derive(Clone, Debug)]
pub struct TzifZone {
    transitions: Vec<i64>,
    type_indices: Vec<u8>,
    offsets: Vec<i32>,
}

/// Validate and load an optional IANA timezone name (or fixed `±HH:MM` offset).
pub fn parse_tz(tz: Option<&str>) -> Result<WakeTz, WakeRefusal> {
    let Some(raw) = tz.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(WakeTz::Local);
    };
    if matches!(raw, "UTC" | "Etc/UTC" | "Z" | "GMT" | "Etc/GMT") {
        return Ok(WakeTz::Fixed(FixedOffset::east_opt(0).unwrap()));
    }
    if let Some(fixed) = parse_fixed_offset(raw) {
        return Ok(WakeTz::Fixed(fixed));
    }
    if raw.starts_with('/') || raw.contains("..") || raw.contains('\\') {
        return Err(refuse(format!("unknown timezone {raw:?}")));
    }
    for root in ["/usr/share/zoneinfo", "/var/db/timezone/zoneinfo"] {
        let path = std::path::Path::new(root).join(raw);
        if let Ok(bytes) = std::fs::read(&path) {
            if let Some(zone) = parse_tzif(&bytes) {
                return Ok(WakeTz::Tzif(zone));
            }
        }
    }
    Err(refuse(format!("unknown timezone {raw:?}")))
}

impl WakeTz {
    pub fn offset_at(&self, utc_secs: i64) -> FixedOffset {
        match self {
            Self::Local => {
                let dt = Utc
                    .timestamp_opt(utc_secs, 0)
                    .single()
                    .unwrap_or_else(Utc::now);
                *dt.with_timezone(&Local).offset()
            }
            Self::Fixed(off) => *off,
            Self::Tzif(zone) => FixedOffset::east_opt(zone.offset_secs(utc_secs))
                .unwrap_or_else(|| FixedOffset::east_opt(0).unwrap()),
        }
    }

    pub fn to_local(&self, utc: DateTime<Utc>) -> DateTime<FixedOffset> {
        utc.with_timezone(&self.offset_at(utc.timestamp()))
    }

    pub fn resolve_local(&self, naive: NaiveDateTime) -> Option<DateTime<FixedOffset>> {
        let off = self.offset_at(naive.and_utc().timestamp());
        let candidate = off.from_local_datetime(&naive).earliest()?;
        let check = self.offset_at(candidate.with_timezone(&Utc).timestamp());
        if check == off {
            return Some(candidate);
        }
        let adjusted = check.from_local_datetime(&naive).earliest()?;
        (self.offset_at(adjusted.with_timezone(&Utc).timestamp()) == check).then_some(adjusted)
    }
}

impl TzifZone {
    fn offset_secs(&self, utc_secs: i64) -> i32 {
        if self.offsets.is_empty() {
            return 0;
        }
        if self.transitions.is_empty() {
            return self.offsets[0];
        }
        let pos = self.transitions.partition_point(|&t| t <= utc_secs);
        let idx = if pos == 0 {
            0
        } else {
            usize::from(*self.type_indices.get(pos - 1).unwrap_or(&0))
        };
        *self.offsets.get(idx).unwrap_or(&self.offsets[0])
    }
}

fn parse_tzif(bytes: &[u8]) -> Option<TzifZone> {
    if bytes.len() < 44 || &bytes[0..4] != b"TZif" {
        return None;
    }
    let (start, wide) = if matches!(bytes[4], b'2' | b'3') {
        let skip = tzif_block_len(bytes, 0, false)?;
        if bytes.get(skip..skip + 4) == Some(b"TZif") {
            (skip, true)
        } else {
            (0, false)
        }
    } else {
        (0, false)
    };
    parse_tzif_block(bytes, start, wide)
}

fn tzif_block_len(bytes: &[u8], off: usize, wide: bool) -> Option<usize> {
    let u = |i: usize| -> Option<usize> {
        Some(u32::from_be_bytes(bytes.get(off + i..off + i + 4)?.try_into().ok()?) as usize)
    };
    let tw = if wide { 8 } else { 4 };
    Some(44 + u(32)? * (tw + 1) + u(36)? * 6 + u(40)? + u(28)? * (tw + 4) + u(24)? + u(20)?)
}

fn parse_tzif_block(bytes: &[u8], off: usize, wide: bool) -> Option<TzifZone> {
    let u = |i: usize| -> Option<usize> {
        Some(u32::from_be_bytes(bytes.get(off + i..off + i + 4)?.try_into().ok()?) as usize)
    };
    let (timecnt, typecnt, tw) = (u(32)?, u(36)?, if wide { 8 } else { 4 });
    let mut pos = off + 44;
    let mut transitions = Vec::with_capacity(timecnt);
    for _ in 0..timecnt {
        let t = if wide {
            i64::from_be_bytes(bytes.get(pos..pos + 8)?.try_into().ok()?)
        } else {
            i32::from_be_bytes(bytes.get(pos..pos + 4)?.try_into().ok()?) as i64
        };
        transitions.push(t);
        pos += tw;
    }
    let type_indices = bytes.get(pos..pos + timecnt)?.to_vec();
    pos += timecnt;
    let mut offsets = Vec::with_capacity(typecnt);
    for _ in 0..typecnt {
        offsets.push(i32::from_be_bytes(
            bytes.get(pos..pos + 4)?.try_into().ok()?,
        ));
        pos += 6;
    }
    Some(TzifZone {
        transitions,
        type_indices,
        offsets,
    })
}

fn parse_fixed_offset(raw: &str) -> Option<FixedOffset> {
    let sign = match raw.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let (h, m) = raw[1..].split_once(':')?;
    let (hh, mm): (i32, i32) = (h.parse().ok()?, m.parse().ok()?);
    (hh <= 23 && mm <= 59)
        .then(|| FixedOffset::east_opt(sign * (hh * 3600 + mm * 60)))
        .flatten()
}
