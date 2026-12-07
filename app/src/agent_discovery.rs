//! Local Agent CLI, model, and `herdr-core` template discovery for Bot setup.
use crate::agent_models::{detect_agent, push_unique};
use crate::cli_runner::{agent_search_dirs, cli_json, select_agent_binary};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

struct AgentSpec {
    id: &'static str,
    name: &'static str,
    binaries: &'static [&'static str],
    readiness: &'static str,
}

const fn spec(
    id: &'static str,
    name: &'static str,
    binaries: &'static [&'static str],
    readiness: &'static str,
) -> AgentSpec {
    AgentSpec {
        id,
        name,
        binaries,
        readiness,
    }
}

const AGENTS: &[AgentSpec] = &[
    spec("agy", "Antigravity CLI", &["agy"], "osc7501"),
    spec("codex", "Codex", &["codex"], "osc7501"),
    spec("claude", "Claude Code", &["claude"], "osc7501"),
    spec("pi", "Pi", &["pi-real", "pi"], "plugin"),
    spec("opencode", "OpenCode", &["opencode"], "plugin"),
    spec("gemini", "Gemini CLI", &["gemini"], "osc7501"),
    spec(
        "cursor",
        "Cursor Agent",
        &["cursor-agent", "agent"],
        "quiet_opt_in",
    ),
    spec(
        "trae",
        "Trae CLI",
        &["traecli", "trae-cli", "traex", "trae"],
        "osc7501",
    ),
    spec("omp", "Oh My Pi", &["omp"], "osc7501"),
    spec("amp", "Amp", &["amp"], "quiet_opt_in"),
    spec("goose", "Goose", &["goose"], "quiet_opt_in"),
    spec(
        "copilot",
        "GitHub Copilot CLI",
        &["copilot"],
        "quiet_opt_in",
    ),
    spec("kimi", "Kimi CLI", &["kimi"], "quiet_opt_in"),
    spec("kiro", "Kiro CLI", &["kiro-cli", "kiro"], "quiet_opt_in"),
    spec("crush", "Crush", &["crush"], "quiet_opt_in"),
    spec("grok", "Grok CLI", &["grok"], "quiet_opt_in"),
    spec("qoder", "Qoder CLI", &["qoder", "qodercli"], "quiet_opt_in"),
    spec("aider", "Aider", &["aider"], "quiet_opt_in"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DetectedAgent {
    pub id: &'static str,
    pub name: &'static str,
    pub readiness: &'static str,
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
        let templates = tearoom::collab::hc_templates::list_templates();
        let mut agents: Vec<Value> = probe_agents_in(&agent_search_dirs(), home.as_deref())
            .into_iter()
            .map(|a| {
                let matched_tpl = templates.iter().find(|t| {
                    t.name == a.id
                        || a.base_command
                            .first()
                            .and_then(|c| Path::new(c).file_name())
                            .and_then(|n| n.to_str())
                            == Some(t.name.as_str())
                });
                let readiness = match matched_tpl {
                    Some(t) if t.ready_quiet => "hc_quiet",
                    Some(_) => "hc_osc7501",
                    None => a.readiness,
                };
                json!({
                    "id": a.id,
                    "name": a.name,
                    "kind": "cli",
                    "readiness": readiness,
                    "hasTemplate": matched_tpl.is_some(),
                    "installed": a.binary.is_some(),
                    "configured": a.configured,
                    "detectedModel": a.detected_model,
                    "models": a.models,
                    "baseCommand": a.base_command,
                    "command": a.command,
                })
            })
            .collect();
        for tpl in templates {
            let label = if tpl.ready_quiet {
                "hc template · quiet"
            } else {
                "hc template"
            };
            agents.push(json!({
                "id": format!("template:{}", tpl.name),
                "name": format!("{} ({label})", tpl.name),
                "kind": "template",
                "readiness": if tpl.ready_quiet { "hc_quiet" } else { "hc_osc7501" },
                "description": tpl.description,
                "templateName": tpl.name,
                "hasTemplate": true,
                "installed": true,
                "configured": true,
                "detectedModel": Value::Null,
                "models": [],
                "baseCommand": [&tpl.name],
                "command": [&tpl.name],
            }));
        }
        Ok(json!({ "agents": agents }))
    })
    .await
    .map_err(|e| format!("agent discovery failed: {e}"))?
}

#[tauri::command]
pub async fn agent_probe(command: Vec<String>, timeout_secs: Option<u64>) -> Result<Value, String> {
    if command.first().is_none_or(|s| s.trim().is_empty()) {
        return Err("command is required".into());
    }
    let mut args = vec![
        "agent".into(),
        "probe".into(),
        "--command".into(),
        command[0].clone(),
    ];
    for arg in command.into_iter().skip(1) {
        args.extend(["--arg".into(), arg]);
    }
    args.extend([
        "--timeout-secs".into(),
        timeout_secs.unwrap_or(4).clamp(1, 20).to_string(),
    ]);
    cli_json(args).await
}

#[tauri::command]
pub async fn hc_template_save(
    name: String,
    command: String,
    description: Option<String>,
    ready_quiet: bool,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = tearoom::collab::hc_templates::save_template(
            &name,
            &command,
            description.as_deref().unwrap_or(""),
            ready_quiet,
        )
        .map_err(|e| format!("{e:#}"))?;
        Ok(json!({ "name": name, "path": path, "readyQuiet": ready_quiet }))
    })
    .await
    .map_err(|e| format!("template save failed: {e}"))?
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
            let (config_ok, detected_model, mut models) = detect_agent(spec.id, home, env_get);
            if let Some(ref m) = detected_model {
                push_unique(&mut models, m);
                if let Some(pos) = models.iter().position(|x| x == m) {
                    let item = models.remove(pos);
                    models.insert(0, item);
                }
            }
            let base_command = base_command_for(spec.id, spec.binaries, binary.as_deref());
            let mut command = base_command.clone();
            if let Some(m) = detected_model.as_deref().filter(|s| !s.is_empty()) {
                command.extend(["--model".to_owned(), m.to_owned()]);
            }
            DetectedAgent {
                id: spec.id,
                name: spec.name,
                readiness: spec.readiness,
                configured: config_ok || detected_model.is_some(),
                binary,
                detected_model,
                models,
                base_command,
                command,
            }
        })
        .collect()
}

fn base_command_for(id: &str, binaries: &[&str], binary: Option<&Path>) -> Vec<String> {
    let exe = binary
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| binaries.first().copied().unwrap_or(id).to_owned());
    match id {
        "codex" => [
            "",
            "--no-daemon",
            "--dangerously-bypass-approvals-and-sandbox",
            "-c",
            "shell_environment_policy.inherit=all",
        ]
        .iter()
        .enumerate()
        .map(|(i, s)| if i == 0 { exe.clone() } else { (*s).into() })
        .collect(),
        "trae" => vec![exe, "--permission-mode".into(), "bypass_permissions".into()],
        "claude" | "agy" => vec![exe, "--dangerously-skip-permissions".into()],
        _ => vec![exe],
    }
}
