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

    // Removing the host cleans up local storage and revokes the device on the server.
    runtime
        .remove(client_dir.path(), &expected_ws_id)
        .await
        .unwrap();
    assert!(list_hosts(client_dir.path()).unwrap().is_empty());

    server.abort();
}
