//! In-app reusable Role setup: discover installed Agent CLIs and save a
//! project Role through the CLI without duplicating launch rules in the UI.

use crate::commands::{child_path, cli_path, executable, search_dirs, AppState};
use crate::{dashboard, workspace};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use tauri::State;

struct AgentSpec {
    id: &'static str,
    name: &'static str,
    binaries: &'static [&'static str],
}

const AGENTS: &[AgentSpec] = &[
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

/// Supported Agent tools installed on this machine, ready for role setup.
#[tauri::command]
pub async fn available_agents() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| Ok(available_agents_in(&agent_search_dirs())))
        .await
        .map_err(|e| format!("agent discovery task failed: {e}"))?
}

/// Create one reusable Role in a project folder through the CLI and return
/// the updated role list for the desktop Bots view.
#[tauri::command]
pub async fn save_project_role(
    state: State<'_, Arc<AppState>>,
    root: String,
    name: String,
    agent: String,
    instructions: String,
) -> Result<Value, String> {
    let cli = cli_path().map_err(|e| e.to_string())?;
    let config_path = state.config_path().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        let mut result = save_role_json(
            Path::new(&root),
            &cli,
            &agent_search_dirs(),
            &name,
            &agent,
            &instructions,
        )
        .map_err(|e| format!("{e:#}"))?;
        if let Some(actual_root) = result["root"].as_str() {
            if let Err(error) = workspace::add_known(&config_path, Path::new(actual_root)) {
                append_warning(
                    &mut result,
                    format!("Role saved, but workspace history was not saved: {error:#}"),
                );
            }
        }
        Ok(result)
    })
    .await
    .map_err(|e| format!("role setup task failed: {e}"))?
}

fn available_agents_in(dirs: &[PathBuf]) -> Value {
    let found: Vec<Value> = AGENTS
        .iter()
        .filter(|spec| find_binary(dirs, spec.binaries).is_some())
        .map(|spec| json!({ "id": spec.id, "name": spec.name }))
        .collect();
    Value::Array(found)
}

fn agent_search_dirs() -> Vec<PathBuf> {
    let dirs = search_dirs();
    #[cfg(target_os = "macos")]
    let dirs = {
        let mut dirs = dirs;
        // The bundled Codex can report lifecycle status even when an older
        // shell installation shadows it or Finder starts with a minimal PATH.
        let codex = "ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS";
        dirs.insert(0, Path::new("/Applications").join(codex));
        if let Some(home) = std::env::var_os("HOME") {
            dirs.insert(0, PathBuf::from(home).join("Applications").join(codex));
        }
        dirs
    };
    dirs
}

fn save_role_json(
    root: &Path,
    cli: &Path,
    dirs: &[PathBuf],
    name: &str,
    agent: &str,
    instructions: &str,
) -> Result<Value> {
    let name = name.trim();
    if name.is_empty() {
        bail!("role name is required");
    }
    let spec = AGENTS
        .iter()
        .find(|spec| spec.id == agent.trim())
        .ok_or_else(|| anyhow!("unsupported agent tool {:?}", agent.trim()))?;
    let binary = find_binary(dirs, spec.binaries)
        .ok_or_else(|| anyhow!("{} is not installed on this machine", spec.name))?;
    let root = workspace::ensure_workspace(root)?;
    let mut args = Vec::new();
    match spec.id {
        "codex" => args.push("--no-daemon".to_owned()),
        "pi" => {
            let ext = ensure_pi_extension(&root, cli)?;
            args.push("--extension".to_owned());
            args.push(ext.display().to_string());
        }
        _ => {}
    }
    let instructions = instructions.trim();
    let description = role_description(instructions);
    let mut command = Command::new(cli);
    command
        .current_dir(&root)
        .env("PATH", child_path())
        .args(["role", "init"])
        .arg(format!("--name={name}"))
        .arg(format!("--agent-type={}", spec.id))
        .arg(format!("--command={}", binary.display()));
    for arg in &args {
        command.arg(format!("--arg={arg}"));
    }
    if !description.is_empty() {
        command.arg(format!("--description={description}"));
    }
    if !instructions.is_empty() {
        command.arg(format!("--instructions={instructions}"));
    }
    let output = command.output().context("cannot run the tearoom CLI")?;
    if !output.status.success() {
        bail!("{}", cli_error(&output));
    }
    let ws = dashboard::workspace_json(&root)?;
    Ok(json!({
        "root": root.display().to_string(),
        "name": ws["name"],
        "role": { "name": name, "description": description },
        "roleOptions": ws["roleOptions"],
        "warning": Value::Null,
    }))
}

fn find_binary(dirs: &[PathBuf], names: &[&str]) -> Option<PathBuf> {
    for name in names {
        for dir in dirs {
            let candidate = dir.join(name);
            if executable(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn ensure_pi_extension(root: &Path, cli: &Path) -> Result<PathBuf> {
    let path = root.join(".tearoom").join("pi-hc-status.ts");
    if path.is_file() {
        return Ok(path);
    }
    let output = Command::new(cli)
        .current_dir(root)
        .env("PATH", child_path())
        .args(["skill", "--pi-extension"])
        .output()
        .context("cannot extract the Pi status extension")?;
    if !output.status.success() {
        bail!("{}", cli_error(&output));
    }
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(mut file) => file.write_all(&output.stdout)?,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    Ok(path)
}

fn role_description(instructions: &str) -> String {
    let line = instructions
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    line.chars().take(120).collect()
}

fn append_warning(result: &mut Value, warning: String) {
    let warning = warning.trim();
    if warning.is_empty() {
        return;
    }
    let existing = result["warning"].as_str().unwrap_or("");
    result["warning"] = if existing.is_empty() {
        Value::String(warning.into())
    } else {
        Value::String(format!("{existing}; {warning}"))
    };
}

fn cli_error(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("the tearoom CLI refused the Role")
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn stub_bin(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn available_agents_lists_only_installed_tools() {
        let bin_dir = tempfile::tempdir().unwrap();
        stub_bin(bin_dir.path(), "codex", "exit 0");
        let found = available_agents_in(&[bin_dir.path().to_path_buf()]);
        assert_eq!(found, json!([{ "id": "codex", "name": "Codex" }]));
    }

    #[test]
    fn save_role_initializes_workspace_and_passes_codex_no_daemon() {
        let work = tempfile::tempdir().unwrap();
        let bin_dir = tempfile::tempdir().unwrap();
        stub_bin(bin_dir.path(), "codex", "exit 0");
        let cli = stub_bin(
            bin_dir.path(),
            "tearoom",
            "printf '%s\\n' \"$*\" > args.txt\necho '{\"name\":\"builder\",\"role\":{}}'",
        );
        let value = save_role_json(
            work.path(),
            &cli,
            &[bin_dir.path().to_path_buf()],
            "builder",
            "codex",
            "Implement the agreed change.\nRecord test evidence.",
        )
        .unwrap();
        assert_eq!(value["role"]["name"], "builder");
        assert_eq!(value["role"]["description"], "Implement the agreed change.");
        assert!(work.path().join(".tearoom/store.json").is_file());
        let args = std::fs::read_to_string(work.path().join("args.txt")).unwrap();
        assert!(args.contains("--name=builder"), "{args}");
        assert!(args.contains("--agent-type=codex"), "{args}");
        assert!(args.contains("--arg=--no-daemon"), "{args}");
        assert!(
            args.contains("--description=Implement the agreed change."),
            "{args}"
        );
    }

    #[test]
    fn save_role_prepares_pi_extension_without_overwriting_existing_file() {
        let work = tempfile::tempdir().unwrap();
        let bin_dir = tempfile::tempdir().unwrap();
        stub_bin(bin_dir.path(), "pi-real", "exit 0");
        let cli = stub_bin(
            bin_dir.path(),
            "tearoom",
            "if [ \"$1\" = \"skill\" ]; then echo '// bundled'; exit 0; fi\nprintf '%s\\n' \"$*\" > args.txt\necho '{\"name\":\"reviewer\",\"role\":{}}'",
        );
        save_role_json(
            work.path(),
            &cli,
            &[bin_dir.path().to_path_buf()],
            "reviewer",
            "pi",
            "Check evidence",
        )
        .unwrap();
        let ext = work.path().join(".tearoom/pi-hc-status.ts");
        assert_eq!(std::fs::read_to_string(&ext).unwrap().trim(), "// bundled");
        let args = std::fs::read_to_string(work.path().join("args.txt")).unwrap();
        assert!(args.contains("--arg=--extension"), "{args}");
        assert!(args.contains("pi-hc-status.ts"), "{args}");

        std::fs::write(&ext, "// custom").unwrap();
        save_role_json(
            work.path(),
            &cli,
            &[bin_dir.path().to_path_buf()],
            "auditor",
            "pi",
            "",
        )
        .unwrap();
        assert_eq!(std::fs::read_to_string(&ext).unwrap(), "// custom");
    }

    #[test]
    fn save_role_refuses_missing_tool_without_substitution() {
        let work = tempfile::tempdir().unwrap();
        let bin_dir = tempfile::tempdir().unwrap();
        let error = save_role_json(
            work.path(),
            Path::new("/does/not/run"),
            &[bin_dir.path().to_path_buf()],
            "builder",
            "claude",
            "",
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("not installed"));
    }
}
