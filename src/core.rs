//! Stable domain values shared by the Store and the application-facing layers.
//! Persistence owns transactions; this module owns names, IDs, Record wire
//! values, and — in `entities` — the four product entities.
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use unicode_general_category::{get_general_category, GeneralCategory};

mod entities;
pub use entities::{Bot, Project, Task, TaskStatus, Worker, WorkerState};

pub const OWNER_AUTHOR: &str = "owner";
pub const WAKE_EVENT_TYPE: &str = "wake_event";
pub const RUNTIME_EVENT_TYPES: &[&str] = &[
    WAKE_EVENT_TYPE,
    "task_status",
    "worker_spawn",
    "worker_report",
    "worker_blocked",
    "worker_done",
];

pub const RUNTIME_AUTHOR: &str = "tearoom";

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Record {
    pub scope_id: String,
    pub seq: u64,
    pub author: String,
    pub at: String,
    pub content: Box<RawValue>,
}

pub struct AppendRequest<'a> {
    pub author: &'a str,
    pub content: &'a str,
    pub idempotency_key: &'a str,
    pub allow_runtime_author: bool,
}

pub fn is_reserved_name(value: &str) -> bool {
    matches!(value, "owner" | "tearoom" | "all")
}

/// A Bot name starts with a letter or digit and continues with letters,
/// digits, `_`, or `-`; a reserved name is never a Bot name.
pub fn valid_bot_name(name: &str) -> bool {
    if is_reserved_name(name) {
        return false;
    }
    let mut chars = name.chars();
    matches!(chars.next(), Some(ch) if letter_or_digit(ch)) && chars.all(name_char)
}

fn letter_or_digit(ch: char) -> bool {
    matches!(
        get_general_category(ch),
        GeneralCategory::UppercaseLetter
            | GeneralCategory::LowercaseLetter
            | GeneralCategory::TitlecaseLetter
            | GeneralCategory::ModifierLetter
            | GeneralCategory::OtherLetter
            | GeneralCategory::DecimalNumber
    )
}

fn name_char(ch: char) -> bool {
    letter_or_digit(ch) || ch == '_' || ch == '-'
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('.')
        && !matches!(id, "." | "..")
        && !id.contains(['/', '\\', '\0'])
        && !is_reserved_name(id)
}

/// Build an immutable `<ascii-slug>-<8hex>` identifier from a human hint.
pub fn generate_id(hint: &str, fallback: &str) -> String {
    let mut slug = String::with_capacity(24);
    let mut prev_dash = false;
    for ch in hint.chars() {
        if slug.len() >= 24 {
            break;
        }
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            slug.push(lower);
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    let prefix = if slug.is_empty() { fallback } else { &slug };
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut hasher = Sha256::new();
    hasher.update(std::process::id().to_le_bytes());
    hasher.update(nanos.to_le_bytes());
    hasher.update(seq.to_le_bytes());
    hasher.update(hint.as_bytes());
    let suffix = hex::encode(&hasher.finalize()[..4]);
    format!("{prefix}-{suffix}")
}

/// Compact JSON without altering key order or string escapes.
pub fn compact_json(raw: &str) -> Result<String> {
    if raw.is_empty() {
        bail!("content is required");
    }
    let _: Box<RawValue> = serde_json::from_str(raw)?;
    let mut out = String::with_capacity(raw.len());
    let mut quoted = false;
    let mut escaped = false;
    for ch in raw.chars() {
        if quoted {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                quoted = false;
            }
        } else if ch == '"' {
            quoted = true;
            out.push(ch);
        } else if !matches!(ch, ' ' | '\t' | '\n' | '\r') {
            out.push(ch);
        }
    }
    Ok(out)
}

pub fn fingerprint(author: &str, compact: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(author.as_bytes());
    digest.update([0]);
    digest.update(compact.as_bytes());
    hex::encode(digest.finalize())
}

pub fn escape_json(json: String) -> String {
    json.replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

/// Normalize a classification tag against `^[a-z0-9][a-z0-9:_-]{0,31}$`.
pub fn normalize_tag(raw: &str) -> Result<String> {
    let tag = raw.trim().to_ascii_lowercase();
    if tag.is_empty() || tag.len() > 32 {
        bail!("tag {raw:?} must be 1..=32 ASCII characters");
    }
    let bytes = tag.as_bytes();
    if !bytes[0].is_ascii_lowercase() && !bytes[0].is_ascii_digit() {
        bail!("tag {raw:?} must start with an ASCII letter or digit");
    }
    if !bytes[1..]
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b':' | b'_' | b'-'))
    {
        bail!("tag {raw:?} may only use lowercase ASCII letters, digits, ':', '_', and '-'");
    }
    Ok(tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_valid_and_unique() {
        let a = generate_id("My Builder!", "bot");
        let b = generate_id("My Builder!", "bot");
        assert!(a.starts_with("my-builder-"));
        assert_ne!(a, b);
        assert!(valid_id(&a));
        assert!(generate_id("中文机器人", "bot").starts_with("bot-"));
        assert!(!valid_id("owner"));
        assert!(!valid_id("tearoom"));
        assert!(!valid_id("all"));
        assert!(!valid_id(".hidden"));
        assert!(!valid_id("a/b"));
    }

    #[test]
    fn compact_and_escape_preserve_valid_json() {
        let compact = compact_json("{\n  \"b\": 1, \"a\": \"x y\"\n}").unwrap();
        assert_eq!(compact, "{\"b\":1,\"a\":\"x y\"}");
        assert_eq!(escape_json("<&>".into()), "\\u003c\\u0026\\u003e");
    }
}
