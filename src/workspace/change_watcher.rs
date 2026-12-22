//! Cross-process SQLite `PRAGMA data_version` and `hc` panel change detector.
//! Shared by the HTTP gateway SSE doorbell and the stateless MCP revision poller.
use super::blocked_panels::panel_fingerprint;
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const WATCH_INTERVAL: Duration = Duration::from_millis(500);
const IDLE_STOP_MS: u64 = 60_000;

pub struct DbWatcher {
    conn: Option<(u64, Connection)>,
    last_data_version: Option<i64>,
    last_panel_fp: u64,
}

impl Default for DbWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl DbWatcher {
    pub fn new() -> Self {
        Self {
            conn: None,
            last_data_version: None,
            last_panel_fp: panel_fingerprint(),
        }
    }

    pub fn poll_changed(&mut self, db_path: &Path) -> bool {
        let mut changed = false;
        let inode = file_inode(db_path);
        if inode == 0 {
            if self.conn.take().is_some() {
                self.last_data_version = None;
                changed = true;
            }
        } else {
            let need_open = self.conn.as_ref().is_none_or(|(ino, _)| *ino != inode);
            if need_open {
                self.conn = open_readonly(db_path).map(|c| (inode, c));
                self.last_data_version = None;
                changed = true;
            }
            if let Some((_, conn)) = &self.conn {
                if let Ok(ver) = conn.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0)) {
                    if self.last_data_version != Some(ver) {
                        if self.last_data_version.is_some() {
                            changed = true;
                        }
                        self.last_data_version = Some(ver);
                    }
                }
            }
        }
        let fp = panel_fingerprint();
        if fp != self.last_panel_fp {
            self.last_panel_fp = fp;
            changed = true;
        }
        changed
    }
}

/// Stateless revision hub for polling transports (e.g. multiple MCP views in one process).
/// Lazily runs a single background `DbWatcher` and stops it after 60s without polls.
#[derive(Clone)]
pub struct WorkspaceChangeHub {
    workspace_root: PathBuf,
    revision: Arc<AtomicU64>,
    last_poll_ms: Arc<AtomicU64>,
    running: Arc<AtomicBool>,
}

impl WorkspaceChangeHub {
    pub fn new(workspace_root: PathBuf) -> Self {
        Self {
            workspace_root,
            revision: Arc::new(AtomicU64::new(1)),
            last_poll_ms: Arc::new(AtomicU64::new(now_ms())),
            running: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn bump(&self) -> u64 {
        self.revision.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn poll_since(&self, since_revision: Option<u64>) -> (u64, bool) {
        self.last_poll_ms.store(now_ms(), Ordering::Relaxed);
        self.ensure_watcher();
        let rev = self.revision.load(Ordering::SeqCst);
        let changed = since_revision.is_some_and(|s| s != rev);
        (rev, changed)
    }

    fn ensure_watcher(&self) {
        if self
            .running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let db_path = self.workspace_root.join("tearoom.sqlite");
        let revision = Arc::clone(&self.revision);
        let last_poll_ms = Arc::clone(&self.last_poll_ms);
        let running = Arc::clone(&self.running);
        tokio::spawn(async move {
            let mut watcher = DbWatcher::new();
            let mut interval = tokio::time::interval(WATCH_INTERVAL);
            loop {
                interval.tick().await;
                let idle = now_ms().saturating_sub(last_poll_ms.load(Ordering::Relaxed));
                if idle >= IDLE_STOP_MS {
                    running.store(false, Ordering::SeqCst);
                    // Re-check in case a poll raced right as we cleared `running`.
                    let raced_idle = now_ms().saturating_sub(last_poll_ms.load(Ordering::Relaxed));
                    if raced_idle >= IDLE_STOP_MS
                        || running
                            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                            .is_err()
                    {
                        break;
                    }
                }
                if watcher.poll_changed(&db_path) {
                    revision.fetch_add(1, Ordering::SeqCst);
                }
            }
        });
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn open_readonly(path: &Path) -> Option<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags).ok()?;
    let _ = conn.busy_timeout(Duration::from_millis(500));
    Some(conn)
}

#[cfg(unix)]
fn file_inode(path: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).map(|m| m.ino()).unwrap_or(0)
}

#[cfg(not(unix))]
fn file_inode(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}
