//! Single owner locating and running the `tearoom` CLI for workspace mutations.
use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub fn cli_path() -> Result<PathBuf> {
    let sibling = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(sibling_cli));
    cli_path_in(sibling.as_deref(), &search_dirs())
}

fn sibling_cli(dir: &Path) -> PathBuf {
    dir.join(format!("tearoom{}", std::env::consts::EXE_SUFFIX))
}

fn cli_path_in(sibling: Option<&Path>, dirs: &[PathBuf]) -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("TEAROOM_CLI").map(PathBuf::from) {
        if executable(&path) {
            return Ok(path);
        }
    }
    if let Some(candidate) = sibling.filter(|path| executable(path)) {
        return Ok(candidate.to_path_buf());
    }
    for dir in dirs {
        let candidate = dir.join("tearoom");
        if executable(&candidate) {
            return Ok(candidate);
        }
    }
    bail!("cannot find the tearoom CLI; install it or set TEAROOM_CLI")
}

pub fn run(cli: &Path, args: &[impl AsRef<str>]) -> Result<Output> {
    let mut cmd = Command::new(cli);
    cmd.env("PATH", child_path())
        .args(args.iter().map(|arg| arg.as_ref()));
    // Desktop and headless gateway writes act as the owner; never inherit a
    // Bot or Worker session identity if launched from inside a managed terminal.
    for key in [
        "TEAROOM_ACTOR",
        "TEAROOM_PROJECT",
        "TEAROOM_PROJECT_DIR",
        "TEAROOM_PROJECT_FILES",
        "TEAROOM_TASK",
        "TEAROOM_TASK_FILES",
        "TEAROOM_WORKER",
    ] {
        cmd.env_remove(key);
    }
    for key in [
        "TEAROOM_HOME",
        "TEAROOM_IDLE_SECS",
        "HC_SESSION",
        "TEAROOM_SERVICE_DIR",
    ] {
        if let Some(val) = std::env::var_os(key).filter(|v| !v.is_empty()) {
            cmd.env(key, val);
        }
    }
    cmd.output().context("cannot run the tearoom CLI")
}

pub fn run_checked(args: &[impl AsRef<str>]) -> Result<Value> {
    let cli = cli_path()?;
    let output = run(&cli, args)?;
    if !output.status.success() {
        let refusal = String::from_utf8_lossy(&output.stderr);
        let refusal = refusal.trim_end();
        bail!(
            "{}",
            if refusal.is_empty() {
                "tearoom CLI command failed"
            } else {
                refusal
            }
        );
    }
    Ok(last_cli_json(&output.stdout).unwrap_or(Value::Null))
}

pub async fn cli_json(args: Vec<String>) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || run_checked(&args).map_err(|e| format!("{e:#}")))
        .await
        .map_err(|e| format!("CLI task failed: {e}"))?
}

pub fn push_opt(args: &mut Vec<String>, flag: &str, value: Option<String>) {
    if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
        args.extend([flag.into(), value]);
    }
}

pub fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        for rel in [
            ".cargo/bin",
            ".local/bin",
            ".opencode/bin",
            ".bun/bin",
            ".volta/bin",
            ".asdf/shims",
            ".mise/shims",
        ] {
            let dir = home.join(rel);
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
        if let Ok(entries) = std::fs::read_dir(home.join(".nvm/versions/node")) {
            let mut nvm_bins: Vec<PathBuf> = entries
                .flatten()
                .map(|entry| entry.path().join("bin"))
                .filter(|bin| bin.is_dir())
                .collect();
            nvm_bins.sort_by(|a, b| b.cmp(a));
            for bin in nvm_bins {
                if !dirs.contains(&bin) {
                    dirs.push(bin);
                }
            }
        }
    }
    for sys in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] {
        let dir = PathBuf::from(sys);
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

pub fn agent_search_dirs() -> Vec<PathBuf> {
    let dirs = search_dirs();
    #[cfg(target_os = "macos")]
    let dirs = {
        let mut dirs = dirs;
        let codex = "ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS";
        dirs.insert(0, Path::new("/Applications").join(codex));
        if let Some(home) = std::env::var_os("HOME") {
            dirs.insert(0, PathBuf::from(home).join("Applications").join(codex));
        }
        dirs
    };
    dirs
}

pub fn select_agent_binary(dirs: &[PathBuf], id: &str, binaries: &[&str]) -> Option<PathBuf> {
    let mut matches = binaries
        .iter()
        .flat_map(|name| dirs.iter().map(move |dir| dir.join(name)))
        .filter(|path| executable(path));
    if id != "claude" {
        return matches.next();
    }
    let mut seen = std::collections::HashSet::new();
    let candidates: Vec<PathBuf> = matches
        .filter(|p| seen.insert(std::fs::canonicalize(p).unwrap_or_else(|_| p.clone())))
        .collect();
    if candidates.len() <= 1 {
        return candidates.into_iter().next();
    }
    candidates
        .into_iter()
        .enumerate()
        .max_by_key(|(idx, p)| {
            (
                claude_version(p).unwrap_or((0, 0, 0)),
                std::cmp::Reverse(*idx),
            )
        })
        .map(|(_, path)| path)
}

fn claude_version(path: &Path) -> Option<(u64, u64, u64)> {
    let out = Command::new(path).arg("--version").output().ok()?;
    let text = out
        .status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout))?;
    let mut parts = text
        .split_whitespace()
        .next()?
        .trim_start_matches('v')
        .split('.');
    Some((
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ))
}

pub fn child_path() -> std::ffi::OsString {
    std::env::join_paths(search_dirs()).unwrap_or_default()
}

pub fn executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.is_file()
            && std::fs::metadata(path)
                .map(|meta| meta.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
    }
    #[cfg(not(unix))]
    path.is_file()
}

pub fn last_cli_json(stdout: &[u8]) -> Option<Value> {
    String::from_utf8_lossy(stdout)
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str(line).ok())
}

pub fn parse_send_values(values: &[String]) -> Result<Vec<String>> {
    parse_mentions_with(values, |value| {
        crate::mentions::parse_send_mentions(value, true)
    })
}

fn parse_mentions_with(
    values: &[String],
    parser: fn(&str) -> std::result::Result<Vec<String>, String>,
) -> Result<Vec<String>> {
    let mut parsed = Vec::new();
    for value in values {
        parsed.extend(parser(value).map_err(|error| anyhow!(error))?);
    }
    let mut seen = BTreeSet::new();
    if parsed.iter().any(|item| !seen.insert(item.as_str())) {
        bail!("a recipient cannot be listed more than once");
    }
    Ok(parsed)
}
