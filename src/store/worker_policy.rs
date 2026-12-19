//! Owner-controlled Worker runtime policy. Discovery and interactive Bot
//! runtimes are separate; this module only admits commands that spawn Workers.
#[path = "worker_cooldown.rs"]
mod worker_cooldown;
#[path = "worker_policy_request.rs"]
mod worker_policy_request;
pub(crate) use worker_cooldown::record_cooldown_from_text_tx;
pub use worker_cooldown::{detect_quota_limit, AgentCooldown, DEFAULT_COOLDOWN_SECS};
pub(crate) use worker_policy_request::apply_owner_policy_approval_tx;
pub use worker_policy_request::{WorkerPolicyPatch, POLICY_APPROVE_LABEL, POLICY_REJECT_LABEL};

use super::streams::{append_tx, Stream};
use super::Store;
use crate::core::{AppendRequest, RUNTIME_AUTHOR};
use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkerPolicy {
    pub default_agent: String,
    pub allow_custom_command: bool,
    /// When enabled, Tearoom injects worktree guidance into Bot doorbells so
    /// Agents create a Git worktree and bind it as the Task's workspace.
    pub worktree_prompt: bool,
    pub agents: BTreeMap<String, WorkerAgentPolicy>,
    #[serde(default)]
    pub priority: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkerAgentPolicy {
    pub allowed: bool,
    pub model: Option<String>,
}

impl Default for WorkerPolicy {
    fn default() -> Self {
        let mut agents = BTreeMap::new();
        agents.insert(
            "pi".into(),
            WorkerAgentPolicy {
                allowed: true,
                model: None,
            },
        );
        Self {
            default_agent: "pi".into(),
            allow_custom_command: false,
            worktree_prompt: false,
            agents,
            priority: vec!["pi".into()],
        }
    }
}

impl WorkerPolicy {
    pub(crate) fn load(conn: &Connection) -> Result<Self> {
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM workspace_settings WHERE key='worker_policy'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        match raw {
            Some(raw) => {
                let mut policy: Self = serde_json::from_str(&raw)?;
                policy.reconcile_priority();
                Ok(policy)
            }
            None => Ok(Self::default()),
        }
    }

    fn reconcile_priority(&mut self) {
        if self.priority.is_empty()
            && self
                .agents
                .get(&self.default_agent)
                .is_some_and(|rule| rule.allowed)
        {
            self.priority.push(self.default_agent.clone());
        }
        for id in self.agents.keys() {
            if !self.priority.contains(id) {
                self.priority.push(id.clone());
            }
        }
        if let Some(id) = self
            .priority
            .iter()
            .find(|id| self.agents.get(*id).is_some_and(|rule| rule.allowed))
        {
            self.default_agent = id.clone();
        }
    }

    pub fn allowed_agents(&self) -> Vec<String> {
        self.priority
            .iter()
            .filter(|id| self.agents.get(*id).is_some_and(|rule| rule.allowed))
            .cloned()
            .collect()
    }

    pub fn preferred_available_agent(
        &self,
        cooldowns: &BTreeMap<String, AgentCooldown>,
    ) -> Option<String> {
        self.allowed_agents()
            .into_iter()
            .find(|id| !cooldowns.contains_key(id))
    }

    pub fn effective_model(&self, preset: &str, requested: &str, enforced: bool) -> String {
        let requested = requested.trim();
        if !enforced || !requested.is_empty() {
            return requested.to_owned();
        }
        let agent = canonical_agent(preset).unwrap_or(preset);
        self.agents
            .get(agent)
            .and_then(|rule| rule.model.as_deref())
            .map(str::trim)
            .filter(|model| !model.is_empty())
            .unwrap_or_default()
            .to_owned()
    }

    /// Validate the final argv. `enforced` is true for Bot and Wake launches;
    /// owner-initiated manual maintenance commands remain exempt.
    pub fn validate_command(&self, command: &[String], enforced: bool) -> Result<String> {
        if !enforced {
            return Ok(String::new());
        }
        let Some(program) = command
            .first()
            .map(String::as_str)
            .filter(|s| !s.is_empty())
        else {
            bail!("Worker command is required")
        };
        let agent = canonical_agent(program);
        let Some(agent) = agent else {
            if self.allow_custom_command {
                return Ok("custom".into());
            }
            bail!(
                "custom Worker commands are disabled in this workspace; allowed Agents: {}. Ask owner to enable custom commands in Settings",
                self.allowed_agents().join(", ")
            )
        };
        let rule = self.agents.get(agent);
        if !rule.is_some_and(|rule| rule.allowed) {
            bail!(
                "Agent {agent:?} is not allowed for Workers in this workspace; allowed Agents: {}. Ask owner to enable it in Settings",
                self.allowed_agents().join(", ")
            )
        }
        let configured = rule
            .and_then(|rule| rule.model.as_deref())
            .map(str::trim)
            .filter(|model| !model.is_empty());
        let requested = command
            .windows(2)
            .find(|pair| pair[0] == "--model")
            .map(|pair| pair[1].as_str());
        match (configured, requested) {
            (Some(expected), Some(actual)) if expected == actual => {}
            (Some(expected), Some(actual)) => bail!(
                "Worker Agent {agent:?} only allows model {expected:?}, not {actual:?}"
            ),
            (Some(expected), None) => bail!(
                "Worker Agent {agent:?} requires configured model {expected:?}; spawn through the Agent preset"
            ),
            (None, Some(actual)) => bail!(
                "Worker Agent {agent:?} does not allow model override {actual:?}; leave --model unset"
            ),
            (None, None) => {}
        }
        Ok(agent.into())
    }
}

pub(crate) fn admit_spawn_tx<'a>(
    tx: Transaction<'a>,
    task_id: &str,
    author: &str,
    command: &[String],
    enforced: bool,
    runtime: bool,
) -> Result<Transaction<'a>> {
    if !enforced {
        return Ok(tx);
    }
    let policy = WorkerPolicy::load(&tx)?;
    if let Err(error) = policy.validate_command(command, true) {
        append_denial_tx(
            &tx,
            task_id,
            author,
            runtime,
            command,
            &format!("{error:#}"),
        )?;
        tx.commit()?;
        return Err(error);
    }
    Ok(tx)
}

fn append_denial_tx(
    tx: &Transaction<'_>,
    task_id: &str,
    author: &str,
    runtime: bool,
    command: &[String],
    reason: &str,
) -> Result<()> {
    let requested = command
        .first()
        .and_then(|program| std::path::Path::new(program).file_name())
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let content = json!({
        "type": "worker_policy_denied",
        "requested": requested,
        "reason": reason,
    });
    append_tx(
        tx,
        Stream::Task,
        task_id,
        AppendRequest {
            author: if runtime { RUNTIME_AUTHOR } else { author },
            content: &content.to_string(),
            idempotency_key: "",
            allow_runtime_author: runtime,
        },
    )?;
    Ok(())
}

impl Store {
    pub fn worker_policy(&self) -> Result<WorkerPolicy> {
        let conn = self.conn()?;
        WorkerPolicy::load(&conn)
    }

    pub fn save_worker_policy(&self, policy: &mut WorkerPolicy, actor: &str) -> Result<()> {
        let conn = self.conn()?;
        save_worker_policy_tx(&conn, policy, actor)
    }

    pub fn validate_worker_command(&self, command: &[String], enforced: bool) -> Result<String> {
        self.worker_policy()?.validate_command(command, enforced)
    }

    #[cfg(test)]
    pub fn allow_all_worker_commands_for_tests(&self) {
        let mut policy = WorkerPolicy {
            allow_custom_command: true,
            ..WorkerPolicy::default()
        };
        for agent in ["pi", "trae", "claude", "codex"] {
            policy.agents.entry(agent.into()).or_default().allowed = true;
        }
        self.save_worker_policy(&mut policy, "owner").unwrap();
    }
}

pub(super) fn save_worker_policy_tx(
    conn: &Connection,
    policy: &mut WorkerPolicy,
    actor: &str,
) -> Result<()> {
    let mut seen = std::collections::HashSet::new();
    for id in policy.agents.keys().chain(policy.priority.iter()) {
        if canonical_agent(id) != Some(id.as_str()) {
            bail!("invalid Worker Agent ID: {id:?}");
        }
    }
    for id in &policy.priority {
        if !policy.agents.contains_key(id) {
            bail!("priority Agent {id:?} is not configured");
        }
        if !seen.insert(id) {
            bail!("duplicate priority Agent: {id:?}");
        }
    }
    policy.reconcile_priority();
    if policy.allowed_agents().is_empty() {
        bail!("at least one Worker Agent must be enabled");
    }
    for rule in policy.agents.values_mut() {
        rule.model = rule
            .model
            .take()
            .map(|model| model.trim().to_owned())
            .filter(|model| !model.is_empty());
    }
    let value = serde_json::to_string(policy)?;
    conn.execute(
        "INSERT INTO workspace_settings(key,value_json,updated_at,updated_by)
         VALUES('worker_policy',?1,?2,?3)
         ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json,
           updated_at=excluded.updated_at,updated_by=excluded.updated_by",
        params![value, Utc::now().to_rfc3339(), actor],
    )?;
    Ok(())
}

pub fn canonical_agent(program: &str) -> Option<&'static str> {
    let base = std::path::Path::new(program)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(program);
    Some(match base {
        "pi" | "pi-real" => "pi",
        "codex" => "codex",
        "trae" | "traecli" | "trae-cli" | "traex" => "trae",
        "claude" => "claude",
        "agy" => "agy",
        "opencode" => "opencode",
        "gemini" => "gemini",
        "cursor" | "cursor-agent" | "agent" => "cursor",
        "omp" => "omp",
        "amp" => "amp",
        "goose" => "goose",
        "copilot" => "copilot",
        "kimi" => "kimi",
        "kiro" | "kiro-cli" => "kiro",
        "crush" => "crush",
        "grok" => "grok",
        "qoder" | "qodercli" => "qoder",
        "aider" => "aider",
        _ => return None,
    })
}
