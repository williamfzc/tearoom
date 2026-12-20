//! HTTP adapter for the phone browser. Only typed workspace routes cross this boundary.
use super::{pairing::SESSION_AGE, RemoteState};
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{extract::Request, Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Instant;
use tearoom::gateway::{self, auth::GatewayState};

const HTTPS_COOKIE: &str = "__Host-tearoom_remote";
const LOCAL_COOKIE: &str = "tearoom_remote_local";

type Error = (StatusCode, Json<Value>);

pub(super) fn router(state: RemoteState, gateway: GatewayState) -> Router {
    let events_state = gateway.clone();
    let protected = Router::new()
        .merge(gateway::desktop_rpc_routes())
        .route(
            "/api/events",
            get(
                move |State(state): State<RemoteState>, headers: HeaderMap| {
                    let gateway = events_state.clone();
                    async move {
                        let secret = {
                            let remote = state.lock();
                            remote
                                .pairing
                                .as_ref()
                                .and_then(|pairing| cookie(&headers, pairing.secure))
                                .map(str::to_owned)
                        };
                        gateway::events::desktop_sse_events(gateway, move || {
                            let remote = state.lock();
                            remote.pairing.as_ref().is_some_and(|pairing| {
                                secret.as_deref().is_some_and(|secret| {
                                    pairing.authorized(secret, Instant::now())
                                })
                            })
                        })
                    }
                },
            ),
        )
        .route_layer(middleware::from_fn_with_state(state.clone(), authenticated));

    Router::new()
        .merge(protected)
        .merge(gateway::ui_routes(gateway))
        .route("/api/session", get(session))
        .route("/api/pair", post(redeem))
        .route("/api/logout", post(logout))
        .layer(DefaultBodyLimit::max(1024 * 1024))
        .layer(middleware::from_fn_with_state(state.clone(), boundary))
        .with_state(state)
}

async fn boundary(State(state): State<RemoteState>, request: Request, next: Next) -> Response {
    let access = {
        let remote = state.lock();
        match &remote.pairing {
            None => Err(error(
                StatusCode::SERVICE_UNAVAILABLE,
                "Remote access is off.",
            )),
            Some(pairing) => {
                let host = request
                    .headers()
                    .get(header::HOST)
                    .and_then(|v| v.to_str().ok());
                let origin = request
                    .headers()
                    .get(header::ORIGIN)
                    .and_then(|v| v.to_str().ok());
                if host != Some(pairing.host.as_str())
                    || (!matches!(*request.method(), Method::GET | Method::HEAD)
                        && origin != Some(pairing.origin.as_str()))
                {
                    Err(error(
                        StatusCode::FORBIDDEN,
                        "This request came from a different address.",
                    ))
                } else {
                    Ok(())
                }
            }
        }
    };
    let mut response = match access {
        Ok(()) => next.run(request).await,
        Err(error) => error.into_response(),
    };
    let headers = response.headers_mut();
    for (name, value) in [
        ("cache-control", "no-store"),
        ("referrer-policy", "no-referrer"),
        ("x-content-type-options", "nosniff"),
        ("cross-origin-resource-policy", "same-origin"),
        ("content-security-policy", "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

async fn authenticated(State(state): State<RemoteState>, request: Request, next: Next) -> Response {
    if paired(&state, request.headers()) {
        if let Some(expected) = request
            .headers()
            .get("x-tearoom-workspace-id")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            let observed = local_workspace_id(&state).unwrap_or_default();
            if observed != expected {
                return (StatusCode::CONFLICT, Json(json!({
                    "error": format!("Workspace mismatch: server serves `{observed}` instead of `{expected}`."),
                    "workspaceId": observed,
                }))).into_response();
            }
        }
        next.run(request).await
    } else {
        error(
            StatusCode::UNAUTHORIZED,
            "Pair this browser from the desktop.",
        )
        .into_response()
    }
}

fn paired(state: &RemoteState, headers: &HeaderMap) -> bool {
    state.lock().pairing.as_ref().is_some_and(|pairing| {
        cookie(headers, pairing.secure)
            .is_some_and(|secret| pairing.authorized(secret, Instant::now()))
    })
}

async fn session(State(state): State<RemoteState>, headers: HeaderMap) -> Json<Value> {
    let is_paired = paired(&state, &headers);
    let workspace_id = is_paired.then(|| local_workspace_id(&state)).flatten();
    Json(json!({
        "paired": is_paired,
        "workspaceId": workspace_id,
        "mode": "remote",
        "host": state.lock().pairing.as_ref().map(|pairing| pairing.origin.clone()),
        "allowedCommands": gateway::DESKTOP_COMMANDS,
        "capabilities": { "openFiles": false, "localRemoteControl": false, "terminal": false, "setTaskWorkspace": false }
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InviteRequest {
    token: String,
    #[serde(default, rename = "label")]
    _label: Option<String>,
}

async fn redeem(
    State(state): State<RemoteState>,
    Json(request): Json<InviteRequest>,
) -> Result<Response, Error> {
    let mut remote = state.lock();
    let pairing = remote.pairing.as_mut().ok_or_else(off)?;
    let secret = pairing
        .redeem_with_label(&request.token, request._label.as_deref(), Instant::now())
        .map_err(denied)?;
    let secure = pairing.secure;
    drop(remote);
    Ok(set_cookie(
        true,
        &secret,
        SESSION_AGE.as_secs(),
        secure,
        local_workspace_id(&state),
    ))
}

async fn logout(State(state): State<RemoteState>, headers: HeaderMap) -> Result<Response, Error> {
    let mut remote = state.lock();
    let pairing = remote.pairing.as_mut().ok_or_else(off)?;
    if let Some(secret) = cookie(&headers, pairing.secure) {
        pairing
            .logout(secret, Instant::now())
            .map_err(|message| error(StatusCode::INTERNAL_SERVER_ERROR, message))?;
    }
    Ok(set_cookie(false, "", 0, pairing.secure, None))
}

fn denied(message: String) -> Error {
    error(StatusCode::UNAUTHORIZED, message)
}

fn off() -> Error {
    error(StatusCode::SERVICE_UNAVAILABLE, "Remote access is off.")
}

fn error(status: StatusCode, message: impl Into<String>) -> Error {
    (status, Json(json!({ "error": message.into() })))
}

fn cookie_name(secure: bool) -> &'static str {
    if secure {
        HTTPS_COOKIE
    } else {
        LOCAL_COOKIE
    }
}

fn cookie(headers: &HeaderMap, secure: bool) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|piece| piece.trim().split_once('='))
        .find_map(|(name, value)| (name == cookie_name(secure)).then_some(value))
}

fn local_workspace_id(state: &RemoteState) -> Option<String> {
    let root = state.lock().workspace_root().ok()?;
    tearoom::store::Store::workspace_id_at(&root)
}

fn set_cookie(
    paired: bool,
    value: &str,
    age: u64,
    secure: bool,
    workspace_id: Option<String>,
) -> Response {
    let name = cookie_name(secure);
    let secure = if secure { "; Secure" } else { "" };
    let cookie =
        format!("{name}={value}; Path=/; Max-Age={age}; HttpOnly; SameSite=Strict{secure}");
    (
        [(header::SET_COOKIE, cookie)],
        Json(json!({ "paired": paired, "workspaceId": workspace_id })),
    )
        .into_response()
}
