//! HTTP adapter for the phone browser. Only typed workspace routes cross this boundary.
use super::{operations, pairing::SESSION_AGE, RemoteState};
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{extract::Request, Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Instant;

const HTTPS_COOKIE: &str = "__Host-tearoom_remote";
const LOCAL_COOKIE: &str = "tearoom_remote_local";

type Error = (StatusCode, Json<Value>);
type Api = Result<Json<Value>, Error>;

pub(super) fn router(state: RemoteState) -> Router {
    let workspace = Router::new()
        .route("/api/workspace", get(workspace))
        .route("/api/project/{id}", get(project))
        .route("/api/task/{id}", get(task))
        .route("/api/messages", post(message))
        .route("/api/notes", post(note))
        .route("/api/status", post(status))
        .route_layer(middleware::from_fn_with_state(state.clone(), authenticated));

    Router::new()
        .merge(workspace)
        .route(
            "/",
            get(|| async {
                asset(
                    "text/html; charset=utf-8",
                    include_str!("../../remote/index.html"),
                )
            }),
        )
        .route(
            "/app.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../../remote/app.js"),
                )
            }),
        )
        .route(
            "/style.css",
            get(|| async {
                asset(
                    "text/css; charset=utf-8",
                    include_str!("../../remote/style.css"),
                )
            }),
        )
        .route(
            "/api.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../../remote/api.js"),
                )
            }),
        )
        .route(
            "/view.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../../remote/view.js"),
                )
            }),
        )
        .route(
            "/icon.svg",
            get(|| async { asset("image/svg+xml", include_str!("../../icons/icon.svg")) }),
        )
        .route("/api/session", get(session))
        .route("/api/pair", post(redeem))
        .route("/api/logout", post(logout))
        .layer(DefaultBodyLimit::max(24 * 1024))
        .layer(middleware::from_fn_with_state(state.clone(), boundary))
        .with_state(state)
}

fn asset(content_type: &'static str, body: &'static str) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, content_type)], body)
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
                    || (request.method() == Method::POST && origin != Some(pairing.origin.as_str()))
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
        ("content-security-policy", "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

async fn authenticated(State(state): State<RemoteState>, request: Request, next: Next) -> Response {
    if paired(&state, request.headers()) {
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
    Json(json!({ "paired": paired(&state, &headers) }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InviteRequest {
    token: String,
}

async fn redeem(
    State(state): State<RemoteState>,
    Json(request): Json<InviteRequest>,
) -> Result<Response, Error> {
    let mut remote = state.lock();
    let pairing = remote.pairing.as_mut().ok_or_else(off)?;
    let secret = pairing
        .redeem(&request.token, Instant::now())
        .map_err(denied)?;
    Ok(set_cookie(
        true,
        &secret,
        SESSION_AGE.as_secs(),
        pairing.secure,
    ))
}

async fn logout(State(state): State<RemoteState>, headers: HeaderMap) -> Result<Response, Error> {
    let mut remote = state.lock();
    let pairing = remote.pairing.as_mut().ok_or_else(off)?;
    if let Some(secret) = cookie(&headers, pairing.secure) {
        pairing.logout(secret, Instant::now());
    }
    Ok(set_cookie(false, "", 0, pairing.secure))
}

async fn workspace() -> Api {
    result(operations::workspace().await)
}

async fn project(Path(id): Path<String>) -> Api {
    result(operations::project(id).await)
}

async fn task(Path(id): Path<String>) -> Api {
    result(operations::task(id).await)
}

async fn message(Json(input): Json<operations::Message>) -> Api {
    result(operations::message(input).await)
}

async fn note(Json(input): Json<operations::Note>) -> Api {
    result(operations::note(input).await)
}

async fn status(Json(input): Json<operations::Status>) -> Api {
    result(operations::status(input).await)
}

fn result(result: Result<Value, String>) -> Api {
    result
        .map(Json)
        .map_err(|message| error(StatusCode::BAD_REQUEST, message))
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

fn set_cookie(paired: bool, value: &str, age: u64, secure: bool) -> Response {
    let name = cookie_name(secure);
    let secure = if secure { "; Secure" } else { "" };
    let cookie =
        format!("{name}={value}; Path=/; Max-Age={age}; HttpOnly; SameSite=Strict{secure}");
    (
        [(header::SET_COOKIE, cookie)],
        Json(json!({ "paired": paired })),
    )
        .into_response()
}
