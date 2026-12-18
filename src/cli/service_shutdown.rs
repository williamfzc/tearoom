//! Stop, recovery, and safe cleanup for Tearoom-owned Agent terminals.
use super::{identity, write_state, ServiceState, WorkspaceEntry};
use crate::collab::runtime::HcRuntime;
use crate::core::WorkerState;
use crate::store::Store;
use anyhow::{bail, Result};
use std::time::Duration;

pub(super) fn cleanup(state: &ServiceState) -> Vec<String> {
    let Some(ws) = &state.workspace else {
        return Vec::new();
    };
    let result = (|| -> Result<()> {
        if ws.owner_label.is_empty() {
            bail!("no verified workspace label; refusing broad cleanup");
        }
        let runtime = hc_runtime_for(ws)?;
        let stopped = runtime.stop_workspace()?;
        if !stopped.failed.is_empty() {
            bail!("{}", stopped.failed.join("; "));
        }
        if matches!(identity(&ws.root), Ok(found) if found == ws.identity) {
            let store = Store::open(&ws.root)?;
            store.clear_bot_runtime()?;
            for worker in store.list_workers(None)? {
                let ending = match worker.state {
                    WorkerState::Running => Some(WorkerState::Lost),
                    WorkerState::Launching => Some(WorkerState::Unconfirmed),
                    _ => None,
                };
                if let Some(ending) = ending {
                    store.settle_worker(&worker.id, ending, None, None, None)?;
                }
                if worker.state != WorkerState::Pending {
                    store.mark_worker_cleaned(&worker.id)?;
                }
            }
        }
        Ok(())
    })();
    match result {
        Ok(()) => Vec::new(),
        Err(error) => vec![format!("{}: {error:#}", ws.root.display())],
    }
}

/// Runs the stop sequence and records the outcome: cleanup, then whether it
/// finished. A failed cleanup stays in the state file, so the next `service stop`
/// retries it whether or not a service process is alive to answer.
pub(super) fn stop(state: &mut ServiceState) -> Result<Vec<String>> {
    state.stopping = true;
    let errors = cleanup(state);
    if let Some(ws) = &mut state.workspace {
        ws.error = errors
            .first()
            .map_or_else(String::new, |error| format!("cleanup failed: {error}"));
    }
    if errors.is_empty() {
        state.stopping = false;
        state.workspace = None;
    }
    write_state(state)?;
    Ok(errors)
}

pub(super) fn report_cleanup(failures: Vec<String>) -> Result<()> {
    if failures.is_empty() {
        Ok(())
    } else {
        bail!(
            "service stopped with cleanup failures: {}",
            failures.join("; ")
        )
    }
}

pub(super) fn hc_runtime_for(ws: &WorkspaceEntry) -> Result<HcRuntime> {
    hc_runtime_with_strict(ws, false)
}

pub(super) fn hc_runtime_strict(ws: &WorkspaceEntry) -> Result<HcRuntime> {
    hc_runtime_with_strict(ws, true)
}

fn hc_runtime_with_strict(ws: &WorkspaceEntry, strict_hc: bool) -> Result<HcRuntime> {
    if ws.owner_label.is_empty() {
        bail!("registered workspace has no verified owner label");
    }
    Ok(HcRuntime {
        client: crate::hc::HcClient::from_env()?.without_autostart(),
        timeout: Duration::from_secs(30),
        workspace_label: Some(ws.owner_label.clone()),
        strict_hc,
    })
}

const MAX_LOG_BYTES: u64 = 512 * 1024;

pub(super) fn append_log(level: &str, message: &str) {
    if let Ok(base) = super::dir() {
        let _ = append_log_at(&base, level, message, MAX_LOG_BYTES);
    }
}

fn append_log_at(dir: &std::path::Path, level: &str, message: &str, max_bytes: u64) -> Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(dir)?;
    let path = dir.join("service.log");
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() >= max_bytes {
            let _ = std::fs::rename(&path, dir.join("service.log.1"));
        }
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&path)?;
    let clean: String = message
        .chars()
        .map(|c| if matches!(c, '\r' | '\n') { ' ' } else { c })
        .collect();
    let ts = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    writeln!(file, "{ts} [{level}] {clean}")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn append_log_sanitizes_newlines_and_rotates_past_limit() {
        let dir = tempfile::tempdir().unwrap();
        append_log_at(dir.path(), "INFO", "line1\nline2\r\nline3", 200).unwrap();
        let first = fs::read_to_string(dir.path().join("service.log")).unwrap();
        assert_eq!(first.lines().count(), 1);
        assert!(first.contains("[INFO] line1 line2  line3"));

        append_log_at(dir.path(), "WARN", &"x".repeat(220), 200).unwrap();
        append_log_at(dir.path(), "ERROR", "after rotate", 200).unwrap();
        let rotated = fs::read_to_string(dir.path().join("service.log.1")).unwrap();
        let current = fs::read_to_string(dir.path().join("service.log")).unwrap();
        assert!(rotated.contains(&"x".repeat(220)));
        assert!(current.contains("[ERROR] after rotate"));
        assert!(!current.contains(&"x".repeat(220)));
    }
}
