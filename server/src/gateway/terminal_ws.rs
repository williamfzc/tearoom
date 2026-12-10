//! Dedicated per-connection WebSocket bridge over `hc` `PanelStream`.
use super::auth::{api_error, GatewayState};
use crate::workspace::terminal_target::{Target, WakeTarget};
use anyhow::{Context, Result};
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use tearoom::hc::attach::{attach, PanelEvent, PanelStream};
use tearoom::hc::HcClient;
use tokio::sync::mpsc;

#[derive(Deserialize)]
pub struct TicketQuery {
    pub ticket: String,
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "camelCase")]
enum ClientFrame {
    Attach {
        project: Option<String>,
        task: Option<String>,
        bot: Option<String>,
        worker: Option<String>,
        wake: Option<WakeTarget>,
        cols: u16,
        rows: u16,
    },
    Resize {
        cols: u16,
        rows: u16,
    },
    Focus {
        focused: bool,
    },
}

struct DetachGuard(Arc<PanelStream>);

impl Drop for DetachGuard {
    fn drop(&mut self) {
        self.0.detach();
    }
}

pub async fn terminal_ws(
    State(state): State<GatewayState>,
    Query(query): Query<TicketQuery>,
    ws: WebSocketUpgrade,
) -> Result<Response, super::auth::ApiError> {
    let Some(device_id) = state.consume_ws_ticket(&query.ticket) else {
        return Err(api_error(
            StatusCode::UNAUTHORIZED,
            "invalid or expired terminal ticket",
        ));
    };
    Ok(ws.on_upgrade(move |socket| serve_socket(state, device_id, socket)))
}

async fn serve_socket(state: GatewayState, device_id: String, mut socket: WebSocket) {
    let Ok(Some(Ok(Message::Text(first)))) =
        tokio::time::timeout(Duration::from_secs(5), socket.next()).await
    else {
        let _ = send_close_msg(&mut socket, "timed out waiting for attach frame").await;
        return;
    };
    let Ok(ClientFrame::Attach {
        project,
        task,
        bot,
        worker,
        wake,
        cols,
        rows,
    }) = serde_json::from_str::<ClientFrame>(&first)
    else {
        let _ = send_close_msg(&mut socket, "invalid attach frame").await;
        return;
    };

    let (ev_tx, mut ev_rx) = mpsc::channel::<PanelEvent>(256);
    let attached = tokio::task::spawn_blocking(move || -> Result<(String, PanelStream)> {
        let target = Target::resolve(
            project.as_deref(),
            task.as_deref(),
            bot.as_deref(),
            worker.as_deref(),
            wake,
        )?;
        let client = HcClient::from_env()?;
        let terminal = target.live(&client)?.context("terminal is not running")?;
        let address = terminal["address"]
            .as_str()
            .context("terminal address missing")?;
        let stream = attach(client.socket(), address, cols, rows, 1000, move |event| {
            let _ = ev_tx.blocking_send(event);
        })?;
        let _ = stream.focus(true);
        Ok((target.name, stream))
    })
    .await;

    let (panel_name, stream) = match attached {
        Ok(Ok(pair)) => pair,
        Ok(Err(error)) => {
            let _ = send_close_msg(&mut socket, &format!("{error:#}")).await;
            return;
        }
        Err(error) => {
            let _ = send_close_msg(&mut socket, &error.to_string()).await;
            return;
        }
    };

    let stream = Arc::new(stream);
    let _guard = DetachGuard(Arc::clone(&stream));
    let attached_msg = json!({ "t": "attached", "panel": panel_name }).to_string();
    if socket
        .send(Message::Text(attached_msg.into()))
        .await
        .is_err()
    {
        return;
    }

    let mut auth_check = tokio::time::interval(Duration::from_secs(2));
    loop {
        tokio::select! {
            outbound = ev_rx.recv() => {
                match outbound {
                    Some(PanelEvent::Data(bytes)) => {
                        if socket.send(Message::Binary(bytes.into())).await.is_err() {
                            break;
                        }
                    }
                    Some(PanelEvent::Closed(reason)) => {
                        let _ = send_close_msg(&mut socket, &reason).await;
                        break;
                    }
                    None => break,
                }
            }
            inbound = socket.next() => {
                match inbound {
                    Some(Ok(Message::Binary(bytes))) => {
                        let s = Arc::clone(&stream);
                        let _ = tokio::task::spawn_blocking(move || s.write(&bytes)).await;
                    }
                    Some(Ok(Message::Text(text))) => {
                        match serde_json::from_str::<ClientFrame>(&text) {
                            Ok(ClientFrame::Resize { cols, rows }) => {
                                let s = Arc::clone(&stream);
                                let _ = tokio::task::spawn_blocking(move || s.resize(cols, rows)).await;
                            }
                            Ok(ClientFrame::Focus { focused }) => {
                                let s = Arc::clone(&stream);
                                let _ = tokio::task::spawn_blocking(move || s.focus(focused)).await;
                            }
                            _ => {}
                        }
                    }
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    Some(Ok(_)) => {}
                }
            }
            _ = auth_check.tick() => {
                if !state.pairings.is_device_active(&device_id).unwrap_or(false) {
                    let _ = socket.send(Message::Close(Some(CloseFrame {
                        code: 4001,
                        reason: "Device revoked".into(),
                    }))).await;
                    break;
                }
            }
        }
    }
}

async fn send_close_msg(socket: &mut WebSocket, reason: &str) -> Result<(), axum::Error> {
    let payload = json!({ "t": "close", "reason": reason }).to_string();
    socket.send(Message::Text(payload.into())).await
}
