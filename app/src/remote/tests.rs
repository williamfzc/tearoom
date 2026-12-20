//! Tests the phone pairing and authorization boundary without opening a window.
use super::*;
use axum::body::{to_bytes, Body, HttpBody};
use axum::http::{header, Request, StatusCode};
use serde_json::{json, Value};
use std::pin::Pin;
use std::time::Duration;
use tower::ServiceExt;

pub(super) async fn call(
    app: axum::Router,
    uri: &str,
    host: &str,
    origin: Option<&str>,
    body: Option<Value>,
    cookie: Option<&str>,
) -> (StatusCode, Option<String>, Value) {
    let mut builder = Request::builder().uri(uri).header(header::HOST, host);
    let body = match body {
        Some(body) => {
            builder = builder
                .method("POST")
                .header(header::CONTENT_TYPE, "application/json");
            Body::from(body.to_string())
        }
        None => Body::empty(),
    };
    if let Some(origin) = origin {
        builder = builder.header(header::ORIGIN, origin);
    }
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let response = app.oneshot(builder.body(body).unwrap()).await.unwrap();
    let status = response.status();
    let cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .map(|value| value.to_str().unwrap().to_owned());
    let body = to_bytes(response.into_body(), 32 * 1024).await.unwrap();
    (
        status,
        cookie,
        serde_json::from_slice(&body).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn one_tap_invitation_pairs_once_and_revokes_access() {
    let state = RemoteState::default();
    let origin = "https://phone.example";
    let invitation = RemoteState::invite(&mut state.lock(), Pairing::new(origin).unwrap()).unwrap();
    let token = invitation.url.split("#invite=").nth(1).unwrap();
    let store = state.lock().pairing.as_ref().unwrap().store();
    let root = tearoom::store::Store::workspace_root().unwrap();
    let gateway = gateway_state(origin, store, root).unwrap();
    let app = http::router(state.clone(), gateway.clone());
    let send = |uri, body| {
        call(
            app.clone(),
            uri,
            "phone.example",
            Some(origin),
            Some(body),
            None,
        )
    };
    let (status, _, _) = call(
        app.clone(),
        "/api/rpc/project_detail",
        "phone.example",
        Some(origin),
        Some(json!({})),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = call(
        app.clone(),
        "/api/pair",
        "phone.example",
        Some("https://other.example"),
        Some(json!({"token":token})),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/pair")
                .header(header::HOST, "phone.example")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.headers()[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/html"));
    let html = String::from_utf8(
        to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    let script = html
        .split("src=\"./")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let asset = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/{script}"))
                .header(header::HOST, "phone.example")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(asset.status(), StatusCode::OK);
    assert!(!to_bytes(asset.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap()
        .is_empty());
    assert_eq!(
        call(
            app.clone(),
            "/api/events",
            "phone.example",
            None,
            None,
            None
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    let (status, cookie, body) = send("/api/pair", json!({"token":token, "label":"Phone"})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["paired"], true);
    let cookie = cookie.unwrap();
    assert!(
        cookie.contains("HttpOnly")
            && cookie.contains("Secure")
            && cookie.contains("SameSite=Strict")
    );
    let cookie = cookie.split(';').next().unwrap();
    assert_eq!(
        send("/api/pair", json!({"token":token})).await.0,
        StatusCode::UNAUTHORIZED
    );
    let session = call(
        app.clone(),
        "/api/session",
        "phone.example",
        None,
        None,
        Some(cookie),
    )
    .await
    .2;
    assert_eq!(session["paired"], true);
    assert_eq!(session["capabilities"]["terminal"], false);
    let commands = session["allowedCommands"].as_array().unwrap();
    assert!(commands.contains(&json!("task_note")));
    assert!(!commands.contains(&json!("bot_create")));
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/events")
                .header(header::HOST, "phone.example")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.headers()[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/event-stream"));
    let mut stream = response.into_body();
    let first = tokio::time::timeout(
        Duration::from_secs(2),
        std::future::poll_fn(|cx| Pin::new(&mut stream).poll_frame(cx)),
    )
    .await
    .unwrap()
    .unwrap()
    .unwrap()
    .into_data()
    .unwrap();
    assert!(String::from_utf8_lossy(&first).contains("event: change"));
    assert_eq!(
        call(
            app.clone(),
            "/api/rpc/agent_probe",
            "phone.example",
            Some(origin),
            Some(json!({})),
            Some(cookie)
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            app.clone(),
            "/api/rpc/project_detail",
            "phone.example",
            Some(origin),
            Some(json!({})),
            Some(cookie)
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            app.clone(),
            "/api/logout",
            "phone.example",
            Some(origin),
            Some(json!({})),
            Some(cookie)
        )
        .await
        .0,
        StatusCode::OK
    );
    let _ = gateway.events_tx.send(2);
    let closed = tokio::time::timeout(
        Duration::from_secs(2),
        std::future::poll_fn(|cx| Pin::new(&mut stream).poll_frame(cx)),
    )
    .await
    .unwrap();
    assert!(closed.is_none());
    assert_eq!(
        call(
            app.clone(),
            "/api/events",
            "phone.example",
            None,
            None,
            Some(cookie)
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            app.clone(),
            "/api/terminal",
            "phone.example",
            None,
            None,
            Some(cookie)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    state.stop().unwrap();
    assert_eq!(
        call(
            app,
            "/api/session",
            "phone.example",
            None,
            None,
            Some(cookie)
        )
        .await
        .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}
