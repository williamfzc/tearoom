//! Soft Worker policy request & Owner 1-click approval auto-apply.
//! Bots submit a structured Ask carrying `policy_request`; only an Owner reply
//! with `reply_to` matching the Ask and approval label mutates `WorkerPolicy`
//! inside the same transaction. `allowCustomCommand` is strictly excluded.
use super::super::streams::{append_tx, content_tx, Stream};
use super::{canonical_agent, save_worker_policy_tx, WorkerPolicy};
use crate::core::{AppendRequest, Record, OWNER_AUTHOR, RUNTIME_AUTHOR};
use anyhow::{bail, Result};
use rusqlite::{params, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const POLICY_APPROVE_LABEL: &str = "Approve & apply";
pub const POLICY_REJECT_LABEL: &str = "Reject";

/// Whitelisted patch a Bot may request via an Owner approval Ask.
/// `deny_unknown_fields` ensures `allowCustomCommand` and other sensitive
/// settings can never sneak through an approval card.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerPolicyPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allow: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deny: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub models: BTreeMap<String, Option<String>>,
}

impl WorkerPolicyPatch {
    pub fn is_empty(&self) -> bool {
        self.default_agent.is_none()
            && self.allow.is_empty()
            && self.deny.is_empty()
            && self.models.is_empty()
    }

    pub fn validate_and_apply(&self, policy: &mut WorkerPolicy) -> Result<()> {
        if self.is_empty() {
            bail!("policy request must specify at least one change");
        }
        let ensure_canonical = |id: &str, field: &str| -> Result<()> {
            if canonical_agent(id) != Some(id) {
                bail!("invalid Worker Agent ID for {field}: {id:?}");
            }
            Ok(())
        };
        for id in &self.allow {
            ensure_canonical(id, "allow")?;
            policy.agents.entry(id.clone()).or_default().allowed = true;
        }
        for id in &self.deny {
            ensure_canonical(id, "deny")?;
            policy.agents.entry(id.clone()).or_default().allowed = false;
        }
        for (id, model) in &self.models {
            ensure_canonical(id, "models")?;
            let normalized = model
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .map(str::to_owned);
            policy.agents.entry(id.clone()).or_default().model = normalized;
        }
        if let Some(id) = &self.default_agent {
            ensure_canonical(id, "defaultAgent")?;
            if !policy.agents.get(id).is_some_and(|rule| rule.allowed) {
                bail!("defaultAgent {id:?} must name an enabled Worker Agent");
            }
            policy.priority.retain(|entry| entry != id);
            policy.priority.insert(0, id.clone());
        }
        if policy.allowed_agents().is_empty() {
            bail!("at least one Worker Agent must remain enabled");
        }
        Ok(())
    }

    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if !self.allow.is_empty() {
            parts.push(format!("allow {}", self.allow.join(", ")));
        }
        if !self.deny.is_empty() {
            parts.push(format!("deny {}", self.deny.join(", ")));
        }
        for (agent, model) in &self.models {
            match model.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
                Some(m) => parts.push(format!("model {agent}={m}")),
                None => parts.push(format!("clear model for {agent}")),
            }
        }
        if let Some(default_agent) = &self.default_agent {
            parts.push(format!("default {default_agent}"));
        }
        parts.join("; ")
    }

    pub fn build_ask_record(&self, reason: Option<&str>) -> Value {
        let summary = self.summary();
        let reason = reason.map(str::trim).filter(|s| !s.is_empty());
        let text = match reason {
            Some(why) => format!("Worker policy request: {summary}\nReason: {why}"),
            None => format!("Worker policy request: {summary}"),
        };
        let description = match reason {
            Some(why) => format!("Apply ({summary}) — {why}"),
            None => format!("Update Worker policy ({summary}) and allow matching spawns"),
        };
        json!({
            "text": text,
            "mentions": [OWNER_AUTHOR],
            "ask": {
                "questions": [{
                    "question": format!("Approve Worker policy change: {summary}?"),
                    "options": [
                        {
                            "label": POLICY_APPROVE_LABEL,
                            "description": description,
                            "recommended": true
                        },
                        {
                            "label": POLICY_REJECT_LABEL,
                            "description": "Keep current Worker policy unchanged"
                        }
                    ]
                }]
            },
            "policy_request": self,
        })
    }
}

/// If `reply` is an Owner approval of an open `policy_request` Ask Record on
/// the same stream, atomically apply the patch and emit a `worker_policy_applied`
/// runtime Record in `tx`.
pub(crate) fn apply_owner_policy_approval_tx(
    tx: &Transaction<'_>,
    stream: Stream,
    scope_id: &str,
    reply: &Record,
    reply_value: &Value,
) -> Result<Option<WorkerPolicy>> {
    if reply.author != OWNER_AUTHOR {
        return Ok(None);
    }
    if reply_value.get("ask_action").and_then(Value::as_str) == Some("skip") {
        return Ok(None);
    }
    let Some(ask_seq) = reply_value.get("reply_to").and_then(Value::as_u64) else {
        return Ok(None);
    };
    let reply_text = reply_value
        .as_str()
        .or_else(|| reply_value.get("text").and_then(Value::as_str))
        .unwrap_or("")
        .trim();
    if reply_text != POLICY_APPROVE_LABEL {
        return Ok(None);
    }
    let Ok(ask_raw) = content_tx(tx, stream, scope_id, ask_seq) else {
        return Ok(None);
    };
    let Ok(ask_value) = serde_json::from_str::<Value>(&ask_raw) else {
        return Ok(None);
    };
    let Some(raw_patch) = ask_value.get("policy_request") else {
        return Ok(None);
    };
    let addresses_owner = ask_value
        .get("mentions")
        .and_then(Value::as_array)
        .is_some_and(|items| items.iter().any(|item| item.as_str() == Some(OWNER_AUTHOR)));
    if !addresses_owner || !ask_value.get("ask").is_some_and(Value::is_object) {
        return Ok(None);
    }
    // Guard against double-applying an Ask that an earlier Owner reply closed.
    if has_prior_owner_reply_tx(tx, stream, scope_id, ask_seq, reply.seq)? {
        return Ok(None);
    }
    let patch: WorkerPolicyPatch = serde_json::from_value(raw_patch.clone())
        .map_err(|e| anyhow::anyhow!("invalid policy_request payload: {e}"))?;
    let mut policy = WorkerPolicy::load(tx)?;
    patch.validate_and_apply(&mut policy)?;
    save_worker_policy_tx(tx, &mut policy, OWNER_AUTHOR)?;

    let audit = json!({
        "type": "worker_policy_applied",
        "request_seq": ask_seq,
        "reply_to": reply.seq,
        "patch": patch,
        "defaultAgent": policy.default_agent,
        "allowedAgents": policy.allowed_agents(),
    });
    append_tx(
        tx,
        stream,
        scope_id,
        AppendRequest {
            author: RUNTIME_AUTHOR,
            content: &audit.to_string(),
            idempotency_key: "",
            allow_runtime_author: true,
        },
    )?;
    Ok(Some(policy))
}

fn has_prior_owner_reply_tx(
    tx: &Transaction<'_>,
    stream: Stream,
    scope_id: &str,
    ask_seq: u64,
    current_seq: u64,
) -> Result<bool> {
    let (table, col) = match stream {
        Stream::Project => ("project_records", "project_id"),
        Stream::Task => ("task_records", "task_id"),
    };
    let sql = format!(
        "SELECT 1 FROM {table}
         WHERE {col}=?1 AND seq<?2 AND author=?3
           AND json_valid(content)
           AND json_extract(content, '$.reply_to')=?4
         LIMIT 1"
    );
    let found: Option<i64> = tx
        .query_row(
            &sql,
            params![scope_id, current_seq as i64, OWNER_AUTHOR, ask_seq as i64],
            |r| r.get(0),
        )
        .ok();
    Ok(found.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn patch_rejects_unknown_fields_including_allow_custom_command() {
        let bad = json!({
            "allow": ["agy"],
            "allowCustomCommand": true
        });
        assert!(serde_json::from_value::<WorkerPolicyPatch>(bad).is_err());

        let bad_snake = json!({
            "allow_custom_command": true
        });
        assert!(serde_json::from_value::<WorkerPolicyPatch>(bad_snake).is_err());
    }

    #[test]
    fn patch_rejects_invalid_agent_and_empty_patch() {
        let mut policy = WorkerPolicy::default();
        assert!(WorkerPolicyPatch::default()
            .validate_and_apply(&mut policy)
            .is_err());

        let bad = WorkerPolicyPatch {
            allow: vec!["not-a-real-agent".into()],
            ..Default::default()
        };
        assert!(bad.validate_and_apply(&mut policy).is_err());
        assert!(!policy.agents.contains_key("not-a-real-agent"));
    }

    #[test]
    fn bot_policy_request_does_not_mutate_until_owner_approves() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("lead", &["pi".into()]).unwrap();
        let project = store
            .create_project("Board", std::slice::from_ref(&bot.id))
            .unwrap();
        let task = store.create_task(&project.id, "Use agy", "", &[]).unwrap();

        let patch = WorkerPolicyPatch {
            allow: vec!["agy".into()],
            models: BTreeMap::from([("agy".into(), Some("gemini-2.5-pro".into()))]),
            ..Default::default()
        };
        let ask_body = patch
            .build_ask_record(Some("Need agy for task"))
            .to_string();
        let ask = store
            .append_task(
                &task.id,
                AppendRequest {
                    author: &bot.id,
                    content: &ask_body,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();

        // Policy unchanged before Owner approves.
        assert!(!store
            .worker_policy()
            .unwrap()
            .allowed_agents()
            .contains(&"agy".to_owned()));

        // Non-owner replying "Approve & apply" must NOT change WorkerPolicy.
        let spoof = json!({"text": POLICY_APPROVE_LABEL, "reply_to": ask.seq}).to_string();
        store
            .append_task(
                &task.id,
                AppendRequest {
                    author: &bot.id,
                    content: &spoof,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        assert!(!store
            .worker_policy()
            .unwrap()
            .allowed_agents()
            .contains(&"agy".to_owned()));

        // Owner approving closes the Ask, updates policy, and emits audit event.
        let approve = json!({"text": POLICY_APPROVE_LABEL, "reply_to": ask.seq}).to_string();
        store
            .append_task(
                &task.id,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &approve,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();

        let updated = store.worker_policy().unwrap();
        assert!(updated.allowed_agents().contains(&"agy".to_owned()));
        assert_eq!(
            updated.agents.get("agy").and_then(|r| r.model.as_deref()),
            Some("gemini-2.5-pro")
        );
        // Subsequent admit_spawn_tx passes for agy with the approved model.
        assert!(store
            .validate_worker_command(
                &["agy".into(), "--model".into(), "gemini-2.5-pro".into()],
                true
            )
            .is_ok());

        let records = store.read_task(&task.id, 0, None).unwrap();
        assert!(crate::collab::task_open_asks(&records).is_empty());
        assert!(records.iter().any(|r| {
            r.author == RUNTIME_AUTHOR
                && serde_json::from_str::<Value>(r.content.get())
                    .is_ok_and(|v| v["type"] == "worker_policy_applied")
        }));
    }

    #[test]
    fn owner_reject_or_skip_closes_ask_without_changing_policy() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("lead", &["pi".into()]).unwrap();
        let project = store
            .create_project("Board", std::slice::from_ref(&bot.id))
            .unwrap();

        let patch = WorkerPolicyPatch {
            allow: vec!["codex".into()],
            ..Default::default()
        };
        let ask_body = patch.build_ask_record(None).to_string();

        // Test Reject on Project stream.
        let ask1 = store
            .append_project(
                &project.id,
                AppendRequest {
                    author: &bot.id,
                    content: &ask_body,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        let reject = json!({"text": POLICY_REJECT_LABEL, "reply_to": ask1.seq}).to_string();
        store
            .append_project(
                &project.id,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &reject,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        assert!(!store
            .worker_policy()
            .unwrap()
            .allowed_agents()
            .contains(&"codex".to_owned()));
        assert!(crate::collab::project_open_asks(
            &store.read_project(&project.id, 0, None).unwrap()
        )
        .is_empty());

        // Test skip on Project stream.
        let ask2 = store
            .append_project(
                &project.id,
                AppendRequest {
                    author: &bot.id,
                    content: &ask_body,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        let skip = json!({
            "text": "Skipped",
            "reply_to": ask2.seq,
            "quiet": true,
            "ask_action": "skip"
        })
        .to_string();
        store
            .append_project(
                &project.id,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &skip,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        assert!(!store
            .worker_policy()
            .unwrap()
            .allowed_agents()
            .contains(&"codex".to_owned()));
        assert!(crate::collab::project_open_asks(
            &store.read_project(&project.id, 0, None).unwrap()
        )
        .is_empty());
    }

    #[test]
    fn owner_approval_on_project_stream_updates_policy_and_rejects_second_apply() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("lead", &["pi".into()]).unwrap();
        let project = store
            .create_project("Board", std::slice::from_ref(&bot.id))
            .unwrap();

        let patch = WorkerPolicyPatch {
            allow: vec!["claude".into()],
            default_agent: Some("claude".into()),
            ..Default::default()
        };
        let ask = store
            .append_project(
                &project.id,
                AppendRequest {
                    author: &bot.id,
                    content: &patch.build_ask_record(None).to_string(),
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();

        let approve = json!({"text": POLICY_APPROVE_LABEL, "reply_to": ask.seq}).to_string();
        store
            .append_project(
                &project.id,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &approve,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        let policy = store.worker_policy().unwrap();
        assert_eq!(policy.default_agent, "claude");
        assert!(policy.allowed_agents().contains(&"claude".to_owned()));

        // A second reply targeting the same Ask does not apply twice.
        store
            .append_project(
                &project.id,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &approve,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        let records = store.read_project(&project.id, 0, None).unwrap();
        let applied_count = records
            .iter()
            .filter(|r| {
                r.author == RUNTIME_AUTHOR
                    && serde_json::from_str::<Value>(r.content.get())
                        .is_ok_and(|v| v["type"] == "worker_policy_applied")
            })
            .count();
        assert_eq!(applied_count, 1);
    }
}
