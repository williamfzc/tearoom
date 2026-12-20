//! Integration tests for desktop remote-host pairing, RPC proxying, and workspace_id continuity.
use super::client::HostRuntime;
use super::store::{list_hosts, parse_invite_url};
use serde_json::json;
use std::sync::Arc;
use tearoom::gateway::auth::GatewayState;
use tearoom::gateway::pairing_store::PairingStore;
use tearoom::gateway::router;
use tearoom::store::Store;

#[test]
fn parse_invite_extracts_origin_and_token() {
    let (origin, token) = parse_invite_url("http://100.64.0.10:7761/#invite=abc123_XYZ").unwrap();
    assert_eq!(origin, "http://100.64.0.10:7761");
    assert_eq!(token, "abc123_XYZ");
    assert!(parse_invite_url("ftp://example.com/#invite=x").is_err());
    assert!(parse_invite_url("http://100.64.0.10:7761/").is_err());
}

#[tokio::test]
async fn pair_rpc_and_block_writes_when_remote_workspace_is_replaced() {
    let server_dir = tempfile::tempdir().unwrap();
    let client_dir = tempfile::tempdir().unwrap();

    let server_store = Store::open_or_init(server_dir.path()).unwrap();
    let expected_ws_id = server_store.workspace_id().unwrap();
    drop(server_store);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let origin = format!("http://{addr}");
    let pairings = Arc::new(PairingStore::open(server_dir.path()).unwrap());
    let (_, invite_token, _) = pairings.create_invite("Laptop", 120).unwrap();
    let state = GatewayState::new(
        pairings.clone(),
        server_dir.path().to_owned(),
        &origin,
        Some(addr.port()),
        None,
    )
    .unwrap();
    let app = router(state);
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let runtime = HostRuntime::new();
    let invite_url = format!("{origin}/#invite={invite_token}");
    let summary = runtime
        .pair(client_dir.path(), &invite_url, Some("Devbox"))
        .await
        .unwrap();
    assert_eq!(summary.workspace_id, expected_ws_id);
    assert_eq!(summary.label, "Devbox");
    assert_eq!(summary.origin, origin);
    assert_eq!(list_hosts(client_dir.path()).unwrap().len(), 1);

    // Health check reports online with matching workspace_id.
    let health = runtime
        .check(client_dir.path(), &expected_ws_id)
        .await
        .unwrap();
    assert_eq!(health.status, "online");
    assert_eq!(
        health.observed_workspace_id.as_deref(),
        Some(expected_ws_id.as_str())
    );

    // Replace the server's Store at the exact same address WITHOUT calling check() first.
    // Even with Continuity::Verified cached in memory, direct rpc() must be blocked via 409.
    std::fs::remove_file(server_dir.path().join("tearoom.sqlite")).unwrap();
    let _ = std::fs::remove_file(server_dir.path().join("tearoom.sqlite-wal"));
    let _ = std::fs::remove_file(server_dir.path().join("tearoom.sqlite-shm"));
    let replacement = Store::open_or_init(server_dir.path()).unwrap();
    let new_ws_id = replacement.workspace_id().unwrap();
    assert_ne!(new_ws_id, expected_ws_id);
    drop(replacement);

    let blocked = runtime
        .rpc(
            client_dir.path(),
            &expected_ws_id,
            "project_create",
            json!({ "title": "must-not-land" }),
        )
        .await;
    assert!(
        blocked.is_err(),
        "direct write must be blocked on workspace mismatch"
    );
    assert!(blocked.unwrap_err().to_string().contains("Blocked:"));

    // Subsequent check() also confirms mismatch and observed replacement ID.
    let mismatch = runtime
        .check(client_dir.path(), &expected_ws_id)
        .await
        .unwrap();
    assert_eq!(mismatch.status, "mismatch");
    assert_eq!(
        mismatch.observed_workspace_id.as_deref(),
        Some(new_ws_id.as_str())
    );

    // A subsequent health check cannot clear a mismatch.
    let sticky = runtime
        .check(client_dir.path(), &expected_ws_id)
        .await
        .unwrap();
    assert_eq!(sticky.status, "mismatch");
    assert!(runtime
        .ensure_verified(client_dir.path(), &expected_ws_id)
        .await
        .is_err());

    // Removing the host cleans up local storage and revokes the device on the server.
    runtime
        .remove(client_dir.path(), &expected_ws_id)
        .await
        .unwrap();
    assert!(list_hosts(client_dir.path()).unwrap().is_empty());

    server.abort();
}

#[tokio::test]
async fn old_responses_cannot_block_a_repaired_host() {
    use axum::{
        http::StatusCode,
        routing::{get, post},
        Json, Router,
    };
    use tokio::sync::{mpsc, watch};

    let client_dir = tempfile::tempdir().unwrap();
    let (entered_tx, mut entered_rx) = mpsc::unbounded_channel();
    let (release_tx, release_rx) = watch::channel(false);
    let health_entered = entered_tx.clone();
    let health_release = release_rx.clone();
    let rpc_entered = entered_tx.clone();
    let rpc_release = release_rx.clone();
    let old = Router::new()
        .route(
            "/api/pair",
            post(|| async {
                Json(json!({"deviceId":"old-device","token":"old-token","workspaceId":"same-home"}))
            }),
        )
        .route(
            "/api/session",
            get(move || {
                let entered = health_entered.clone();
                let mut release = health_release.clone();
                async move {
                    entered.send(()).unwrap();
                    while !*release.borrow() {
                        release.changed().await.unwrap();
                    }
                    Json(json!({"paired":true,"workspaceId":"replacement"}))
                }
            }),
        )
        .route(
            "/api/rpc/project_create",
            post(move || {
                let entered = rpc_entered.clone();
                let mut release = rpc_release.clone();
                async move {
                    entered.send(()).unwrap();
                    while !*release.borrow() {
                        release.changed().await.unwrap();
                    }
                    (
                        StatusCode::CONFLICT,
                        Json(json!({"workspaceId":"replacement"})),
                    )
                }
            }),
        );
    let new = Router::new()
        .route(
            "/api/pair",
            post(|| async {
                Json(json!({"deviceId":"new-device","token":"new-token","workspaceId":"same-home"}))
            }),
        )
        .route(
            "/api/session",
            get(|| async { Json(json!({"paired":true,"workspaceId":"same-home"})) }),
        );
    let old_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let new_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let old_origin = format!("http://{}", old_listener.local_addr().unwrap());
    let new_origin = format!("http://{}", new_listener.local_addr().unwrap());
    let old_server = tokio::spawn(async move { axum::serve(old_listener, old).await.unwrap() });
    let new_server = tokio::spawn(async move { axum::serve(new_listener, new).await.unwrap() });
    let runtime = Arc::new(HostRuntime::new());
    runtime
        .pair(
            client_dir.path(),
            &format!("{old_origin}/#invite=old"),
            None,
        )
        .await
        .unwrap();
    let root = client_dir.path().to_owned();
    let health_runtime = Arc::clone(&runtime);
    let health_root = root.clone();
    let health = tokio::spawn(async move { health_runtime.check(&health_root, "same-home").await });
    let rpc_runtime = Arc::clone(&runtime);
    let rpc = tokio::spawn(async move {
        rpc_runtime
            .rpc(&root, "same-home", "project_create", json!({"title":"old"}))
            .await
    });
    for _ in 0..2 {
        tokio::time::timeout(std::time::Duration::from_secs(5), entered_rx.recv())
            .await
            .unwrap()
            .unwrap();
    }
    runtime
        .pair(
            client_dir.path(),
            &format!("{new_origin}/#invite=new"),
            None,
        )
        .await
        .unwrap();
    release_tx.send(true).unwrap();
    assert!(health.await.unwrap().is_err());
    assert!(rpc.await.unwrap().is_err());
    let (host, _) = runtime
        .ensure_verified(client_dir.path(), "same-home")
        .await
        .unwrap();
    assert_eq!(host.origin, new_origin);
    assert_eq!(
        runtime
            .check(client_dir.path(), "same-home")
            .await
            .unwrap()
            .status,
        "online"
    );
    old_server.abort();
    new_server.abort();
}
