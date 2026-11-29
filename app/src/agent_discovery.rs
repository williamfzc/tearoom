//! Local coding agent discovery and one-time task-store Role bootstrapping:
//! probes installed CLIs and non-secret config defaults for Claude Code, Codex, and Pi.

use crate::cli_runner::{agent_search_dirs, cli_path, select_agent_binary};
use crate::commands::AppState;
use crate::{role_setup, workspace};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::State;
use tearoom::tasks;

pub(crate) struct AgentSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub binaries: &'static [&'static str],
}

pub(crate) const AGENTS: &[AgentSpec] = &[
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
pub async fn bootstrap_agents(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    let config_path = state.config_path().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        bootstrap_agents_in(
            &config_path,
            &agent_search_dirs(),
            home_dir().as_deref(),
            cli_path,
        )
        .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("agent bootstrap task failed: {e}"))?
}

pub(crate) fn probe_configs() -> Vec<DetectedAgent> {
    probe_with(None, home_dir().as_deref(), &|k| std::env::var(k).ok())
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
    if let Some(home) =
        task_store.and_then(|store| tasks::existing_bot_home(store, name).ok().flatten())
    {
        entry["home"] = json!(home);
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
    config_path: &Path,
    dirs: &[PathBuf],
    home: Option<&Path>,
    cli_resolver: impl FnOnce() -> Result<PathBuf>,
) -> Result<Value> {
    let detected = probe_agents_in(dirs, home);
    let bootstrapped = workspace::load_bootstrapped_agents(config_path);
    let existing_roles: BTreeMap<String, tearoom::collab::Role> = match tasks::open()? {
        Some(store) => tearoom::collab::Config::load(store.root())?.roles,
        None => BTreeMap::new(),
    };
    let pending: Vec<&DetectedAgent> = detected
        .iter()
        .filter(|a| a.binary.is_some() && a.configured && !bootstrapped.iter().any(|id| id == a.id))
        .filter(|a| {
            !existing_roles.contains_key(a.id)
                && !existing_roles.values().any(|r| r.agent_type == a.id)
        })
        .collect();
    let mut created = Vec::new();
    if !pending.is_empty() {
        let cli = cli_resolver()?;
        let task_root = tasks::ensure()?
            .root()
            .parent()
            .context("task Store has no parent")?
            .to_path_buf();
        for agent in pending {
            role_setup::save_role_json(
                &task_root,
                &cli,
                dirs,
                &role_setup::RoleDefinition {
                    name: agent.id,
                    agent: agent.id,
                    description: &format!("General-purpose tasks with {}", agent.name),
                    instructions: "",
                    model: "",
                },
            )?;
            created.push(agent.id.to_owned());
        }
        workspace::record_bootstrapped_agents(config_path, &created)?;
    }
    Ok(
        json!({ "created": created, "agents": detected.iter().map(agent_summary_json).collect::<Vec<_>>() }),
    )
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

fn detect_claude(
    home: Option<&Path>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> (bool, Option<String>) {
    let settings = home.and_then(|h| read_json(&h.join(".claude/settings.json")));
    let json_env = settings.as_ref().and_then(|v| v.get("env"));
    let configured = env_nonempty(env_get, "ANTHROPIC_API_KEY")
        || env_nonempty(env_get, "ANTHROPIC_AUTH_TOKEN")
        || json_str(json_env, "ANTHROPIC_AUTH_TOKEN").is_some()
        || json_str(json_env, "ANTHROPIC_API_KEY").is_some()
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
    let configured = env_nonempty(env_get, "OPENAI_API_KEY")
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
    let configured = env_nonempty(env_get, "ANTHROPIC_API_KEY")
        || env_nonempty(env_get, "OPENAI_API_KEY")
        || home.is_some_and(|h| {
            h.join(".pi/agent/models.json").is_file() || h.join(".pi/agent/auth.json").is_file()
        });
    let settings = home.and_then(|h| read_json(&h.join(".pi/agent/settings.json")));
    (configured, json_str(settings.as_ref(), "defaultModel"))
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

fn json_str(value: Option<&Value>, key: &str) -> Option<String> {
    let text = value?.get(key)?.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn env_str(env_get: &dyn Fn(&str) -> Option<String>, key: &str) -> Option<String> {
    let text = env_get(key)?.trim().to_owned();
    (!text.is_empty()).then_some(text)
}

fn env_nonempty(env_get: &dyn Fn(&str) -> Option<String>, key: &str) -> bool {
    env_str(env_get, key).is_some()
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn top_level_toml_string(text: &str, key: &str) -> Option<String> {
    for line in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        if line.starts_with('[') {
            break;
        }
        let Some((lhs, rhs)) = line.split_once('=').filter(|(l, _)| l.trim() == key) else {
            continue;
        };
        let _ = lhs;
        let rhs = rhs.trim();
        let quote = rhs.chars().next().filter(|&c| c == '"' || c == '\'')?;
        let val = rhs[1..].split(quote).next()?.trim();
        if !val.is_empty() {
            return Some(val.to_owned());
        }
    }
    None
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
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        std::fs::create_dir_all(home.join(".pi/agent")).unwrap();
        stub_cli(&bin, "claude", "echo '2.1.330 (Claude Code)'");
        stub_cli(&bin, "codex", "exit 0");
        stub_cli(&bin, "pi-real", "exit 0");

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
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let task_home = dir.path().join("tasks");
        let config_path = dir.path().join("workspace.json");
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
        let first =
            bootstrap_agents_in(&config_path, &dirs, Some(&home), || Ok(cli.clone())).unwrap();
        assert_eq!(first["created"], json!(["codex"]));
        assert_eq!(
            crate::workspace::load_bootstrapped_agents(&config_path),
            vec!["codex".to_owned()]
        );

        // Second run skips codex (already bootstrapped) even if role were deleted.
        let second =
            bootstrap_agents_in(&config_path, &dirs, Some(&home), || Ok(cli.clone())).unwrap();
        assert_eq!(second["created"], json!([]));
        std::env::remove_var("TEAROOM_TASK_HOME");
    }
}
