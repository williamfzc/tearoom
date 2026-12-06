//! Collaboration services for Project Bot sessions, Workers, and Wakes.
mod asks;
pub use asks::project_open_asks;
pub mod bot_home;
pub mod dispatch;
pub mod inbox;
pub mod needs;
pub mod runtime;
pub mod wake_payload;
pub mod wake_records;
pub mod wake_validation;
pub mod wakes;
pub mod worker_hc;
pub mod worker_pump;
pub mod worker_runtime;
pub use runtime::stable_label;

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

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

/// The exports an outside shell needs to reach this workspace and its
/// service: each non-default address, and nothing when all are default.
fn join_exports(root: &Path) -> String {
    let mut exports = String::new();
    let quote = |v: &std::ffi::OsStr| v.to_string_lossy().replace('\'', "'\\''");
    if std::env::var_os("TEAROOM_HOME").is_some_and(|v| !v.is_empty()) {
        exports.push_str(&format!(
            "export TEAROOM_HOME='{}'\n",
            quote(root.as_os_str())
        ));
    }
    for name in ["TEAROOM_SERVICE_DIR", "HC_SOCKET", "HC_SESSION"] {
        if let Some(v) = std::env::var_os(name).filter(|v| !v.is_empty()) {
            exports.push_str(&format!("export {name}='{}'\n", quote(&v)));
        }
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
         tearoom project send --project {reference} --to @bot --text \"...\""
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
