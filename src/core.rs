//! Domain entities (Bot, Room, Record), ID generation, and JSON helpers.
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_ROOM_DEPTH: usize = 32;
pub const OWNER_AUTHOR: &str = "owner";
pub const RUNTIME_AUTHOR: &str = "tearoom";
/// The Record types the runtime alone writes, beside the author it alone may
/// use: the one-hop child state event and the wake firing. `send` refuses
/// them from anyone else, so no hand-written Record can pose as a system
/// event.
pub const CHILD_PROGRESS_TYPE: &str = "child_progress";
pub const WAKE_EVENT_TYPE: &str = "wake_event";
pub const RUNTIME_EVENT_TYPES: &[&str] = &[CHILD_PROGRESS_TYPE, WAKE_EVENT_TYPE];

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Bot {
    pub id: String,
    pub name: String,
    pub command: Vec<String>,
    pub created: String,
}

/// What a Room is for, fixed at creation: work organized under projects, or
/// one Bot's direct conversation with the owner.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RoomKind {
    #[default]
    Project,
    Direct,
}

impl RoomKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Direct => "direct",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Room {
    pub id: String,
    pub number: u64,
    pub title: String,
    #[serde(default)]
    pub kind: RoomKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub roster: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinator: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    pub created: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Record {
    pub room: String,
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

/// Derive a starter Room title from the first non-blank line of a brief/note.
pub fn derive_starter_title(note: &str) -> Option<String> {
    let line = note
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())?
        .trim_start_matches('#')
        .trim();
    if line.is_empty() {
        return None;
    }
    let mut out = String::new();
    for ch in line.chars().take(80) {
        out.push(ch);
    }
    Some(out.trim_end().to_owned())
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
