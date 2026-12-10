//! Collaboration services for Project Bot sessions, Workers, and Wakes.
mod asks;
pub use asks::{project_open_asks, task_open_asks};
pub mod bot_home;
pub mod dispatch;
mod doorbell;
pub(crate) mod follow_up;
pub mod hc_templates;
pub mod inbox;
pub mod needs;
pub mod runtime;
pub mod task_inbox;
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
    /// The program's activity summary with Tearoom's own wake-up protocol text
    /// removed; `None` when the report carries nothing user-facing.
    pub activity: Option<String>,
    pub kind: Option<&'a str>,
    pub progress: &'a serde_json::Value,
    pub reported: bool,
}

/// Distinctive lines of Tearoom's own doorbell prompt and protocol headers.
/// Agents may report the prompt verbatim or summarize it into a title such as
/// `Tearoom Hook Pro...`; neither is work progress the owner should see.
const INTERNAL_ACTIVITY_MARKERS: [&str; 10] = [
    "tearoom hook",
    "tearoom follow-up",
    "read inbox:",
    "read task history:",
    "session start: read soul.md",
    "session_reset",
    "terminal output is not delivered",
    "handled inbox_seq",
    "worker policy show",
    "worktree preference is enabled",
];

fn activity_detail(msg: &str) -> Option<String> {
    let text = msg.trim();
    let lower = text.to_ascii_lowercase();
    let internal = INTERNAL_ACTIVITY_MARKERS
        .iter()
        .any(|marker| lower.contains(marker));
    (!text.is_empty() && !internal).then(|| text.to_owned())
}

pub fn terminal_report(terminal: &serde_json::Value) -> TerminalReport<'_> {
    let report = &terminal["status"];
    TerminalReport {
        state: report["state"].as_str().or_else(|| report.as_str()),
        activity: report["msg"].as_str().and_then(activity_detail),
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

/// Deterministic `hc` panel name for an isolated `(Task, Bot)` side-thread.
pub fn task_panel_name(workspace: &Path, task_id: &str, bot_id: &str) -> Result<String> {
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
    hash.update(b"task");
    hash.update([0]);
    hash.update(task_id.as_bytes());
    hash.update([0]);
    hash.update(bot_id.as_bytes());
    Ok(format!("tr-t-{}", hex::encode(&hash.finalize()[..12])))
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Materialize the bundled Pi lifecycle extension in Tearoom's service state.
/// Worker commands can then refer to one absolute path without depending on a
/// Bot home or on the source checkout being present at runtime.
pub fn ensure_pi_lifecycle(command: &[String]) -> Result<Vec<String>> {
    ensure_pi_lifecycle_at(command, &service_dir()?)
}

pub fn ensure_pi_lifecycle_at(command: &[String], state_dir: &Path) -> Result<Vec<String>> {
    let Some(program) = command
        .first()
        .and_then(|value| Path::new(value).file_name())
    else {
        return Ok(command.to_vec());
    };
    if !matches!(program.to_str(), Some("pi" | "pi-real")) {
        return Ok(command.to_vec());
    }
    let extension = state_dir.join("pi-hc-status.ts");
    let bundled = include_str!("../scripts/pi-hc-status.ts");
    // Index of the `--extension` value (the flag occupies the preceding slot).
    let extension_value = command
        .windows(2)
        .position(|pair| pair[0] == "--extension")
        .map(|flag_index| flag_index + 1);
    let existing = extension_value.map(|index| Path::new(&command[index]));
    // Pre-cutover builds materialized the adapter inside each Bot home as
    // `tearoom-pi-status.ts` and persisted that argv. It is Tearoom-owned
    // legacy state, not an owner extension: redirect it to the one state-dir
    // copy so adapter fixes reach Bots created by the older build.
    let legacy_managed = existing
        .and_then(|path| path.file_name())
        .is_some_and(|name| name == "tearoom-pi-status.ts");
    if existing.is_some_and(|path| path == extension) {
        fs::create_dir_all(state_dir)?;
        if fs::read_to_string(&extension).ok().as_deref() != Some(bundled) {
            fs::write(&extension, bundled)?;
        }
        return Ok(command.to_vec());
    }
    if existing.is_some() && !legacy_managed {
        // An explicit owner extension is never replaced or refreshed.
        return Ok(command.to_vec());
    }
    fs::create_dir_all(state_dir)?;
    fs::write(&extension, bundled)?;
    let mut resolved = command.to_vec();
    match extension_value {
        Some(index) => resolved[index] = extension.display().to_string(),
        None => resolved.extend(["--extension".into(), extension.display().to_string()]),
    }
    Ok(resolved)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pi_worker_commands_get_one_bundled_extension_and_keep_other_commands_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let pi =
            ensure_pi_lifecycle_at(&["pi".into(), "--model".into(), "fast".into()], dir.path())
                .unwrap();
        assert_eq!(pi[0], "pi");
        assert_eq!(pi[1..3], ["--model", "fast"]);
        assert_eq!(pi[3], "--extension");
        assert!(Path::new(&pi[4]).is_file());
        assert!(fs::read_to_string(&pi[4])
            .unwrap()
            .contains("agent_settled"));
        assert_eq!(ensure_pi_lifecycle_at(&pi, dir.path()).unwrap(), pi);
        let user_extension = dir.path().join("user.ts");
        fs::write(&user_extension, "user extension").unwrap();
        let user_command = vec![
            "pi".into(),
            "--extension".into(),
            user_extension.display().to_string(),
        ];
        assert_eq!(
            ensure_pi_lifecycle_at(&user_command, dir.path()).unwrap(),
            user_command
        );
        assert_eq!(
            fs::read_to_string(user_extension).unwrap(),
            "user extension"
        );
        assert_eq!(
            ensure_pi_lifecycle_at(&["opencode".into()], dir.path()).unwrap(),
            ["opencode"]
        );
    }

    #[test]
    fn legacy_bot_home_pi_extension_is_redirected_to_the_state_copy() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("bots/pi-old/tearoom-pi-status.ts");
        fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        fs::write(&legacy, "stale pre-cutover adapter").unwrap();
        let legacy_command = vec![
            "/Users/me/.tearoom/bots/pi-old/bin/pi".into(),
            "--model".into(),
            "ark/kuka-t".into(),
            "--extension".into(),
            legacy.display().to_string(),
        ];

        let migrated = ensure_pi_lifecycle_at(&legacy_command, dir.path()).unwrap();
        assert_eq!(migrated.len(), legacy_command.len());
        assert_eq!(migrated[0], legacy_command[0]);
        assert_eq!(migrated[1..3], ["--model", "ark/kuka-t"]);
        assert_eq!(migrated[3], "--extension");
        let canonical = dir.path().join("pi-hc-status.ts");
        assert_eq!(migrated[4], canonical.display().to_string());
        let refreshed = fs::read_to_string(&canonical).unwrap();
        assert!(refreshed.contains("agent_settled"));
        // The orphaned Bot-home file is left untouched but no longer referenced.
        assert_eq!(
            fs::read_to_string(&legacy).unwrap(),
            "stale pre-cutover adapter"
        );
        // Normalizing the migrated argv again is a no-op.
        assert_eq!(
            ensure_pi_lifecycle_at(&migrated, dir.path()).unwrap(),
            migrated
        );
    }

    #[test]
    fn internal_wake_up_protocol_text_is_not_activity() {
        let doorbell = "[TEAROOM HOOK] 2 unread items in this Project (1 message)\n\
                        Read inbox: \"$TEAROOM_CLI\" project inbox --project p --bot b";
        assert_eq!(activity_detail(doorbell), None);
        // Agents that title their turn from the prompt leak a cleaned variant.
        assert_eq!(activity_detail("Tearoom Hook Pro..."), None);
        assert_eq!(
            activity_detail("Session start: read SOUL.md before acting."),
            None
        );
        assert_eq!(
            activity_detail("Read task history: \"$TEAROOM_CLI\" task read --task t"),
            None
        );
        assert_eq!(activity_detail("   \n\t "), None);
    }

    #[test]
    fn real_work_summaries_survive_activity_cleaning() {
        assert_eq!(
            activity_detail("  Running cargo test  "),
            Some("Running cargo test".into())
        );
        assert_eq!(
            activity_detail("Verified and delivered Task #13"),
            Some("Verified and delivered Task #13".into())
        );
    }

    #[test]
    fn terminal_report_cleans_activity_and_keeps_state() {
        let terminal = json!({
            "reported": true,
            "status": {"state": "working", "msg": "Tearoom Hook Pro..."}
        });
        let report = terminal_report(&terminal);
        assert_eq!(report.state, Some("working"));
        assert_eq!(report.activity, None);

        let terminal = json!({
            "reported": true,
            "status": {"state": "working", "msg": "Editing liveState.ts"}
        });
        assert_eq!(
            terminal_report(&terminal).activity.as_deref(),
            Some("Editing liveState.ts")
        );
    }
}
