//! In-app reusable Role setup: discover installed Agent CLIs and save or
//! update Roles through the CLI for the task list or an explicitly opened project.

use crate::agent_discovery::{agent_summary_json, probe_agents_in, AGENTS};
use crate::cli_runner::{agent_search_dirs, cli_path, last_stderr_line, run, select_agent_binary};
use crate::commands::AppState;
use crate::{dashboard, workspace};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::State;
use tearoom::tasks;

#[tauri::command]
pub async fn available_agents() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        Ok(available_agents_in(&agent_search_dirs(), home.as_deref()))
    })
    .await
    .map_err(|e| format!("agent discovery task failed: {e}"))?
}

pub(crate) struct RoleDefinition<'a> {
    pub name: &'a str,
    pub agent: &'a str,
    pub description: &'a str,
    pub instructions: &'a str,
    pub model: &'a str,
}

/// Create one reusable Role through the CLI and return the updated role list.
#[tauri::command]
pub async fn save_project_role(
    state: State<'_, Arc<AppState>>,
    root: String,
    name: String,
    agent: String,
    description: Option<String>,
    instructions: String,
    model: Option<String>,
) -> Result<Value, String> {
    let cli = cli_path().map_err(|e| e.to_string())?;
    let config_path = state.config_path().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        let definition = RoleDefinition {
            name: &name,
            agent: &agent,
            description: description.as_deref().unwrap_or_default(),
            instructions: &instructions,
            model: model.as_deref().unwrap_or_default(),
        };
        let mut result = save_role_json(Path::new(&root), &cli, &agent_search_dirs(), &definition)
            .map_err(|e| format!("{e:#}"))?;
        if let Some(actual_root) = result["root"]
            .as_str()
            .filter(|root| !task_root(Path::new(root)))
        {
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

#[tauri::command]
pub async fn update_project_role(
    root: String,
    name: String,
    description: Option<String>,
    instructions: String,
    model: Option<String>,
) -> Result<Value, String> {
    let cli = cli_path().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        update_role_json_with_description(
            Path::new(&root),
            &cli,
            &name,
            description.as_deref().unwrap_or_default(),
            &instructions,
            model.as_deref().unwrap_or_default(),
        )
        .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("role update task failed: {e}"))?
}

fn available_agents_in(dirs: &[PathBuf], home: Option<&Path>) -> Value {
    Value::Array(
        probe_agents_in(dirs, home)
            .iter()
            .filter(|agent| agent.binary.is_some())
            .map(agent_summary_json)
            .collect(),
    )
}

pub(crate) fn save_role_json(
    root: &Path,
    cli: &Path,
    dirs: &[PathBuf],
    definition: &RoleDefinition<'_>,
) -> Result<Value> {
    let RoleDefinition {
        name,
        agent,
        description,
        instructions,
        model,
    } = definition;
    let name = name.trim();
    if name.is_empty() {
        bail!("role name is required");
    }
    let spec = AGENTS
        .iter()
        .find(|spec| spec.id == agent.trim())
        .ok_or_else(|| anyhow!("unsupported agent tool {:?}", agent.trim()))?;
    let binary = select_agent_binary(dirs, spec.id, spec.binaries)
        .ok_or_else(|| anyhow!("{} is not installed on this machine", spec.name))?;
    let catalog = task_root(root);
    let root = if catalog {
        tasks::ensure()?
            .root()
            .parent()
            .context("task Store has no parent")?
            .to_path_buf()
    } else {
        workspace::ensure_workspace(root)?
    };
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
    let description = role_description(description);
    let model = model.trim();
    let mut argv: Vec<String> = vec![
        "role".into(),
        "init".into(),
        format!("--name={name}"),
        format!("--agent-type={}", spec.id),
        format!("--command={}", binary.display()),
    ];
    for arg in &args {
        argv.push(format!("--arg={arg}"));
    }
    if !description.is_empty() {
        argv.push(format!("--description={description}"));
    }
    if !instructions.is_empty() {
        argv.push(format!("--instructions={instructions}"));
    }
    if !model.is_empty() {
        argv.push(format!("--model={model}"));
    }
    let output = run(cli, &root, &argv)?;
    if !output.status.success() {
        bail!(
            "{}",
            last_stderr_line(&output.stderr, "the tearoom CLI refused the Role")
        );
    }
    let ws = dashboard::workspace_json(&root)?;
    let mut result = json!({
        "root": root.display().to_string(),
        "name": ws["name"],
        "role": { "name": name, "description": description },
        "roleOptions": ws["roleOptions"],
        "warning": Value::Null,
    });
    if catalog {
        match tearoom::store::Store::open(&root).and_then(|store| tasks::bot_home(&store, name)) {
            Ok(home) => result["role"]["home"] = json!(home),
            Err(error) => append_warning(
                &mut result,
                format!("Role saved, but its home could not be created: {error:#}"),
            ),
        }
    }
    Ok(result)
}

fn update_role_json_with_description(
    root: &Path,
    cli: &Path,
    name: &str,
    description: &str,
    instructions: &str,
    model: &str,
) -> Result<Value> {
    let name = name.trim();
    if name.is_empty() {
        bail!("role name is required");
    }
    let root = if task_root(root) {
        tasks::ensure()?
            .root()
            .parent()
            .context("task Store has no parent")?
            .to_path_buf()
    } else {
        workspace::validate_candidate(root)?
    };
    let instructions = instructions.trim();
    let description = role_description(description);
    let model = model.trim();
    let argv: Vec<String> = vec![
        "role".into(),
        "update".into(),
        format!("--name={name}"),
        format!("--description={description}"),
        format!("--instructions={instructions}"),
        format!("--model={model}"),
    ];
    let output = run(cli, &root, &argv)?;
    if !output.status.success() {
        bail!(
            "{}",
            last_stderr_line(&output.stderr, "the tearoom CLI refused the Role update")
        );
    }
    // The CLI owns the effectiveness contract; pass its notice through so the
    // desktop says what changed instead of a bare "updated".
    let stderr = String::from_utf8_lossy(&output.stderr);
    let notice = stderr.contains("launch settings changed").then_some(
        "Running sessions keep their current settings; new work uses this configuration.",
    );
    let ws = dashboard::workspace_json(&root)?;
    let mut result = json!({
        "root": root.display().to_string(),
        "name": ws["name"],
        "role": { "name": name, "description": description, "instructions": instructions, "model": model },
        "roleOptions": ws["roleOptions"],
        "warning": Value::Null,
    });
    if let Some(notice) = notice {
        result["notice"] = json!(notice);
    }
    Ok(result)
}

fn task_root(path: &Path) -> bool {
    tasks::root()
        .is_ok_and(|root| root == path || root.canonicalize().ok().is_some_and(|root| root == path))
}

fn ensure_pi_extension(root: &Path, cli: &Path) -> Result<PathBuf> {
    let path = root.join(".tearoom").join("pi-hc-status.ts");
    if path.is_file() {
        return Ok(path);
    }
    let output = run(cli, root, &["skill", "--pi-extension"])?;
    if !output.status.success() {
        bail!(
            "{}",
            last_stderr_line(&output.stderr, "the tearoom CLI refused the Role")
        );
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

fn role_description(description: &str) -> String {
    description.trim().to_owned()
}

fn append_warning(result: &mut Value, warning: String) {
    let existing = result["warning"].as_str().unwrap_or_default();
    result["warning"] = if existing.is_empty() {
        json!(warning)
    } else {
        json!(format!("{existing}; {warning}"))
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli_runner::stub_cli;

    #[test]
    fn available_agents_lists_only_installed_tools() {
        let bin_dir = tempfile::tempdir().unwrap();
        let home_dir = tempfile::tempdir().unwrap();
        stub_cli(bin_dir.path(), "codex", "exit 0");
        let found = available_agents_in(&[bin_dir.path().to_path_buf()], Some(home_dir.path()));
        let list = found.as_array().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["id"], "codex");
        assert_eq!(list[0]["name"], "Codex");
    }

    #[test]
    fn update_role_passes_instructions_and_clears_empty_model() {
        let work = tempfile::tempdir().unwrap();
        let store = tearoom::store::Store::init(work.path()).unwrap();
        tearoom::collab::Config::update(store.root(), |config| {
            config.roles.insert(
                "claude".into(),
                tearoom::collab::Role {
                    agent_type: "claude".into(),
                    command: vec!["claude".into()],
                    model: "opus".into(),
                    ..Default::default()
                },
            );
            Ok(())
        })
        .unwrap();
        let bin_dir = tempfile::tempdir().unwrap();
        let cli = stub_cli(
            bin_dir.path(),
            "tearoom",
            "printf '%s\\n' \"$*\" > args.txt\necho '{\"name\":\"claude\",\"role\":{}}'",
        );
        update_role_json_with_description(
            work.path(),
            &cli,
            "claude",
            "",
            "Verify tests first.",
            "",
        )
        .unwrap();
        let args = std::fs::read_to_string(work.path().join("args.txt")).unwrap();
        assert!(args.contains("role update"), "{args}");
        assert!(args.contains("--name=claude"), "{args}");
        // The typed purpose passes through; an empty one clears rather than
        // being backfilled from the instructions.
        assert!(args.contains("--description="), "{args}");
        assert!(
            args.contains("--instructions=Verify tests first."),
            "{args}"
        );
        assert!(args.contains("--model="), "{args}");
    }

    #[test]
    fn save_role_initializes_workspace_and_passes_codex_no_daemon() {
        let work = tempfile::tempdir().unwrap();
        let bin_dir = tempfile::tempdir().unwrap();
        stub_cli(bin_dir.path(), "codex", "exit 0");
        let cli = stub_cli(
            bin_dir.path(),
            "tearoom",
            "printf '%s\\n' \"$*\" > args.txt\necho '{\"name\":\"builder\",\"role\":{}}'",
        );
        let value = save_role_json(
            work.path(),
            &cli,
            &[bin_dir.path().to_path_buf()],
            &RoleDefinition {
                name: "builder",
                agent: "codex",
                description: "",
                instructions: "Implement the agreed change.\nRecord test evidence.",
                model: "",
            },
        )
        .unwrap();
        assert_eq!(value["role"]["name"], "builder");
        // An empty purpose stays empty: no first-line backfill from instructions.
        assert_eq!(value["role"]["description"], "");
        assert!(work.path().join(".tearoom/store.json").is_file());
        let args = std::fs::read_to_string(work.path().join("args.txt")).unwrap();
        assert!(args.contains("--name=builder"), "{args}");
        assert!(args.contains("--agent-type=codex"), "{args}");
        assert!(args.contains("--arg=--no-daemon"), "{args}");
        assert!(!args.contains("--description"), "{args}");
    }

    #[test]
    fn save_role_in_the_task_list_creates_the_bot_home_and_keeps_the_description() {
        let _guard = crate::TASK_HOME_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("TEAROOM_TASK_HOME", home.path());
        let bin_dir = tempfile::tempdir().unwrap();
        stub_cli(bin_dir.path(), "codex", "exit 0");
        let cli = stub_cli(
            bin_dir.path(),
            "tearoom",
            "printf '%s\\n' \"$*\" > args.txt\necho '{\"name\":\"builder\",\"role\":{}}'",
        );
        let value = save_role_json(
            home.path(),
            &cli,
            &[bin_dir.path().to_path_buf()],
            &RoleDefinition {
                name: "builder",
                agent: "codex",
                description: "",
                instructions: "Implement the agreed change.\nRecord test evidence.",
                model: "",
            },
        )
        .unwrap();
        assert_eq!(value["name"], "Tasks");
        // An empty purpose stays empty; the Role home is still created.
        assert_eq!(value["role"]["description"], "");
        let expected = home.path().canonicalize().unwrap().join("bots/builder");
        assert_eq!(value["role"]["home"], json!(expected));
        assert!(expected.is_dir());
        let args = std::fs::read_to_string(home.path().join("args.txt")).unwrap();
        assert!(!args.contains("--description"), "{args}");
        assert!(
            args.contains("--instructions=Implement the agreed change."),
            "{args}"
        );
        std::env::remove_var("TEAROOM_TASK_HOME");
    }

    #[test]
    fn save_role_prepares_pi_extension_without_overwriting_existing_file() {
        let work = tempfile::tempdir().unwrap();
        let bin_dir = tempfile::tempdir().unwrap();
        stub_cli(bin_dir.path(), "pi-real", "exit 0");
        let cli = stub_cli(
            bin_dir.path(),
            "tearoom",
            "if [ \"$1\" = \"skill\" ]; then echo '// bundled'; exit 0; fi\nprintf '%s\\n' \"$*\" > args.txt\necho '{\"name\":\"reviewer\",\"role\":{}}'",
        );
        save_role_json(
            work.path(),
            &cli,
            &[bin_dir.path().to_path_buf()],
            &RoleDefinition {
                name: "reviewer",
                agent: "pi",
                description: "",
                instructions: "Check evidence",
                model: "",
            },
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
            &RoleDefinition {
                name: "auditor",
                agent: "pi",
                description: "",
                instructions: "",
                model: "",
            },
        )
        .unwrap();
        assert_eq!(std::fs::read_to_string(&ext).unwrap(), "// custom");
    }

    #[test]
    fn save_role_passes_a_nonempty_model_and_drops_an_empty_one() {
        let work = tempfile::tempdir().unwrap();
        let bin_dir = tempfile::tempdir().unwrap();
        stub_cli(bin_dir.path(), "codex", "exit 0");
        let cli = stub_cli(
            bin_dir.path(),
            "tearoom",
            "printf '%s\\n' \"$*\" > args.txt\necho '{\"name\":\"builder\",\"role\":{}}'",
        );
        save_role_json(
            work.path(),
            &cli,
            &[bin_dir.path().to_path_buf()],
            &RoleDefinition {
                name: "builder",
                agent: "codex",
                description: "",
                instructions: "",
                model: " example-model ",
            },
        )
        .unwrap();
        let args = std::fs::read_to_string(work.path().join("args.txt")).unwrap();
        assert!(args.contains("--model=example-model"), "{args}");
        save_role_json(
            work.path(),
            &cli,
            &[bin_dir.path().to_path_buf()],
            &RoleDefinition {
                name: "builder",
                agent: "codex",
                description: "",
                instructions: "",
                model: "  ",
            },
        )
        .unwrap();
        let args = std::fs::read_to_string(work.path().join("args.txt")).unwrap();
        assert!(!args.contains("--model"), "{args}");
    }

    #[test]
    fn save_role_refuses_missing_tool_without_substitution() {
        let work = tempfile::tempdir().unwrap();
        let bin_dir = tempfile::tempdir().unwrap();
        let error = save_role_json(
            work.path(),
            Path::new("/does/not/run"),
            &[bin_dir.path().to_path_buf()],
            &RoleDefinition {
                name: "builder",
                agent: "claude",
                description: "",
                instructions: "",
                model: "",
            },
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("not installed"));
    }

    #[test]
    fn save_role_prefers_newer_claude_binary_when_multiple_exist() {
        let work = tempfile::tempdir().unwrap();
        let older_dir = tempfile::tempdir().unwrap();
        let newer_dir = tempfile::tempdir().unwrap();
        let older = stub_cli(older_dir.path(), "claude", "echo '2.1.270 (Claude Code)'");
        let newer = stub_cli(newer_dir.path(), "claude", "echo '2.1.330 (Claude Code)'");
        let cli = stub_cli(
            newer_dir.path(),
            "tearoom",
            "printf '%s\\n' \"$*\" > args.txt\necho '{\"name\":\"builder\",\"role\":{}}'",
        );
        save_role_json(
            work.path(),
            &cli,
            &[
                older_dir.path().to_path_buf(),
                newer_dir.path().to_path_buf(),
            ],
            &RoleDefinition {
                name: "builder",
                agent: "claude",
                description: "",
                instructions: "",
                model: "",
            },
        )
        .unwrap();
        let args = std::fs::read_to_string(work.path().join("args.txt")).unwrap();
        assert!(
            args.contains(&format!("--command={}", newer.display())),
            "{args}"
        );
        assert!(!args.contains(&older.display().to_string()), "{args}");
    }
}
