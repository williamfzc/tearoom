//! Local Agent CLI and model discovery for prefilling Bot presets and pickers.
use crate::cli_runner::{agent_search_dirs, select_agent_binary};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

struct AgentSpec {
    id: &'static str,
    name: &'static str,
    binaries: &'static [&'static str],
}

const AGENTS: &[AgentSpec] = &[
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
    pub models: Vec<String>,
    pub base_command: Vec<String>,
    pub command: Vec<String>,
}

#[tauri::command]
pub async fn available_agents() -> Result<Value, String> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    tauri::async_runtime::spawn_blocking(move || {
        let agents: Vec<Value> = probe_agents_in(&agent_search_dirs(), home.as_deref())
            .into_iter()
            .map(|a| {
                json!({
                    "id": a.id,
                    "name": a.name,
                    "installed": a.binary.is_some(),
                    "configured": a.configured,
                    "detectedModel": a.detected_model,
                    "models": a.models,
                    "baseCommand": a.base_command,
                    "command": a.command,
                })
            })
            .collect();
        Ok(json!({ "agents": agents }))
    })
    .await
    .map_err(|e| format!("agent discovery failed: {e}"))?
}

pub(crate) fn probe_agents_in(dirs: &[PathBuf], home: Option<&Path>) -> Vec<DetectedAgent> {
    probe_with(Some(dirs), home, &|k| std::env::var(k).ok())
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
            let (config_ok, detected_model, mut models) = match spec.id {
                "agy" => detect_agy(home),
                "claude" => detect_claude(home, env_get),
                "codex" => detect_codex(home, env_get),
                "pi" => detect_pi(home, env_get),
                _ => (false, None, Vec::new()),
            };
            if let Some(ref m) = detected_model {
                push_unique(&mut models, m);
                if let Some(pos) = models.iter().position(|x| x == m) {
                    let item = models.remove(pos);
                    models.insert(0, item);
                }
            }
            let base_command = base_command_for(spec.id, binary.as_deref());
            let mut command = base_command.clone();
            if let Some(m) = detected_model.as_deref().filter(|s| !s.is_empty()) {
                command.extend(["--model".to_owned(), m.to_owned()]);
            }
            DetectedAgent {
                id: spec.id,
                name: spec.name,
                binary: binary.clone(),
                configured: config_ok && (dirs.is_none() || binary.is_some()),
                detected_model,
                models,
                base_command,
                command,
            }
        })
        .collect()
}

fn base_command_for(id: &str, binary: Option<&Path>) -> Vec<String> {
    let prog = binary
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| id.to_owned());
    let mut cmd = vec![prog];
    match id {
        "codex" => cmd.extend([
            "--no-daemon".into(),
            "--dangerously-bypass-approvals-and-sandbox".into(),
        ]),
        "claude" | "agy" => cmd.push("--dangerously-skip-permissions".into()),
        _ => {}
    }
    cmd
}

fn detect_agy(home: Option<&Path>) -> (bool, Option<String>, Vec<String>) {
    let dir = home.map(|h| h.join(".gemini/antigravity-cli"));
    let ok = dir
        .as_ref()
        .is_some_and(|d| d.join("installation_id").is_file() || d.join("settings.json").is_file());
    let model = dir.and_then(|d| json_str(read_json(&d.join("settings.json")).as_ref(), "model"));
    let models = model.iter().cloned().collect();
    (ok, model, models)
}

fn detect_claude(
    home: Option<&Path>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> (bool, Option<String>, Vec<String>) {
    let settings = home.and_then(|h| read_json(&h.join(".claude/settings.json")));
    let json_env = settings.as_ref().and_then(|v| v.get("env"));
    let configured = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"]
        .iter()
        .any(|k| env_str(env_get, k).is_some() || json_str(json_env, k).is_some())
        || home.is_some_and(|h| {
            h.join(".claude/.credentials.json").is_file() || h.join(".claude.json").is_file()
        });
    let raw = env_str(env_get, "ANTHROPIC_MODEL")
        .or_else(|| json_str(json_env, "ANTHROPIC_MODEL"))
        .or_else(|| json_str(settings.as_ref(), "model"));
    let model = match raw.as_deref() {
        Some("sonnet") => json_str(json_env, "ANTHROPIC_DEFAULT_SONNET_MODEL").or(raw),
        Some("opus") => json_str(json_env, "ANTHROPIC_DEFAULT_OPUS_MODEL").or(raw),
        Some("haiku") => json_str(json_env, "ANTHROPIC_DEFAULT_HAIKU_MODEL").or(raw),
        Some(_) => raw,
        None => json_str(json_env, "ANTHROPIC_DEFAULT_SONNET_MODEL"),
    };
    let mut models = Vec::new();
    for key in [
        "ANTHROPIC_MODEL",
        "ANTHROPIC_DEFAULT_SONNET_MODEL",
        "ANTHROPIC_DEFAULT_OPUS_MODEL",
        "ANTHROPIC_DEFAULT_HAIKU_MODEL",
        "ANTHROPIC_SMALL_FAST_MODEL",
    ] {
        if let Some(val) = env_str(env_get, key).or_else(|| json_str(json_env, key)) {
            push_unique(&mut models, &val);
        }
    }
    if let Some(caps) = json_str(json_env, "CLAUDE_CODE_MODEL_CAPABILITIES") {
        for entry in caps.split(';') {
            if let Some(id) = entry.split('=').next() {
                push_unique(&mut models, id);
            }
        }
    }
    if let Some(list) = settings
        .as_ref()
        .and_then(|v| v.get("availableModels"))
        .and_then(|v| v.as_array())
    {
        for item in list.iter().filter_map(|v| v.as_str()) {
            push_unique(&mut models, item);
        }
    }
    if models.is_empty() && model.is_none() {
        for fallback in ["sonnet", "opus", "haiku"] {
            push_unique(&mut models, fallback);
        }
    }
    (configured, model, models)
}

fn detect_codex(
    home: Option<&Path>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> (bool, Option<String>, Vec<String>) {
    let configured = env_str(env_get, "OPENAI_API_KEY").is_some()
        || home.is_some_and(|h| h.join(".codex/auth.json").is_file());
    let model = home
        .and_then(|h| std::fs::read_to_string(h.join(".codex/config.toml")).ok())
        .and_then(|text| top_level_toml_string(&text, "model"));
    let mut models = Vec::new();
    if let Some(cache) = home.and_then(|h| read_json(&h.join(".codex/models_cache.json"))) {
        if let Some(arr) = cache.get("models").and_then(|v| v.as_array()) {
            for item in arr {
                if item.get("visibility").and_then(|v| v.as_str()) == Some("hide") {
                    continue;
                }
                if let Some(slug) =
                    json_str(Some(item), "slug").or_else(|| json_str(Some(item), "id"))
                {
                    push_unique(&mut models, &slug);
                }
            }
        }
    }
    (configured, model, models)
}

fn detect_pi(
    home: Option<&Path>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> (bool, Option<String>, Vec<String>) {
    let configured = env_str(env_get, "ANTHROPIC_API_KEY").is_some()
        || env_str(env_get, "OPENAI_API_KEY").is_some()
        || home.is_some_and(|h| {
            h.join(".pi/agent/models.json").is_file() || h.join(".pi/agent/auth.json").is_file()
        });
    let settings = home.and_then(|h| read_json(&h.join(".pi/agent/settings.json")));
    let model = json_str(settings.as_ref(), "defaultModel");
    let mut models = Vec::new();
    if let Some(cfg) = home.and_then(|h| read_json(&h.join(".pi/agent/models.json"))) {
        if let Some(providers) = cfg.get("providers").and_then(|v| v.as_object()) {
            for prov in providers.values() {
                if let Some(arr) = prov.get("models").and_then(|v| v.as_array()) {
                    for item in arr {
                        let id = item
                            .as_str()
                            .map(str::to_owned)
                            .or_else(|| json_str(Some(item), "id"));
                        if let Some(id) = id {
                            push_unique(&mut models, &id);
                        }
                    }
                }
            }
        }
    }
    (configured, model, models)
}

fn push_unique(out: &mut Vec<String>, raw: &str) {
    let trimmed = raw.trim();
    if !trimmed.is_empty() && !out.iter().any(|x| x == trimmed) {
        out.push(trimmed.to_owned());
    }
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
