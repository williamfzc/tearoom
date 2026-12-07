//! Collaboration services for Project Bot sessions, Workers, and Wakes.
mod asks;
pub use asks::{project_open_asks, task_open_asks};
pub mod bot_home;
pub mod dispatch;
pub mod hc_templates;
pub mod inbox;
pub mod needs;
pub mod runtime;
pub mod wake_cron;
pub(crate) mod wake_parse;
pub mod wake_payload;
pub mod wake_records;
pub mod wake_tz;
pub mod wake_validation;
pub mod wakes;
pub mod worker_hc;
pub mod worker_pump;
pub mod worker_runtime;
pub use runtime::stable_label;

use anyhow::{Context, Result};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

pub struct TerminalReport<'a> {
    pub state: Option<&'a str>,
    pub msg: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub progress: &'a serde_json::Value,
    pub reported: bool,
}

pub fn terminal_report(terminal: &serde_json::Value) -> TerminalReport<'_> {
    let report = &terminal["status"];
    TerminalReport {
        state: report["state"].as_str().or_else(|| report.as_str()),
        msg: report["msg"].as_str(),
        kind: report["kind"].as_str(),
        progress: &report["progress"],
        reported: terminal["reported"] == true,
    }
}

/// The stable label naming this workspace's terminals, so terminal cleanup
/// never crosses workspaces that share one hc session.
pub fn workspace_label(workspace: &Path) -> Result<String> {
    let canonical = fs::canonicalize(workspace).context("resolve workspace root")?;
    let mut hash = Sha256::new();
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        hash.update(canonical.as_os_str().as_bytes());
    }
    #[cfg(not(unix))]
    hash.update(canonical.to_string_lossy().as_bytes());
    Ok(hex::encode(&hash.finalize()[..12]))
}

pub fn panel_name(workspace: &Path, project_id: &str, bot_id: &str) -> Result<String> {
    let canonical = fs::canonicalize(workspace).context("resolve workspace root")?;
    let mut hash = Sha256::new();
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        hash.update(canonical.as_os_str().as_bytes());
    }
    #[cfg(not(unix))]
    hash.update(canonical.to_string_lossy().as_bytes());
    hash.update([0]);
    hash.update(project_id.as_bytes());
    hash.update([0]);
    hash.update(bot_id.as_bytes());
    Ok(format!("tr-{}", hex::encode(&hash.finalize()[..12])))
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Resolve the per-user service state directory used by both the CLI and
/// copied recipes.
pub fn service_dir() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("TEAROOM_SERVICE_DIR") {
        return Ok(absolute_path(PathBuf::from(path)));
    }
    let base = env_path("XDG_STATE_HOME")
        .or_else(|| env_path("HOME").map(|home| home.join(".local/state")))
        .context("cannot locate user state directory (set TEAROOM_SERVICE_DIR)")?;
    Ok(absolute_path(base.join("tearoom")))
}

/// Resolve a path as seen by this process, so copying a recipe to another
/// working directory keeps the same service or hc endpoint.
fn absolute_path(path: PathBuf) -> PathBuf {
    if path.is_absolute() {
        return path;
    }
    std::env::current_dir()
        .map(|cwd| cwd.join(&path))
        .unwrap_or(path)
}

/// Pin managed Agent commands to the CLI binary and endpoints of the service.
fn agent_env(socket: &Path) -> Result<Map<String, Value>> {
    let mut env = Map::new();
    env.insert(
        "TEAROOM_CLI".into(),
        json!(std::env::current_exe()?.to_string_lossy()),
    );
    env.insert(
        "HC_SOCKET".into(),
        json!(absolute_path(socket.to_path_buf()).to_string_lossy()),
    );
    if let Ok(dir) = service_dir() {
        env.insert("TEAROOM_SERVICE_DIR".into(), json!(dir.to_string_lossy()));
    }
    Ok(env)
}

fn hc_socket() -> Option<PathBuf> {
    env_path("HC_SOCKET").or_else(|| {
        crate::hc::HcClient::from_env()
            .ok()
            .map(|client| client.socket().to_path_buf())
    })
}

/// The exports an outside shell needs to reach this workspace and its
/// service: the active addresses, including paths derived from this process's
/// environment, and no unrelated environment.
fn join_exports(root: &Path) -> String {
    let mut exports = String::new();
    let quote = |v: &std::ffi::OsStr| v.to_string_lossy().replace('\'', "'\\''");
    exports.push_str(&format!(
        "export TEAROOM_HOME='{}'\n",
        quote(absolute_path(root.to_path_buf()).as_os_str())
    ));
    if let Ok(path) = service_dir() {
        exports.push_str(&format!(
            "export TEAROOM_SERVICE_DIR='{}'\n",
            quote(path.as_os_str())
        ));
    }
    if let Some(path) = hc_socket() {
        let path = absolute_path(path);
        exports.push_str(&format!("export HC_SOCKET='{}'\n", quote(path.as_os_str())));
    }
    if let Some(value) = env_path("HC_SESSION") {
        exports.push_str(&format!(
            "export HC_SESSION='{}'\n",
            quote(value.as_os_str())
        ));
    }
    exports
}

/// Build a CLI recipe that preserves the active workspace and service address.
pub fn join_recipe(root: &Path, number: u64, project_id: &str) -> String {
    let mut recipe = join_exports(root);
    let reference = format!("'#{number}'");
    recipe.push_str(&format!(
        "# Project #{number} ({project_id})\n\
         tearoom project show --project {reference}\n\
         tearoom project read --project {reference}\n\
         tearoom bot list\n\
         # tearoom project send --project {reference} --to @<bot> --text \"<message>\""
    ));
    recipe
}

/// A Task's recipe carries the same workspace header and names the Task by
/// its workspace-wide `#number`, so an outside assistant reaches the Task
/// and its workspace with nothing else.
pub fn task_join_recipe(root: &Path, number: u64, task_id: &str) -> String {
    let mut recipe = join_exports(root);
    let reference = format!("'#{number}'");
    recipe.push_str(&format!(
        "# Task #{number} ({task_id})\n\
         tearoom task show --task {reference}"
    ));
    recipe
}
