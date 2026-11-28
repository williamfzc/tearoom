//! The one place the desktop app locates and runs the `tearoom` CLI and
//! reads its output.

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The tearoom CLI binary: explicit `TEAROOM_CLI`, a sibling next to this
/// executable, then the directories a person's shell searches.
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

/// Runs the tearoom CLI from the workspace root with the child PATH; the
/// caller owns the arguments and the output interpretation.
pub fn run(cli: &Path, root: &Path, args: &[impl AsRef<str>]) -> Result<Output> {
    Command::new(cli)
        .current_dir(root)
        .env("PATH", child_path())
        .args(args.iter().map(|arg| arg.as_ref()))
        .output()
        .context("cannot run the tearoom CLI")
}

/// The directories a person's shell would search, in PATH order.
pub fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        dirs.push(home.join(".cargo/bin"));
        dirs.push(home.join(".local/bin"));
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
    dirs.push(PathBuf::from("/opt/homebrew/bin"));
    dirs.push(PathBuf::from("/usr/local/bin"));
    dirs
}

/// Agent executable search directories, prioritizing bundled macOS Codex.
pub(crate) fn agent_search_dirs() -> Vec<PathBuf> {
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

/// Select an Agent executable from `dirs`, picking the newest semver for `claude`.
pub(crate) fn select_agent_binary(
    dirs: &[PathBuf],
    id: &str,
    binaries: &[&str],
) -> Option<PathBuf> {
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

/// The PATH handed to the CLI so the service and Agent terminals it spawns
/// later resolve tools the way a person's shell would.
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

/// The last JSON value printed on stdout: CLI commands print one result
/// object, warnings after it stay non-JSON.
pub fn last_cli_json(stdout: &[u8]) -> Option<Value> {
    String::from_utf8_lossy(stdout)
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str(line).ok())
}

/// The last non-empty stderr line, or the caller's fallback when the CLI
/// printed nothing useful. A CLI refusal is one line, so this is the refusal.
pub fn last_stderr_line(stderr: &[u8], fallback: &str) -> String {
    String::from_utf8_lossy(stderr)
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .map(str::trim)
        .unwrap_or(fallback)
        .to_owned()
}

/// Explicit role values from the UI: `@`-mentions parsed, listed at most once.
pub fn parse_role_values(values: &[String]) -> Result<Vec<String>> {
    let mut parsed = Vec::new();
    for value in values {
        parsed.extend(tearoom::mentions::parse_explicit(value).map_err(|error| anyhow!(error))?);
    }
    let mut seen = BTreeSet::new();
    if parsed.iter().any(|role| !seen.insert(role.as_str())) {
        bail!("a role cannot be listed more than once");
    }
    Ok(parsed)
}

#[cfg(test)]
pub(crate) fn stub_cli(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_path_prefers_override_then_sibling_then_search_dirs() {
        let override_dir = tempfile::tempdir().unwrap();
        let sibling_dir = tempfile::tempdir().unwrap();
        let path_dir = tempfile::tempdir().unwrap();
        let override_cli = stub_cli(override_dir.path(), "tearoom", "exit 0");
        let sibling = stub_cli(sibling_dir.path(), "tearoom", "exit 0");
        let path_cli = stub_cli(path_dir.path(), "tearoom", "exit 0");

        std::env::set_var("TEAROOM_CLI", &override_cli);
        assert_eq!(
            cli_path_in(Some(&sibling), &[path_dir.path().to_path_buf()]).unwrap(),
            override_cli
        );
        std::env::remove_var("TEAROOM_CLI");
        assert_eq!(
            cli_path_in(Some(&sibling), &[path_dir.path().to_path_buf()]).unwrap(),
            sibling
        );
        assert_eq!(
            cli_path_in(
                Some(&override_dir.path().join("missing")),
                &[path_dir.path().to_path_buf()]
            )
            .unwrap(),
            path_cli
        );
    }

    #[test]
    fn output_reading_takes_the_last_lines_and_role_values_dedupe() {
        assert_eq!(
            last_cli_json(b"noise\n{\"room\":\"project\"}\nnot json\n"),
            Some(serde_json::json!({"room": "project"}))
        );
        assert_eq!(last_cli_json(b""), None);
        assert_eq!(
            last_stderr_line(b"first\nreal refusal\n", "fallback"),
            "real refusal"
        );
        assert_eq!(last_stderr_line(b"  \n", "fallback"), "fallback");
        let parsed = parse_role_values(&["@alice, bob".to_owned()]).unwrap();
        assert_eq!(parsed, ["alice", "bob"]);
        let error = parse_role_values(&["@a".to_owned(), "b, @a".to_owned()]).unwrap_err();
        assert!(format!("{error:#}").contains("more than once"));
    }
}
