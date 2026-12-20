//! Remote WebSocket terminal viewer bridging a paired server's `/ws/terminal` to Tauri Channel.
use super::client::HostRuntime;
use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Arc, Mutex};
use tauri::ipc::Channel;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

enum Outgoing {
    Binary(Vec<u8>),
    Text(String),
    Close,
}

#[derive(Default)]
pub struct RemoteTerminalState {
    viewer: Mutex<Viewer>,
}

#[derive(Default)]
struct Viewer {
    generation: u32,
    active: Option<(u32, mpsc::UnboundedSender<Outgoing>)>,
}

impl RemoteTerminalState {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Viewer> {
        self.viewer.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn begin(&self) -> Result<u32> {
        let mut viewer = self.lock();
        viewer.generation = viewer
            .generation
            .checked_add(1)
            .context("remote terminal viewer IDs exhausted")?;
        Ok(viewer.generation)
    }

    fn replace(&self, generation: u32, tx: mpsc::UnboundedSender<Outgoing>) -> Result<()> {
        let mut viewer = self.lock();
        if generation != viewer.generation {
            let _ = tx.send(Outgoing::Close);
            bail!("a newer remote terminal viewer replaced this request");
        }
        if let Some((_, old)) = viewer.active.replace((generation, tx)) {
            let _ = old.send(Outgoing::Close);
        }
        Ok(())
    }

    pub fn write(&self, session: u32, data_b64: &str) -> Result<()> {
        let bytes = STANDARD
            .decode(data_b64)
            .context("invalid terminal input encoding")?;
        if let Some(tx) = self.sender(session) {
            let _ = tx.send(Outgoing::Binary(bytes));
        }
        Ok(())
    }

    pub fn resize(&self, session: u32, cols: u16, rows: u16) {
        if let Some(tx) = self.sender(session) {
            let _ = tx.send(Outgoing::Text(
                json!({ "t": "resize", "cols": cols, "rows": rows }).to_string(),
            ));
        }
    }

    pub fn detach(&self, session: u32) {
        let mut viewer = self.lock();
        if viewer.active.as_ref().is_some_and(|(id, _)| *id == session) {
            if let Some((_, tx)) = viewer.active.take() {
                let _ = tx.send(Outgoing::Close);
            }
        }
    }

    fn sender(&self, session: u32) -> Option<mpsc::UnboundedSender<Outgoing>> {
        self.lock()
            .active
            .as_ref()
            .filter(|(id, _)| *id == session)
            .map(|(_, tx)| tx.clone())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn attach(
        self: &Arc<Self>,
        root: &Path,
        runtime: &HostRuntime,
        workspace_id: &str,
        attach_frame: Value,
        on: Channel<Value>,
    ) -> Result<Value> {
        let generation = self.begin()?;
        let (host, connection) = runtime.ensure_verified(root, workspace_id).await?;
        let ticket_url = format!("{}/api/ws-ticket", host.origin);
        let resp = runtime
            .http()
            .post(&ticket_url)
            .bearer_auth(&host.token)
            .header("X-Tearoom-Workspace-Id", workspace_id)
            .send()
            .await
            .map_err(|err| {
                let _ = runtime.clear_continuity(workspace_id, &connection);
                anyhow::anyhow!("Request WS ticket from {}: {err}", host.origin)
            })?;
        let status = resp.status();
        let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));
        runtime.check_status(
            workspace_id,
            &connection,
            &host.origin,
            status,
            &body,
            "Could not open remote terminal.",
        )?;
        let ticket = body["ticket"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context("Remote server returned an empty WS ticket.")?;

        let ws_origin = host
            .origin
            .replacen("https://", "wss://", 1)
            .replacen("http://", "ws://", 1);
        let ws_url = format!("{ws_origin}/ws/terminal?ticket={ticket}");
        let (ws_stream, _) = tokio_tungstenite::connect_async(&ws_url)
            .await
            .with_context(|| format!("Connect remote terminal at {ws_origin}"))?;
        let (mut sink, mut stream) = ws_stream.split();
        sink.send(Message::Text(attach_frame.to_string().into()))
            .await
            .context("send remote attach frame")?;

        let (tx, mut rx) = mpsc::unbounded_channel::<Outgoing>();
        self.replace(generation, tx)?;

        let writer = tokio::spawn(async move {
            while let Some(msg) = rx.recv().await {
                match msg {
                    Outgoing::Binary(bytes) => {
                        if sink.send(Message::Binary(bytes.into())).await.is_err() {
                            break;
                        }
                    }
                    Outgoing::Text(text) => {
                        if sink.send(Message::Text(text.into())).await.is_err() {
                            break;
                        }
                    }
                    Outgoing::Close => {
                        let _ = sink.send(Message::Close(None)).await;
                        break;
                    }
                }
            }
        });

        let state_ref = Arc::clone(self);
        tokio::spawn(async move {
            let mut closed_reason: Option<String> = None;
            while let Some(frame) = stream.next().await {
                match frame {
                    Ok(Message::Binary(bytes)) => {
                        let _ = on.send(json!({ "t": "data", "d": STANDARD.encode(&bytes) }));
                    }
                    Ok(Message::Text(text)) => {
                        if let Ok(val) = serde_json::from_str::<Value>(&text) {
                            if val["t"].as_str() == Some("close") {
                                closed_reason =
                                    Some(val["reason"].as_str().unwrap_or("Detached").to_owned());
                                break;
                            }
                        }
                    }
                    Ok(Message::Close(frame)) => {
                        if let Some(reason) = frame
                            .map(|f| f.reason.to_string())
                            .filter(|r| !r.is_empty())
                        {
                            closed_reason = Some(reason);
                        }
                        break;
                    }
                    Err(err) => {
                        closed_reason = Some(format!("Remote terminal disconnected: {err}"));
                        break;
                    }
                    _ => {}
                }
            }
            writer.abort();
            state_ref.detach(generation);
            let _ = on.send(json!({
                "t": "close",
                "reason": closed_reason.unwrap_or_else(|| "Detached".into())
            }));
        });

        Ok(json!({ "session": generation }))
    }
}
