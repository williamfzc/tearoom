//! HTTP/WS authentication, CSRF boundary, pairing endpoints, and WS tickets.
use super::pairing_store::PairingStore;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;
use url::Url;

const HTTPS_COOKIE: &str = "__Host-tearoom_session";
const HTTP_COOKIE: &str = "tearoom_session";
const WS_TICKET_TTL: Duration = Duration::from_secs(30);
const DEVICE_COOKIE_AGE_SECS: u64 = 365 * 24 * 60 * 60;
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' data: blob:; font-src 'self' data:; connect-src 'self' ws: wss:; form-action 'self'; frame-ancestors 'none'; base-uri 'none'";

pub type ApiError = (StatusCode, Json<Value>);
pub type ApiResult = Result<Json<Value>, ApiError>;

#[derive(Clone, Debug)]
pub struct AuthDevice(pub String);

pub struct WsTicket {
    pub device_id: String,
    pub expires_at: Instant,
}

#[derive(Clone)]
pub struct GatewayState {
    pub pairings: Arc<PairingStore>,
    pub workspace_root: PathBuf,
    pub advertise: String,
    pub allowed_hosts: Vec<String>,
    pub allowed_origins: Vec<String>,
    pub secure_cookie: bool,
    cookie_name: String,
    pub ws_tickets: Arc<Mutex<HashMap<[u8; 32], WsTicket>>>,
    pub events_tx: broadcast::Sender<u64>,
    pub revision: Arc<AtomicU64>,
    pub ui_dir: Option<PathBuf>,
}

impl GatewayState {
    pub fn new(
        pairings: Arc<PairingStore>,
        workspace_root: PathBuf,
        advertise: &str,
        bind_loopback_port: Option<u16>,
        ui_dir: Option<PathBuf>,
    ) -> anyhow::Result<Self> {
        let url = Url::parse(advertise.trim())?;
        let origin = url.origin().ascii_serialization();
        let (_, host) = origin
            .split_once("://")
            .ok_or_else(|| anyhow::anyhow!("invalid advertise origin"))?;
        let mut allowed_hosts = vec![host.to_owned()];
        let mut allowed_origins = vec![origin.clone()];
        if let Some(port) = bind_loopback_port {
            for local in [format!("localhost:{port}"), format!("127.0.0.1:{port}")] {
                if !allowed_hosts.contains(&local) {
                    allowed_hosts.push(local.clone());
                }
                let local_origin = format!("http://{local}");
                if !allowed_origins.contains(&local_origin) {
                    allowed_origins.push(local_origin);
                }
            }
        }
        let (events_tx, _) = broadcast::channel(64);
        Ok(Self {
            pairings,
            workspace_root,
            advertise: origin,
            allowed_hosts,
            allowed_origins,
            secure_cookie: url.scheme() == "https",
            cookie_name: cookie_name(&url),
            ws_tickets: Arc::new(Mutex::new(HashMap::new())),
            events_tx,
            revision: Arc::new(AtomicU64::new(1)),
            ui_dir,
        })
    }

    pub fn issue_ws_ticket(&self, device_id: String) -> Result<String, ApiError> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "could not issue ws ticket",
            )
        })?;
        let raw = URL_SAFE_NO_PAD.encode(bytes);
        let hash: [u8; 32] = Sha256::digest(raw.as_bytes()).into();
        let now = Instant::now();
        let mut guard = self.ws_tickets.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, ticket| now < ticket.expires_at);
        guard.insert(
            hash,
            WsTicket {
                device_id,
                expires_at: now + WS_TICKET_TTL,
            },
        );
        Ok(raw)
    }

    pub fn workspace_id(&self) -> Option<String> {
        crate::store::Store::workspace_id_at(&self.workspace_root)
    }

    pub fn consume_ws_ticket(&self, raw: &str) -> Option<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let hash: [u8; 32] = Sha256::digest(trimmed.as_bytes()).into();
        let now = Instant::now();
        let mut guard = self.ws_tickets.lock().unwrap_or_else(|e| e.into_inner());
        let ticket = guard.remove(&hash)?;
        guard.retain(|_, entry| now < entry.expires_at);
        (now < ticket.expires_at).then_some(ticket.device_id)
    }
}

pub async fn boundary(State(state): State<GatewayState>, request: Request, next: Next) -> Response {
    let hdr = request.headers();
    let host = hdr.get(header::HOST).and_then(|v| v.to_str().ok());
    let origin = hdr.get(header::ORIGIN).and_then(|v| v.to_str().ok());
    let host_ok = host.is_some_and(|h| state.allowed_hosts.iter().any(|allowed| allowed == h));
    let csrf_ok = matches!(request.method(), &Method::GET | &Method::HEAD)
        || bearer_token(hdr).is_some()
        || origin.is_some_and(|o| state.allowed_origins.iter().any(|allowed| allowed == o));

    let mut response = if !host_ok || !csrf_ok {
        api_error(
            StatusCode::FORBIDDEN,
            "Request host or origin does not match this Tearoom server.",
        )
        .into_response()
    } else {
        next.run(request).await
    };

    let headers = response.headers_mut();
    for (name, value) in [
        ("cache-control", "no-store"),
        ("referrer-policy", "no-referrer"),
        ("x-content-type-options", "nosniff"),
        ("cross-origin-resource-policy", "same-origin"),
        ("content-security-policy", CSP),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

pub async fn require_auth(
    State(state): State<GatewayState>,
    mut request: Request,
    next: Next,
) -> Response {
    match authenticate_headers(&state, request.headers()) {
        Some(device_id) => {
            request.extensions_mut().insert(AuthDevice(device_id));
            next.run(request).await
        }
        None => api_error(
            StatusCode::UNAUTHORIZED,
            "Pair this client with `tearoom server pair` first.",
        )
        .into_response(),
    }
}

pub fn authenticate_headers(state: &GatewayState, headers: &HeaderMap) -> Option<String> {
    let token = bearer_token(headers).or_else(|| cookie_token(headers, &state.cookie_name))?;
    state.pairings.authenticate(token).ok().flatten()
}

pub async fn session(State(state): State<GatewayState>, headers: HeaderMap) -> Json<Value> {
    let device_id = authenticate_headers(&state, &headers);
    let workspace_id = device_id.as_ref().and_then(|_| state.workspace_id());
    Json(json!({
        "paired": device_id.is_some(), "deviceId": device_id, "workspaceId": workspace_id,
        "host": state.advertise, "mode": "remote",
        "capabilities": { "openFiles": false, "localRemoteControl": false, "terminal": true }
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PairRequest {
    pub token: String,
    pub label: Option<String>,
    pub mode: Option<String>,
}

pub async fn pair(
    State(state): State<GatewayState>,
    Json(req): Json<PairRequest>,
) -> Result<Response, ApiError> {
    let (device_id, device_token) = state
        .pairings
        .redeem_invite(&req.token, req.label.as_deref())
        .map_err(|e| api_error(StatusCode::UNAUTHORIZED, e.to_string()))?;
    if req.mode.as_deref() == Some("token") {
        let body = json!({
            "paired": true, "deviceId": device_id,
            "workspaceId": state.workspace_id(), "token": device_token
        });
        return Ok(Json(body).into_response());
    }
    let age = DEVICE_COOKIE_AGE_SECS;
    Ok(set_cookie_response(
        true,
        Some(&device_id),
        &device_token,
        age,
        &state,
    ))
}

pub async fn logout(State(state): State<GatewayState>, headers: HeaderMap) -> Response {
    if let Some(device_id) = authenticate_headers(&state, &headers) {
        let _ = state.pairings.revoke_device(&device_id);
    }
    set_cookie_response(false, None, "", 0, &state)
}

pub async fn ws_ticket(
    State(state): State<GatewayState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let device_id = authenticate_headers(&state, &headers)
        .ok_or_else(|| api_error(StatusCode::UNAUTHORIZED, "Authentication required."))?;
    let ticket = state.issue_ws_ticket(device_id)?;
    Ok(Json(
        json!({ "ticket": ticket, "expiresIn": WS_TICKET_TTL.as_secs() }),
    ))
}

pub fn api_error(status: StatusCode, message: impl Into<String>) -> ApiError {
    (status, Json(json!({ "error": message.into() })))
}

fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = raw.strip_prefix("Bearer ")?.trim();
    (!token.is_empty()).then_some(token)
}

// Cookies ignore ports. Keep the usual HTTP and HTTPS names for existing pairings.
fn cookie_name(url: &Url) -> String {
    let https = url.scheme() == "https";
    let base = if https { HTTPS_COOKIE } else { HTTP_COOKIE };
    match (https, url.port_or_known_default()) {
        (false, Some(7761)) | (true, Some(443)) | (_, None) => base.to_owned(),
        (_, Some(port)) => format!("{base}_{port}"),
    }
}

fn cookie_token<'a>(headers: &'a HeaderMap, target: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|piece| piece.trim().split_once('='))
        .find_map(|(name, value)| (name == target && !value.is_empty()).then_some(value))
}

fn set_cookie_response(
    paired: bool,
    device_id: Option<&str>,
    value: &str,
    age: u64,
    state: &GatewayState,
) -> Response {
    let name = &state.cookie_name;
    let secure_attr = if state.secure_cookie { "; Secure" } else { "" };
    let cookie =
        format!("{name}={value}; Path=/; Max-Age={age}; HttpOnly; SameSite=Strict{secure_attr}");
    let workspace_id = paired.then(|| state.workspace_id()).flatten();
    let body = json!({ "paired": paired, "deviceId": device_id, "workspaceId": workspace_id });
    ([(header::SET_COOKIE, cookie)], Json(body)).into_response()
}
