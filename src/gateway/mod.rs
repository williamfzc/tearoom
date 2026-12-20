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
// Base64 expands each three bytes to four. The remaining budget covers JSON metadata.
const UPLOAD_BODY_LIMIT: usize =
    crate::store::attachments::MAX_ATTACHMENT_BYTES.div_ceil(3) * 4 + DEFAULT_BODY_LIMIT;

fn upload_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(
            "/api/rpc/project_attachment_upload",
            post(|body| rpc::dispatch_upload(Path("project_attachment_upload".to_owned()), body)),
        )
        .route(
            "/api/rpc/task_attachment_upload",
            post(|body| rpc::dispatch_upload(Path("task_attachment_upload".to_owned()), body)),
        )
        .layer(DefaultBodyLimit::max(UPLOAD_BODY_LIMIT))
}

/// Shared by desktop HTTP dispatch and the paired browser's action controls.
/// Attachment uploads have dedicated routes outside this dispatcher.
pub const DESKTOP_COMMANDS: &[&str] = &[
    "workspace_snapshot",
    "theme_update",
    "available_agents",
    "bot_thread_create",
    "bot_thread_close",
    "project_create",
    "project_update",
    "project_delete",
    "project_restart",
    "project_new_session",
    "project_compact",
    "project_detail",
    "project_records",
    "project_send",
    "reset_knock",
    "queue_enqueue",
    "queue_update",
    "queue_cancel",
    "queue_send_now",
    "queue_steer_all",
    "queue_interrupt_and_send",
    "queue_resume",
    "task_create",
    "task_update",
    "task_status",
    "task_note",
    "task_delete",
    "task_detail",
    "task_records",
    "task_bot_restart",
    "task_bot_new_session",
    "worker_list",
    "worker_stop",
    "project_file_preview",
    "task_file_preview",
    "link_preview",
    "panel_info",
    "runtime_status",
    "runtime_cleanup_orphan",
    "runtime_cleanup_finished",
    "wake_show",
    "wake_pause",
    "wake_resume",
    "wake_trigger",
    "wake_cancel",
];

/// Shared desktop RPC routes. The caller must apply its own authentication and boundary.
pub fn desktop_rpc_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    upload_routes().route("/api/rpc/{command}", post(rpc::desktop_dispatch))
}

/// Serve the same bundle as the headless gateway under the caller's boundary.
pub fn ui_routes<S: Clone + Send + Sync + 'static>(state: GatewayState) -> Router<S> {
    Router::new()
        .route("/", get(ui_assets::index))
        .route("/pair", get(ui_assets::index))
        .route("/{*path}", get(ui_assets::asset))
        .with_state(state)
}

pub fn router(state: GatewayState) -> Router {
    let protected = upload_routes()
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
