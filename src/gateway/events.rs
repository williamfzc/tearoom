//! SSE change doorbell (`GET /api/events`) and cross-process SQLite/`hc` watcher.
use super::auth::{AuthDevice, GatewayState};
use crate::workspace::change_watcher::DbWatcher;
use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::Extension;
use futures_util::{Stream, StreamExt};
use serde_json::json;
use std::convert::Infallible;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;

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
