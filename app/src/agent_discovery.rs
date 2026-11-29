//! Local coding agent discovery and one-time task-store Role bootstrapping:
//! probes installed CLIs and non-secret config defaults for Antigravity CLI, Claude Code, Codex, and Pi.

use crate::cli_runner::{agent_search_dirs, cli_path, select_agent_binary};
use crate::role_setup;
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use tearoom::tasks;

pub(crate) struct AgentSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub binaries: &'static [&'static str],
}

pub(crate) const AGENTS: &[AgentSpec] = &[
    AgentSpec {
        id: "agy",
        name: "Antigravity CLI",
        binaries: &["agy"],
    },
    AgentSpec {
        id: "codex",
        name: "Codex",
        binaries: &["codex"],
    },
    AgentSpec {
        id: "claude",
        name: "Claude Code",
        binaries: &["claude"],
    },
    AgentSpec {
        id: "pi",
        name: "Pi",
        binaries: &["pi-real", "pi"],
    },
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DetectedAgent {
    pub id: &'static str,
    pub name: &'static str,
    pub binary: Option<PathBuf>,
    pub configured: bool,
    pub detected_model: Option<String>,
}

/// Bootstrap default reusable Roles once for ready local coding agents.
#[tauri::command]
pub async fn bootstrap_agents() -> Result<Value, String> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    tauri::async_runtime::spawn_blocking(move || {
        bootstrap_agents_in(&agent_search_dirs(), home.as_deref(), cli_path)
            .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("agent bootstrap task failed: {e}"))?
}

pub(crate) fn probe_configs() -> Vec<DetectedAgent> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    probe_with(None, home.as_deref(), &|k| std::env::var(k).ok())
}

pub(crate) fn probe_agents_in(dirs: &[PathBuf], home: Option<&Path>) -> Vec<DetectedAgent> {
    probe_with(Some(dirs), home, &|k| std::env::var(k).ok())
}

pub(crate) fn role_option_json(
    name: &str,
    role: &tearoom::collab::Role,
    detected: &[DetectedAgent],
    task_store: Option<&tearoom::store::Store>,
) -> Value {
    let mut entry = json!({ "name": name, "description": role.description });
    if let Some(h) = task_store.and_then(|s| tasks::existing_bot_home(s, name).ok().flatten()) {
        entry["home"] = json!(h);
    }
    for (key, val) in [
        ("agentType", &role.agent_type),
        ("model", &role.model),
        ("instructions", &role.instructions),
    ] {
        if !val.is_empty() {
            entry[key] = json!(val);
        }
    }
    if let Some(info) = detected.iter().find(|item| item.id == role.agent_type) {
        entry["configured"] = json!(info.configured);
        if let Some(model) = &info.detected_model {
            entry["detectedModel"] = json!(model);
        }
    }
    entry
}

pub(crate) fn agent_summary_json(agent: &DetectedAgent) -> Value {
    let mut entry = json!({ "id": agent.id, "name": agent.name, "installed": agent.binary.is_some(), "configured": agent.configured });
    if let Some(model) = &agent.detected_model {
        entry["detectedModel"] = json!(model);
    }
    entry
}

fn bootstrap_agents_in(
    dirs: &[PathBuf],
    home: Option<&Path>,
    cli_resolver: impl FnOnce() -> Result<PathBuf>,
) -> Result<Value> {
    let detected = probe_agents_in(dirs, home);
    let store = tasks::open()?;
    let bootstrapped = store
        .as_ref()
        .map(load_bootstrapped_agents)
        .unwrap_or_default();
    let existing_roles: BTreeMap<String, tearoom::collab::Role> = match store.as_ref() {
        Some(store) => tearoom::collab::Config::load(store.root())?.roles,
        None => BTreeMap::new(),
    };
    let pending: Vec<&DetectedAgent> = detected
        .iter()
        .filter(|a| {
            a.binary.is_some()
                && a.configured
                && !bootstrapped.iter().any(|id| id == a.id)
                && !existing_roles.contains_key(a.id)
                && !existing_roles.values().any(|r| r.agent_type == a.id)
        })
        .collect();
    let mut created = Vec::new();
    if !pending.is_empty() {
        let cli = cli_resolver()?;
        let store = tasks::ensure()?;
        let task_root = store
            .root()
            .parent()
            .context("task Store has no parent")?
            .to_path_buf();
        for agent in pending {
            let desc = format!("General-purpose tasks with {}", agent.name);
            let def = role_setup::RoleDefinition {
                name: agent.id,
                agent: agent.id,
                description: &desc,
                instructions: "",
                model: "",
            };
            role_setup::save_role_json(&task_root, &cli, dirs, &def)?;
            created.push(agent.id.to_owned());
        }
        record_bootstrapped_agents(&store, &created)?;
    }
    let agents = detected.iter().map(agent_summary_json).collect::<Vec<_>>();
    Ok(json!({ "created": created, "agents": agents }))
}

const BOOTSTRAP_STATE: &str = "agent-bootstrap.json";

/// Read the one-time bootstrap ledger from the task Store, not app-global UI state.
fn load_bootstrapped_agents(store: &tearoom::store::Store) -> Vec<String> {
    read_json(&store.root().join(BOOTSTRAP_STATE))
        .and_then(|v| v.get("agents")?.as_array().cloned())
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

fn record_bootstrapped_agents(store: &tearoom::store::Store, ids: &[String]) -> Result<()> {
    let mut agents = load_bootstrapped_agents(store);
    for id in ids {
        if !agents.iter().any(|known| known == id) {
            agents.push(id.clone());
        }
    }
    let data = serde_json::to_vec_pretty(&json!({ "agents": agents }))?;
    fs::write(store.root().join(BOOTSTRAP_STATE), data)
        .context("write task Store agent bootstrap state")
}

fn probe_with(
    dirs: Option<&[PathBuf]>,
    home: Option<&Path>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> Vec<DetectedAgent> {
    AGENTS
        .iter()
        .map(|spec| {
            let binary = dirs.and_then(|d| select_agent_binary(d, spec.id, spec.binaries));
            let (config_ok, detected_model) = match spec.id {
                "agy" => detect_agy(home),
                "claude" => detect_claude(home, env_get),
                "codex" => detect_codex(home, env_get),
                "pi" => detect_pi(home, env_get),
                _ => (false, None),
            };
            DetectedAgent {
                id: spec.id,
                name: spec.name,
                binary: binary.clone(),
                configured: config_ok && (dirs.is_none() || binary.is_some()),
                detected_model,
            }
        })
        .collect()
}

fn detect_agy(home: Option<&Path>) -> (bool, Option<String>) {
    let dir = home.map(|h| h.join(".gemini/antigravity-cli"));
    let ok = dir
        .as_ref()
        .is_some_and(|d| d.join("installation_id").is_file() || d.join("settings.json").is_file());
    let model = dir.and_then(|d| json_str(read_json(&d.join("settings.json")).as_ref(), "model"));
    (ok, model)
}

fn detect_claude(
    home: Option<&Path>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> (bool, Option<String>) {
    let settings = home.and_then(|h| read_json(&h.join(".claude/settings.json")));
    let json_env = settings.as_ref().and_then(|v| v.get("env"));
    let configured = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"]
        .iter()
        .any(|k| env_str(env_get, k).is_some() || json_str(json_env, k).is_some())
        || home.is_some_and(|h| {
            h.join(".claude/.credentials.json").is_file() || h.join(".claude.json").is_file()
        });
    let raw_model = env_str(env_get, "ANTHROPIC_MODEL")
        .or_else(|| json_str(json_env, "ANTHROPIC_MODEL"))
        .or_else(|| json_str(settings.as_ref(), "model"));
    let model = match raw_model.as_deref() {
        Some("sonnet") => json_str(json_env, "ANTHROPIC_DEFAULT_SONNET_MODEL").or(raw_model),
        Some("opus") => json_str(json_env, "ANTHROPIC_DEFAULT_OPUS_MODEL").or(raw_model),
        Some("haiku") => json_str(json_env, "ANTHROPIC_DEFAULT_HAIKU_MODEL").or(raw_model),
        Some(_) => raw_model,
        None => json_str(json_env, "ANTHROPIC_DEFAULT_SONNET_MODEL"),
    };
    (configured, model)
}

fn detect_codex(
    home: Option<&Path>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> (bool, Option<String>) {
    let configured = env_str(env_get, "OPENAI_API_KEY").is_some()
        || home.is_some_and(|h| h.join(".codex/auth.json").is_file());
    let model = home
        .and_then(|h| std::fs::read_to_string(h.join(".codex/config.toml")).ok())
        .and_then(|text| top_level_toml_string(&text, "model"));
    (configured, model)
}

fn detect_pi(
    home: Option<&Path>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> (bool, Option<String>) {
    let configured = env_str(env_get, "ANTHROPIC_API_KEY").is_some()
        || env_str(env_get, "OPENAI_API_KEY").is_some()
        || home.is_some_and(|h| {
            h.join(".pi/agent/models.json").is_file() || h.join(".pi/agent/auth.json").is_file()
        });
    let settings = home.and_then(|h| read_json(&h.join(".pi/agent/settings.json")));
    (configured, json_str(settings.as_ref(), "defaultModel"))
}

fn json_str(value: Option<&Value>, key: &str) -> Option<String> {
    let text = value?.get(key)?.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn env_str(env_get: &dyn Fn(&str) -> Option<String>, key: &str) -> Option<String> {
    let text = env_get(key)?.trim().to_owned();
    (!text.is_empty()).then_some(text)
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn top_level_toml_string(text: &str, key: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .take_while(|l| !l.starts_with('['))
        .filter_map(|l| l.split_once('='))
        .filter(|(l, _)| l.trim() == key)
        .find_map(|(_, rhs)| {
            let rhs = rhs.trim();
            let q = rhs.chars().next().filter(|&c| c == '"' || c == '\'')?;
            let val = rhs[1..].split(q).next()?.trim();
            (!val.is_empty()).then(|| val.to_owned())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli_runner::stub_cli;

    #[test]
    fn probes_claude_codex_and_pi_configs_without_exposing_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(home.join(".gemini/antigravity-cli")).unwrap();
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        std::fs::create_dir_all(home.join(".pi/agent")).unwrap();
        stub_cli(&bin, "agy", "echo '1.5.20'");
        stub_cli(&bin, "claude", "echo '2.1.330 (Claude Code)'");
        stub_cli(&bin, "codex", "exit 0");
        stub_cli(&bin, "pi-real", "exit 0");

        std::fs::write(
            home.join(".gemini/antigravity-cli/settings.json"),
            r#"{"model":"gemini-3.8-flash-low"}"#,
        )
        .unwrap();
        std::fs::write(
            home.join(".claude/settings.json"),
            r#"{"model":"sonnet","env":{"ANTHROPIC_AUTH_TOKEN":"super-secret","ANTHROPIC_DEFAULT_SONNET_MODEL":"codex/gpt-6.2-sol"}}"#,
        )
        .unwrap();
        std::fs::write(home.join(".codex/auth.json"), "{}").unwrap();
        std::fs::write(
            home.join(".codex/config.toml"),
            "personality = \"pragmatic\"\nmodel = \"gpt-6.2-sol\"\n[plugins.foo]\nenabled = true\n",
        )
        .unwrap();
        std::fs::write(
            home.join(".pi/agent/settings.json"),
            r#"{"defaultModel":"GLM-5.3-Flash"}"#,
        )
        .unwrap();
        std::fs::write(home.join(".pi/agent/models.json"), "{}").unwrap();

        let agents = probe_with(Some(&[bin]), Some(&home), &|_| None);
        let agy = agents.iter().find(|a| a.id == "agy").unwrap();
        assert!(agy.configured);
        assert_eq!(agy.detected_model.as_deref(), Some("gemini-3.8-flash-low"));

        let codex = agents.iter().find(|a| a.id == "codex").unwrap();
        assert!(codex.configured);
        assert_eq!(codex.detected_model.as_deref(), Some("gpt-6.2-sol"));

        let claude = agents.iter().find(|a| a.id == "claude").unwrap();
        assert!(claude.configured);
        assert_eq!(claude.detected_model.as_deref(), Some("codex/gpt-6.2-sol"));
        let summary = agent_summary_json(claude).to_string();
        assert!(!summary.contains("super-secret"), "{summary}");

        let pi = agents.iter().find(|a| a.id == "pi").unwrap();
        assert!(pi.configured);
        assert_eq!(pi.detected_model.as_deref(), Some("GLM-5.3-Flash"));
    }

    #[test]
    fn bootstrap_creates_ready_roles_once_and_does_not_resurrect_deleted_ones() {
        let _guard = crate::TASK_HOME_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let task_home = dir.path().join("tasks");
        let fresh_task_home = dir.path().join("fresh-tasks");
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        std::fs::write(home.join(".codex/auth.json"), "{}").unwrap();
        std::fs::write(home.join(".codex/config.toml"), "model = \"gpt-6.2-sol\"\n").unwrap();
        stub_cli(&bin, "codex", "exit 0");
        // Pi exists as binary without models/auth -> unconfigured, so not auto-bootstrapped.
        stub_cli(&bin, "pi", "exit 0");
        let cli = stub_cli(
            &bin,
            "tearoom",
            "printf '%s\\n' \"$*\" >> \"$TEAROOM_TASK_HOME/calls.txt\"\necho '{\"name\":\"codex\",\"role\":{}}'",
        );

        std::env::set_var("TEAROOM_TASK_HOME", &task_home);
        let dirs = vec![bin];
        let first = bootstrap_agents_in(&dirs, Some(&home), || Ok(cli.clone())).unwrap();
        assert_eq!(first["created"], json!(["codex"]));
        let store = tasks::open().unwrap().unwrap();
        assert_eq!(load_bootstrapped_agents(&store), vec!["codex".to_owned()]);

        // The task-local ledger prevents a deleted auto-created Role from returning.
        tearoom::collab::Config::update(store.root(), |config| {
            config.roles.clear();
            Ok(())
        })
        .unwrap();
        let second = bootstrap_agents_in(&dirs, Some(&home), || Ok(cli.clone())).unwrap();
        assert_eq!(second["created"], json!([]));

        // A new task Store gets its own first-run bootstrap even with the same
        // app config path; the old global gate incorrectly blocked this case.
        std::env::set_var("TEAROOM_TASK_HOME", &fresh_task_home);
        let third = bootstrap_agents_in(&dirs, Some(&home), || Ok(cli.clone())).unwrap();
        assert_eq!(third["created"], json!(["codex"]));
        std::env::remove_var("TEAROOM_TASK_HOME");
    }
}
