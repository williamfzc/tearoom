//! SSE change doorbell (`GET /api/events`) and cross-process SQLite/`hc` watcher.
use super::auth::{AuthDevice, GatewayState};
use crate::workspace::blocked_panels::panel_fingerprint;
use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::Extension;
use futures_util::{Stream, StreamExt};
use rusqlite::{Connection, OpenFlags};
use serde_json::json;
use std::convert::Infallible;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;

struct DbWatcher {
    conn: Option<(u64, Connection)>,
    last_data_version: Option<i64>,
    last_panel_fp: u64,
}

impl DbWatcher {
    fn new() -> Self {
        Self {
            conn: None,
            last_data_version: None,
            last_panel_fp: panel_fingerprint(),
        }
    }

    fn poll_changed(&mut self, db_path: &Path) -> bool {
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

pub fn spawn_change_watcher(state: GatewayState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let db_path = state.workspace_root.join("tearoom.sqlite");
        let mut watcher = DbWatcher::new();
        let mut interval = tokio::time::interval(Duration::from_millis(500));
        loop {
            interval.tick().await;
            let changed = watcher.poll_changed(&db_path);
            if changed {
                let rev = state.revision.fetch_add(1, Ordering::SeqCst) + 1;
                let _ = state.events_tx.send(rev);
            }
        }
    })
}

pub async fn sse_events(
    State(state): State<GatewayState>,
    Extension(AuthDevice(device_id)): Extension<AuthDevice>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let auth_state = state.clone();
    desktop_sse_events(state, move || {
        auth_state
            .pairings
            .is_device_active(&device_id)
            .unwrap_or(false)
    })
}

/// Subscribe with the caller's session check; logout must invalidate that exact session.
pub fn desktop_sse_events(
    state: GatewayState,
    is_active: impl Fn() -> bool + Send + 'static,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let mut draining = state.draining.subscribe();
    let stream = async_stream(state, is_active).take_until(async move {
        let _ = draining.wait_for(|stop| *stop).await;
    });
    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(20))
            .text("keepalive"),
    )
}

impl GatewayState {
    /// End long-lived HTTP responses before Axum waits for connections to drain.
    pub fn drain_events(&self) {
        self.draining.send_replace(true);
    }
}

fn async_stream(
    state: GatewayState,
    is_active: impl Fn() -> bool + Send + 'static,
) -> impl Stream<Item = Result<Event, Infallible>> {
    let mut rx = state.events_tx.subscribe();
    let initial = state.revision.load(Ordering::SeqCst);
    let (tx, out) = tokio::sync::mpsc::channel(16);
    tokio::spawn(async move {
        if !is_active() || tx.send(Ok(change_event(initial))).await.is_err() {
            return;
        }
        let mut check = tokio::time::interval(Duration::from_secs(5));
        loop {
            tokio::select! {
                _ = tx.closed() => break,
                msg = rx.recv() => {
                    match msg {
                        Ok(rev) => {
                            if !is_active() { break; }
                            if tx.send(Ok(change_event(rev))).await.is_err() { break; }
                        }
                        Err(RecvError::Lagged(_)) => {
                            if !is_active() { break; }
                            let rev = state.revision.load(Ordering::SeqCst);
                            if tx.send(Ok(change_event(rev))).await.is_err() { break; }
                        }
                        Err(RecvError::Closed) => break,
                    }
                }
                _ = check.tick() => {
                    if !is_active() {
                        break;
                    }
                }
            }
        }
    });
    ReceiverStream(out)
}

struct ReceiverStream(tokio::sync::mpsc::Receiver<Result<Event, Infallible>>);

impl Stream for ReceiverStream {
    type Item = Result<Event, Infallible>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        self.0.poll_recv(cx)
    }
}

fn change_event(revision: u64) -> Event {
    Event::default()
        .event("change")
        .data(json!({ "revision": revision }).to_string())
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
