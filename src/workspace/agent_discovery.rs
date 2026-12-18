//! Local Agent CLI and `herdr-core` template discovery for Bot setup.
use super::cli_runner::{agent_search_dirs, cli_json, select_agent_binary};
use serde_json::{json, Value};
use std::path::Path;

type AgentSpec = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static str,
);

const AGENTS: &[AgentSpec] = &[
    ("agy", "Antigravity CLI", &["agy"], "osc7501"),
    ("codex", "Codex", &["codex"], "osc7501"),
    ("claude", "Claude Code", &["claude"], "osc7501"),
    ("pi", "Pi", &["pi-real", "pi"], "plugin"),
    ("opencode", "OpenCode", &["opencode"], "plugin"),
    ("gemini", "Gemini CLI", &["gemini"], "osc7501"),
    (
        "cursor",
        "Cursor Agent",
        &["cursor-agent", "agent"],
        "quiet_opt_in",
    ),
    (
        "trae",
        "Trae CLI",
        &["traecli", "trae-cli", "traex", "trae"],
        "osc7501",
    ),
    ("dsh", "DeepSeek CLI", &["dsh"], "osc7501"),
    ("omp", "Oh My Pi", &["omp"], "osc7501"),
    ("amp", "Amp", &["amp"], "quiet_opt_in"),
    ("goose", "Goose", &["goose"], "quiet_opt_in"),
    (
        "copilot",
        "GitHub Copilot CLI",
        &["copilot"],
        "quiet_opt_in",
    ),
    ("kimi", "Kimi CLI", &["kimi"], "quiet_opt_in"),
    ("kiro", "Kiro CLI", &["kiro-cli", "kiro"], "quiet_opt_in"),
    ("crush", "Crush", &["crush"], "quiet_opt_in"),
    ("grok", "Grok CLI", &["grok"], "quiet_opt_in"),
    ("qoder", "Qoder CLI", &["qoder", "qodercli"], "quiet_opt_in"),
    ("aider", "Aider", &["aider"], "quiet_opt_in"),
];

pub async fn available_agents() -> Result<Value, String> {
    tokio::task::spawn_blocking(|| {
        let templates = crate::collab::hc_templates::list_templates();
        let dirs = agent_search_dirs();
        let mut agents: Vec<Value> = AGENTS
            .iter()
            .map(|&(id, name, binaries, default_readiness)| {
                let binary = select_agent_binary(&dirs, id, binaries);
                let installed = binary.is_some();
                let base_command = base_command_for(id, binaries, binary.as_deref());
                let matched_tpl = templates.iter().find(|t| {
                    t.name == id
                        || base_command
                            .first()
                            .and_then(|c| Path::new(c).file_name())
                            .and_then(|n| n.to_str())
                            == Some(t.name.as_str())
                });
                let readiness = match matched_tpl {
                    Some(t) if t.ready_quiet => "hc_quiet",
                    Some(_) => "hc_osc7501",
                    None => default_readiness,
                };
                json!({
                    "id": id,
                    "name": name,
                    "kind": "cli",
                    "readiness": readiness,
                    "hasTemplate": matched_tpl.is_some(),
                    "installed": installed,
                    "configured": installed,
                    "baseCommand": base_command,
                    "command": base_command,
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
                "baseCommand": [&tpl.name],
                "command": [&tpl.name],
            }));
        }
        Ok(json!({ "agents": agents }))
    })
    .await
    .map_err(|e| format!("agent discovery failed: {e}"))?
}

pub async fn agent_probe(
    command: Vec<String>,
    timeout_secs: Option<u64>,
    cwd: Option<String>,
) -> Result<Value, String> {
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
    let probe_cwd = cwd.filter(|dir| !dir.trim().is_empty()).or_else(|| {
        crate::store::Store::workspace_root()
            .ok()
            .filter(|p| p.is_dir())
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(std::path::PathBuf::from)
                    .filter(|p| p.is_dir())
            })
            .map(|p| p.display().to_string())
    });
    if let Some(dir) = probe_cwd {
        args.extend(["--cwd".into(), dir]);
    }
    args.extend([
        "--timeout-secs".into(),
        timeout_secs.unwrap_or(6).clamp(1, 20).to_string(),
    ]);
    cli_json(args).await
}

pub async fn hc_template_save(
    name: String,
    command: String,
    description: Option<String>,
    ready_quiet: bool,
) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        let path = crate::collab::hc_templates::save_template(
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

fn base_command_for(id: &str, binaries: &[&str], binary: Option<&Path>) -> Vec<String> {
    let exe = binary
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| binaries.first().copied().unwrap_or(id).to_owned());
    match id {
        "codex" => vec![
            exe,
            "--no-daemon".into(),
            "--dangerously-bypass-approvals-and-sandbox".into(),
            "-c".into(),
            "shell_environment_policy.inherit=all".into(),
        ],
        "trae" => vec![exe, "--permission-mode".into(), "bypass_permissions".into()],
        "dsh" => vec![exe, "tui".into()],
        "claude" | "agy" => vec![exe, "--dangerously-skip-permissions".into()],
        _ => vec![exe],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dsh_base_command_defaults_to_interactive_tui() {
        assert_eq!(base_command_for("dsh", &["dsh"], None), vec!["dsh", "tui"]);
    }
}
