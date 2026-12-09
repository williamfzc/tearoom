//! Tests the phone pairing and authorization boundary without opening a window.
use super::*;
use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use tower::ServiceExt;

async fn call(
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
    let app = http::router(state.clone());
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
        "/api/workspace",
        "phone.example",
        None,
        None,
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
    let (status, cookie, body) = send("/api/pair", json!({"token":token})).await;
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
    assert_eq!(
        call(
            app.clone(),
            "/api/session",
            "phone.example",
            None,
            None,
            Some(cookie)
        )
        .await
        .2["paired"],
        true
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
    state.stop();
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

#[test]
fn expired_or_canceled_invitations_are_refused() {
    let mut pairing = pairing::Pairing::new("https://phone.example").unwrap();
    let invitation = pairing.invite().unwrap();
    let token = invitation.url.split("#invite=").nth(1).unwrap();
    let late = Instant::now() + Duration::from_secs(600);
    assert!(pairing.redeem(token, late).is_err());
    let invitation = pairing.invite().unwrap();
    let token = invitation.url.split("#invite=").nth(1).unwrap();
    pairing.cancel();
    assert!(pairing.redeem(token, Instant::now()).is_err());
    assert!(pairing::Pairing::new("http://192.168.1.10:7761").is_err());
    assert!(pairing::Pairing::new("https://phone.example/subpath").is_err());
}

#[test]
fn a_finished_session_can_log_out_and_expires() {
    let mut pairing = Pairing::new("https://phone.example").unwrap();
    let offer = pairing.invite().unwrap();
    let token = offer.url.split("#invite=").nth(1).unwrap();
    let now = Instant::now();
    let session = pairing.redeem(token, now).unwrap();
    assert!(pairing.authorized(&session, now));
    assert!(!pairing.authorized(&session, now + pairing::SESSION_AGE));
    pairing.logout("another browser", now);
    assert!(pairing.connected(now));
    pairing.logout(&session, now);
    assert!(!pairing.authorized(&session, now));
}

#[tokio::test]
async fn lan_pairing_uses_the_private_address_and_rejects_other_hosts() {
    let state = RemoteState::default();
    let host = "192.168.10.20:32123";
    let origin = format!("http://{host}");
    let invitation =
        RemoteState::invite(&mut state.lock(), Pairing::lan(host.parse().unwrap())).unwrap();
    let token = invitation
        .url
        .strip_prefix(&format!("{origin}/#invite="))
        .unwrap();
    let app = http::router(state.clone());
    let send = |host| {
        call(
            app.clone(),
            "/api/pair",
            host,
            Some(&origin),
            Some(json!({"token":token})),
            None,
        )
    };
    assert_eq!(send("other.example").await.0, StatusCode::FORBIDDEN);
    let (status, cookie, _) = send(host).await;
    assert_eq!(status, StatusCode::OK);
    let cookie = cookie.unwrap();
    assert!(cookie.starts_with("tearoom_remote_local="));
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"));
    assert!(!cookie.contains("; Secure"));
    assert_eq!(send(host).await.0, StatusCode::UNAUTHORIZED);
    let cookie = cookie.split(';').next().unwrap();
    assert_eq!(
        call(app.clone(), "/api/session", host, None, None, Some(cookie))
            .await
            .2["paired"],
        true
    );
    state.stop();
    assert_eq!(
        call(app, "/api/session", host, None, None, Some(cookie))
            .await
            .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}
