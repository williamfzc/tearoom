//! Axum router assembling pairing auth, RPC, SSE doorbell, WS terminals, and UI assets.
pub mod auth;
pub mod events;
pub mod pairing_store;
pub mod rpc;
mod rpc_args;
mod rpc_args_work;
mod rpc_work;
pub mod terminal_ws;
pub mod ui_assets;

use auth::{boundary, logout, pair, require_auth, session, ws_ticket, GatewayState};
use axum::extract::{DefaultBodyLimit, Path};
use axum::middleware;
use axum::routing::{get, post};
use axum::Router;

const DEFAULT_BODY_LIMIT: usize = 1024 * 1024;
const UPLOAD_BODY_LIMIT: usize = 16 * 1024 * 1024;

pub fn router(state: GatewayState) -> Router {
    let rpc_uploads = Router::new()
        .route(
            "/api/rpc/project_attachment_upload",
            post(|body| rpc::dispatch_upload(Path("project_attachment_upload".to_owned()), body)),
        )
        .route(
            "/api/rpc/task_attachment_upload",
            post(|body| rpc::dispatch_upload(Path("task_attachment_upload".to_owned()), body)),
        )
        .layer(DefaultBodyLimit::max(UPLOAD_BODY_LIMIT));

    let protected = Router::new()
        .merge(rpc_uploads)
        .route("/api/rpc/{command}", post(rpc::dispatch))
        .route("/api/events", get(events::sse_events))
        .route("/api/ws-ticket", post(ws_ticket))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_auth));

    Router::new()
        .merge(protected)
        .route("/", get(ui_assets::index))
        .route("/api/session", get(session))
        .route("/api/pair", post(pair))
        .route("/api/logout", post(logout))
        .route("/ws/terminal", get(terminal_ws::terminal_ws))
        .route("/{*path}", get(ui_assets::asset))
        .layer(DefaultBodyLimit::max(DEFAULT_BODY_LIMIT))
        .layer(middleware::from_fn_with_state(state.clone(), boundary))
        .with_state(state)
}
