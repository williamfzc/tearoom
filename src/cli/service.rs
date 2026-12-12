//! Per-user collaboration service control and single-workspace identity.
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt};
#[cfg(unix)]
use std::os::unix::net::UnixStream;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct Identity {
    pub dir_dev: u64,
    pub dir_ino: u64,
    pub db_dev: u64,
    pub db_ino: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct WorkspaceEntry {
    pub root: PathBuf,
    pub identity: Identity,
    pub owner_label: String,
    #[serde(default)]
    pub error: String,
}

#[derive(Default, Deserialize, Serialize)]
pub(super) struct ServiceState {
    #[serde(default)]
    pub workspace: Option<WorkspaceEntry>,
    #[serde(default)]
    pub stopping: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Request {
    pub action: String,
    pub root: Option<PathBuf>,
    pub identity: Option<Identity>,
    pub hc_socket: Option<PathBuf>,
    pub project: Option<String>,
    pub task: Option<String>,
    pub bot: Option<String>,
    pub confirm: bool,
}

pub(super) fn dir() -> Result<PathBuf> {
    crate::collab::service_dir()
}

#[cfg(unix)]
pub(super) fn socket() -> Result<PathBuf> {
    Ok(dir()?.join("service.sock"))
}

fn state_path() -> Result<PathBuf> {
    Ok(dir()?.join("service-state.json"))
}

#[cfg(unix)]
fn operation_file() -> Result<std::fs::File> {
    secure_state_dir()?;
    Ok(fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir()?.join("operation.lock"))?)
}

#[cfg(unix)]
pub(super) fn operation_lock() -> Result<std::fs::File> {
    use fs2::FileExt;
    let file = operation_file()?;
    file.lock_exclusive()?;
    Ok(file)
}

/// Idle self-exit uses the same lock as explicit CLI operations, but never
/// blocks the service loop while an activation or restart is in flight.
#[cfg(unix)]
pub(super) fn try_operation_lock() -> Result<Option<std::fs::File>> {
    use fs2::FileExt;
    let file = operation_file()?;
    match file.try_lock_exclusive() {
        Ok(()) => Ok(Some(file)),
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[cfg(unix)]
pub(super) fn secure_state_dir() -> Result<PathBuf> {
    let path = dir()?;
    fs::create_dir_all(&path)?;
    let metadata = fs::symlink_metadata(&path)?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        bail!("Tearoom service state path must be a real directory");
    }
    if metadata.uid() != unsafe { libc::geteuid() } {
        bail!("Tearoom service state directory is owned by another user");
    }
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
    Ok(path)
}

#[cfg(unix)]
pub(super) fn identity(root: &Path) -> Result<Identity> {
    let root = fs::canonicalize(root)?;
    let dir_meta = fs::metadata(&root)?;
    let db_meta = fs::metadata(root.join("tearoom.sqlite"))
        .context("workspace database tearoom.sqlite is missing")?;
    Ok(Identity {
        dir_dev: dir_meta.dev(),
        dir_ino: dir_meta.ino(),
        db_dev: db_meta.dev(),
        db_ino: db_meta.ino(),
    })
}

/// Returns true when a registered workspace has been deleted or replaced on
/// disk (different directory/database inode) so the service can never pump it
/// again. Transient I/O or permission errors return false.
#[cfg(unix)]
pub(super) fn workspace_stale(ws: &WorkspaceEntry) -> bool {
    match identity(&ws.root) {
        Ok(found) => found != ws.identity,
        Err(_) => {
            let missing = |path: &Path| {
                matches!(
                    fs::metadata(path).err().map(|e| e.kind()),
                    Some(std::io::ErrorKind::NotFound)
                )
            };
            missing(&ws.root) || missing(&ws.root.join("tearoom.sqlite"))
        }
    }
}

pub(super) fn canonical_hc_socket(path: &Path) -> Result<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let Some(name) = absolute.file_name() else {
        bail!("hc socket path has no file name");
    };
    let parent = absolute.parent().context("hc socket path has no parent")?;
    Ok(fs::canonicalize(parent)
        .unwrap_or_else(|_| parent.to_path_buf())
        .join(name))
}

pub(super) fn read_state() -> Result<ServiceState> {
    match fs::read(state_path()?) {
        Ok(data) => Ok(serde_json::from_slice(&data).context("read service state")?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(ServiceState::default()),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn write_state(state: &ServiceState) -> Result<()> {
    let path = state_path()?;
    fs::create_dir_all(path.parent().context("service state path has no parent")?)?;
    let tmp = path.with_extension("tmp");
    let mut file = fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&tmp)?;
    serde_json::to_writer_pretty(&mut file, state)?;
    file.sync_all()?;
    drop(file);
    fs::rename(tmp, path)?;
    Ok(())
}

const MAX_LOG_BYTES: u64 = 512 * 1024;

pub(super) fn append_log(level: &str, message: &str) {
    if let Ok(base) = dir() {
        let _ = append_log_at(&base, level, message, MAX_LOG_BYTES);
    }
}

fn append_log_at(dir: &Path, level: &str, message: &str, max_bytes: u64) -> Result<()> {
    use std::io::Write;
    fs::create_dir_all(dir)?;
    let path = dir.join("service.log");
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() >= max_bytes {
            let _ = fs::rename(&path, dir.join("service.log.1"));
        }
    }
    let mut opts = fs::OpenOptions::new();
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

#[cfg(unix)]
pub(super) fn call(value: &Value) -> Result<Value> {
    let seconds = if value["action"] == "stop" { 300 } else { 10 };
    call_timeout(value, std::time::Duration::from_secs(seconds))
}

#[cfg(unix)]
pub(super) fn call_timeout(value: &Value, timeout: std::time::Duration) -> Result<Value> {
    use std::io::Write;
    let path = socket()?;
    let mut stream = UnixStream::connect(&path)
        .with_context(|| format!("local Tearoom service is not running ({})", path.display()))?;
    stream.write_all(serde_json::to_string(value)?.as_bytes())?;
    stream.write_all(b"\n")?;
    let response = read_line(&mut stream, timeout)?;
    let response: Value = serde_json::from_str(&response).context("invalid service response")?;
    if response["ok"] != true {
        bail!(
            "{}",
            response["error"]
                .as_str()
                .unwrap_or("service request failed")
        );
    }
    Ok(response["result"].clone())
}

#[cfg(unix)]
pub(super) fn read_line(stream: &mut UnixStream, timeout: std::time::Duration) -> Result<String> {
    use std::io::Read;
    use std::time::{Duration, Instant};
    stream.set_nonblocking(true)?;
    let deadline = Instant::now() + timeout;
    let mut bytes = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                bytes.extend_from_slice(&buffer[..read]);
                if bytes.contains(&b'\n') {
                    break;
                }
                if bytes.len() > 64 * 1024 {
                    bail!("local service message exceeds 64 KiB");
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    bail!("timed out waiting for local service response");
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
    let line = bytes.split(|b| *b == b'\n').next().unwrap_or_default();
    Ok(std::str::from_utf8(line)?.to_owned())
}

#[cfg(unix)]
#[path = "service_control.rs"]
mod control;
#[cfg(unix)]
#[path = "service_recovery.rs"]
mod recovery;
#[cfg(unix)]
#[path = "service_server.rs"]
mod server;
#[cfg(unix)]
#[path = "service_sessions.rs"]
mod sessions;
#[cfg(unix)]
#[path = "service_shutdown.rs"]
mod shutdown;

#[cfg(not(unix))]
#[path = "service_control_stub.rs"]
mod control;
pub(super) use control::{
    activate, restart_if_running, restart_task_if_running, run_service, service_command,
};

#[cfg(test)]
mod tests {
    use super::*;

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
