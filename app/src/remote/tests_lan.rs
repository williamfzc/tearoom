//! Tests LAN origin and local cookie pairing.
use super::{tests::call, *};
use axum::http::StatusCode;
use serde_json::json;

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
    state.stop();
    assert_eq!(
        call(app, "/api/session", host, None, None, Some(cookie))
            .await
            .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}
