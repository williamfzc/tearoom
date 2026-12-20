//! Tests LAN origin and local cookie pairing.
use super::{tests::call, *};
use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use serde_json::json;
use serde_json::Value;
use tower::ServiceExt;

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
    let store = state.lock().pairing.as_ref().unwrap().store();
    let root = tearoom::store::Store::workspace_root().unwrap();
    let app = http::router(state.clone(), gateway_state(&origin, store, root).unwrap());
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
    state.stop().unwrap();
    assert_eq!(
        call(app, "/api/session", host, None, None, Some(cookie))
            .await
            .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test]
async fn desktop_rpc_rejects_a_different_workspace_before_dispatch() {
    let dir = tempfile::tempdir().unwrap();
    let store = tearoom::store::Store::open_or_init(dir.path()).unwrap();
    let workspace_id = store.workspace_id().unwrap();
    drop(store);
    let state = RemoteState::default();
    state.lock().workspace_override = Some(dir.path().to_owned());
    let origin = "https://phone.example";
    let offer = RemoteState::invite(&mut state.lock(), Pairing::new(origin).unwrap()).unwrap();
    let token = offer.url.split("#invite=").nth(1).unwrap();
    let pairing_store = state.lock().pairing.as_ref().unwrap().store();
    let app = http::router(
        state.clone(),
        gateway_state(origin, pairing_store, dir.path().to_owned()).unwrap(),
    );
    let (_, cookie, _) = call(
        app.clone(),
        "/api/pair",
        "phone.example",
        Some(origin),
        Some(json!({"token": token})),
        None,
    )
    .await;
    let cookie = cookie.unwrap();
    let cookie = cookie.split(';').next().unwrap();
    for (expected, status) in [
        ("different", StatusCode::CONFLICT),
        (workspace_id.as_str(), StatusCode::BAD_REQUEST),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/rpc/project_detail")
                    .header(header::HOST, "phone.example")
                    .header(header::ORIGIN, origin)
                    .header(header::COOKIE, cookie)
                    .header("x-tearoom-workspace-id", expected)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        if status == StatusCode::CONFLICT {
            let body = to_bytes(response.into_body(), 4096).await.unwrap();
            let value: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(value["workspaceId"], workspace_id);
        }
    }
    state.stop().unwrap();
}
