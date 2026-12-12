//! Shared workspace-level Agent quota/rate-limit cooldown state.
//!
//! Cooldowns are advisory runtime state stored under `workspace_settings`
//! (`worker_cooldowns`) so cross-session Bots and Side Chats avoid repeatedly
//! dispatching to an Agent that just hit a usage or rate limit.
use super::super::Store;
use super::canonical_agent;
use crate::core::RUNTIME_AUTHOR;
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const COOLDOWN_KEY: &str = "worker_cooldowns";
pub const DEFAULT_COOLDOWN_SECS: i64 = 15 * 60;
const MAX_REASON_CHARS: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCooldown {
    pub until: String,
    pub reason: String,
    pub worker_id: String,
    pub detected_at: String,
}

/// Detect explicit provider usage-limit or rate-limit errors in diagnostic text
/// and return the matching trimmed line (bounded for storage and summaries).
pub fn detect_quota_limit(text: &str) -> Option<String> {
    for line in text.lines().rev() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        let matched = lower.contains("hit your usage limit")
            || lower.contains("usage limit")
            || lower.contains("rate limit")
            || lower.contains("rate_limit_exceeded")
            || lower.contains("too many requests")
            || lower.contains("quota exceeded")
            || lower.contains("resource_exhausted")
            || lower.contains("exhausted your capacity")
            || lower.contains("http 429")
            || lower.contains("status 429")
            || lower.contains("429 too many");
        if matched {
            return Some(trimmed.chars().take(MAX_REASON_CHARS).collect());
        }
    }
    None
}

fn load_active_cooldowns_conn(
    conn: &Connection,
    now: DateTime<Utc>,
) -> Result<BTreeMap<String, AgentCooldown>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value_json FROM workspace_settings WHERE key=?1",
            [COOLDOWN_KEY],
            |row| row.get(0),
        )
        .optional()?;
    let Some(raw) = raw else {
        return Ok(BTreeMap::new());
    };
    let mut map: BTreeMap<String, AgentCooldown> = serde_json::from_str(&raw).unwrap_or_default();
    map.retain(|_, entry| {
        DateTime::parse_from_rfc3339(&entry.until)
            .map(|until| until.with_timezone(&Utc) > now)
            .unwrap_or(false)
    });
    Ok(map)
}

fn save_cooldown_tx(
    tx: &Connection,
    agent: &str,
    worker_id: &str,
    reason: &str,
    duration_secs: i64,
    now: DateTime<Utc>,
) -> Result<AgentCooldown> {
    let mut map = load_active_cooldowns_conn(tx, now)?;
    let target_until = now + Duration::seconds(duration_secs.max(1));
    let final_until = map
        .get(agent)
        .and_then(|existing| DateTime::parse_from_rfc3339(&existing.until).ok())
        .map(|existing| existing.with_timezone(&Utc).max(target_until))
        .unwrap_or(target_until);
    let entry = AgentCooldown {
        until: final_until.to_rfc3339(),
        reason: reason.trim().chars().take(MAX_REASON_CHARS).collect(),
        worker_id: worker_id.to_owned(),
        detected_at: now.to_rfc3339(),
    };
    map.insert(agent.to_owned(), entry.clone());
    let value = serde_json::to_string(&map)?;
    tx.execute(
        "INSERT INTO workspace_settings(key,value_json,updated_at,updated_by)
         VALUES(?1,?2,?3,?4)
         ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json,
           updated_at=excluded.updated_at,updated_by=excluded.updated_by",
        params![COOLDOWN_KEY, value, now.to_rfc3339(), RUNTIME_AUTHOR],
    )?;
    Ok(entry)
}

/// Inspect optional diagnostic/activity text for a quota limit and, if matched,
/// record a workspace cooldown for the Worker's canonical Agent in `tx`.
pub(crate) fn record_cooldown_from_text_tx(
    tx: &Transaction<'_>,
    command: &[String],
    worker_id: &str,
    text: Option<&str>,
) -> Result<Option<(String, AgentCooldown)>> {
    let Some(agent) = command.first().and_then(|p| canonical_agent(p)) else {
        return Ok(None);
    };
    let Some(reason) = text.and_then(detect_quota_limit) else {
        return Ok(None);
    };
    let entry = save_cooldown_tx(
        tx,
        agent,
        worker_id,
        &reason,
        DEFAULT_COOLDOWN_SECS,
        Utc::now(),
    )?;
    Ok(Some((agent.to_owned(), entry)))
}

impl Store {
    pub fn active_agent_cooldowns(&self) -> Result<BTreeMap<String, AgentCooldown>> {
        let conn = self.conn()?;
        load_active_cooldowns_conn(&conn, Utc::now())
    }

    pub fn record_agent_cooldown(
        &self,
        agent: &str,
        worker_id: &str,
        reason: &str,
        duration_secs: i64,
    ) -> Result<AgentCooldown> {
        let canonical = canonical_agent(agent).unwrap_or(agent);
        let conn = self.conn()?;
        save_cooldown_tx(
            &conn,
            canonical,
            worker_id,
            reason,
            duration_secs,
            Utc::now(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_quota_limit_matches_usage_and_rate_limit_lines() {
        assert_eq!(
            detect_quota_limit("some output\nYou've hit your usage limit. Try again at 10:12 PM."),
            Some("You've hit your usage limit. Try again at 10:12 PM.".into())
        );
        assert_eq!(
            detect_quota_limit("Error: API rate limit exceeded\n"),
            Some("Error: API rate limit exceeded".into())
        );
        assert_eq!(
            detect_quota_limit("HTTP 429 Too Many Requests"),
            Some("HTTP 429 Too Many Requests".into())
        );
        assert_eq!(detect_quota_limit("exit 1: file 429 not found"), None);
        assert_eq!(detect_quota_limit("all tests passed"), None);
    }

    #[test]
    fn cooldowns_persist_and_prune_expired_entries() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        assert!(store.active_agent_cooldowns().unwrap().is_empty());

        let recorded = store
            .record_agent_cooldown("codex", "w-1", "You've hit your usage limit.", 600)
            .unwrap();
        assert_eq!(recorded.worker_id, "w-1");
        let active = store.active_agent_cooldowns().unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active["codex"].reason, "You've hit your usage limit.");

        // Inject an already-expired entry directly and verify it is filtered out.
        let past = (Utc::now() - Duration::seconds(60)).to_rfc3339();
        let mut raw = store.active_agent_cooldowns().unwrap();
        raw.insert(
            "pi".into(),
            AgentCooldown {
                until: past,
                reason: "old limit".into(),
                worker_id: "w-old".into(),
                detected_at: "2026-01-01T00:00:00Z".into(),
            },
        );
        let conn = store.conn().unwrap();
        conn.execute(
            "UPDATE workspace_settings SET value_json=?1 WHERE key=?2",
            params![serde_json::to_string(&raw).unwrap(), COOLDOWN_KEY],
        )
        .unwrap();
        drop(conn);

        let reopened = Store::open_or_init(dir.path()).unwrap();
        let after = reopened.active_agent_cooldowns().unwrap();
        assert!(after.contains_key("codex"));
        assert!(!after.contains_key("pi"));
    }
}
