//! Concurrent health responses must preserve the host continuity guard.
//! Exercises response ordering at the HTTP boundary.
use super::client::HostRuntime;
use serde_json::json;
use std::sync::Arc;

#[tokio::test]
async fn a_late_healthy_response_cannot_clear_a_mismatch() {
    use axum::{
        routing::{get, post},
        Json, Router,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::sync::{mpsc, watch};

    let root = tempfile::tempdir().unwrap();
    let (entered_tx, mut entered_rx) = mpsc::unbounded_channel();
    let (release_tx, release_rx) = watch::channel(false);
    let count = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route(
            "/api/pair",
            post(|| async {
                Json(json!({"deviceId":"device","token":"token","workspaceId":"home"}))
            }),
        )
        .route(
            "/api/session",
            get(move || {
                let count = Arc::clone(&count);
                let entered = entered_tx.clone();
                let mut release = release_rx.clone();
                async move {
                    if count.fetch_add(1, Ordering::SeqCst) == 0 {
                        entered.send(()).unwrap();
                        while !*release.borrow() {
                            release.changed().await.unwrap();
                        }
                        Json(json!({"paired":true,"workspaceId":"home"}))
                    } else {
                        Json(json!({"paired":true,"workspaceId":"replacement"}))
                    }
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let runtime = Arc::new(HostRuntime::new());
    runtime
        .pair(root.path(), &format!("{origin}/#invite=token"), None)
        .await
        .unwrap();
    let first_runtime = Arc::clone(&runtime);
    let first_root = root.path().to_owned();
    let first = tokio::spawn(async move { first_runtime.check(&first_root, "home").await });
    tokio::time::timeout(std::time::Duration::from_secs(5), entered_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        runtime.check(root.path(), "home").await.unwrap().status,
        "mismatch"
    );
    release_tx.send(true).unwrap();
    assert_eq!(first.await.unwrap().unwrap().status, "mismatch");
    assert!(runtime.ensure_verified(root.path(), "home").await.is_err());
    server.abort();
}
