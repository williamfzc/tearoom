//! Integration tests for the headless HTTP, SSE, WS, and pairing gateway.
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::Arc;
use tearoom::gateway::auth::GatewayState;
use tearoom::gateway::events::spawn_change_watcher;
use tearoom::gateway::pairing_store::PairingStore;
use tearoom::gateway::router;
use tearoom::store::Store;
use tokio::sync::Mutex;
use tokio_tungstenite::tungstenite::Message;
use tower::ServiceExt;

static ENV_LOCK: Mutex<()> = Mutex::const_new(());

fn test_state(root: &std::path::Path) -> (GatewayState, Arc<PairingStore>) {
    let pairings = Arc::new(PairingStore::open(root).unwrap());
    let state = GatewayState::new(
        Arc::clone(&pairings),
        root.to_path_buf(),
        "http://127.0.0.1:7761",
        Some(7761),
        None,
    )
    .unwrap();
    (state, pairings)
}

async fn read_until_contains(stream: &mut tokio::net::TcpStream, needle: &str) -> String {
    let mut collected = String::new();
    let mut buf = [0u8; 4096];
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
    while !collected.contains(needle) {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(
            !remaining.is_zero(),
            "timed out waiting for {needle:?} in {collected:?}"
        );
        let n = tokio::time::timeout(remaining, tokio::io::AsyncReadExt::read(stream, &mut buf))
            .await
            .unwrap()
            .unwrap();
        assert!(
            n > 0,
            "unexpected EOF waiting for {needle:?} in {collected:?}"
        );
        collected.push_str(&String::from_utf8_lossy(&buf[..n]));
    }
    collected
}

async fn json_body(res: axum::response::Response) -> Value {
    let bytes = axum::body::to_bytes(res.into_body(), 1024 * 1024)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn invite_expiration_and_single_use_replay_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let store = PairingStore::open(dir.path()).unwrap();

    let (_, expired_token, _) = store.create_invite_at("old", 10, 1000).unwrap();
    assert!(store.redeem_invite_at(&expired_token, None, 1010).is_err());

    let (_, valid_token, _) = store.create_invite_at("mac", 120, 1000).unwrap();
    let (dev_id, raw_dev) = store
        .redeem_invite_at(&valid_token, Some("MacBook"), 1005)
        .unwrap();
    assert_eq!(
        store.authenticate_at(&raw_dev, 1006).unwrap(),
        Some(dev_id.clone())
    );
    assert!(store.redeem_invite_at(&valid_token, None, 1006).is_err());
    assert!(store.revoke_device(&dev_id).unwrap());
    assert_eq!(store.authenticate_at(&raw_dev, 1007).unwrap(), None);
}

#[tokio::test]
async fn browser_sessions_on_one_host_survive_pairing_and_logout_on_another_port() {
    let mut cookies = Vec::new();
    let mut apps = Vec::new();
    for port in [7761, 7762] {
        let host = format!("127.0.0.1:{port}");
        let origin = format!("http://{host}");
        let store = Arc::new(PairingStore::open_memory().unwrap());
        let (_, token, _) = store.create_invite("phone", 120).unwrap();
        let state = GatewayState::new(store, Default::default(), &origin, None, None).unwrap();
        let app = router(state);
        let res = app
            .clone()
            .oneshot(
                Request::post("/api/pair")
                    .header(header::HOST, &host)
                    .header(header::ORIGIN, &origin)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(json!({"token":token}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let cookie = res.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap();
        cookies.push(cookie.to_owned());
        apps.push((app, host, origin));
    }
    for (app, host, origin) in apps {
        let jar = cookies.join("; ");
        let session = app
            .clone()
            .oneshot(
                Request::get("/api/session")
                    .header(header::HOST, &host)
                    .header(header::COOKIE, &jar)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let info = json_body(session).await;
        assert_eq!(info["paired"], true);
        assert_eq!(info["capabilities"]["terminal"], true);
        let logout = app
            .oneshot(
                Request::post("/api/logout")
                    .header(header::HOST, host)
                    .header(header::ORIGIN, origin)
                    .header(header::COOKIE, &jar)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let cleared = logout.headers()[header::SET_COOKIE].to_str().unwrap();
        assert_eq!(
            cleared.split_once('=').unwrap().0,
            cookies.remove(0).split_once('=').unwrap().0
        );
    }
}

#[tokio::test]
async fn csrf_cookie_auth_revocation_and_desktop_command_refusal() {
    let _guard = ENV_LOCK.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let prev_home = std::env::var_os("TEAROOM_HOME");
    std::env::set_var("TEAROOM_HOME", dir.path());

    let (state, pairings) = test_state(dir.path());
    let app = router(state);

    // Wrong Host is refused.
    let bad_host = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/session")
                .header(header::HOST, "evil.example")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_host.status(), StatusCode::FORBIDDEN);

    // Unpaired RPC returns 401.
    let unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rpc/workspace_snapshot")
                .header(header::HOST, "127.0.0.1:7761")
                .header(header::ORIGIN, "http://127.0.0.1:7761")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    // Pair with wrong Origin is refused (CSRF).
    let (_, token, _) = pairings.create_invite("phone", 120).unwrap();
    let bad_origin = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/pair")
                .header(header::HOST, "127.0.0.1:7761")
                .header(header::ORIGIN, "https://attacker.invalid")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "token": token }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_origin.status(), StatusCode::FORBIDDEN);

    // Redeem with matching Origin -> cookie issued.
    let pair_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/pair")
                .header(header::HOST, "127.0.0.1:7761")
                .header(header::ORIGIN, "http://127.0.0.1:7761")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "token": token }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pair_res.status(), StatusCode::OK);
    let set_cookie = pair_res
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let cookie_pair = set_cookie.split(';').next().unwrap().to_owned();
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Strict"));

    // Replay same invite fails.
    let replay_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/pair")
                .header(header::HOST, "127.0.0.1:7761")
                .header(header::ORIGIN, "http://127.0.0.1:7761")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "token": token }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(replay_res.status(), StatusCode::UNAUTHORIZED);

    // RPC workspace_snapshot succeeds with cookie (even on uninitialized empty home).
    let snap = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rpc/workspace_snapshot")
                .header(header::HOST, "127.0.0.1:7761")
                .header(header::ORIGIN, "http://127.0.0.1:7761")
                .header(header::COOKIE, &cookie_pair)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(snap.status(), StatusCode::OK);
    assert_eq!(json_body(snap).await["initialized"], json!(false));

    // The browser sends Base64 JSON. The Store limit applies to decoded bytes.
    let store = Store::open_or_init(dir.path()).unwrap();
    let project = store.create_project("Uploads", &[]).unwrap();
    let limit = tearoom::store::attachments::MAX_ATTACHMENT_BYTES;
    for size in [limit, limit + 1] {
        let payload = json!({
            "project": project.id, "name": "example.bin", "mime": "application/octet-stream",
            "data": STANDARD.encode(vec![0; size])
        });
        let response = app
            .clone()
            .oneshot(
                Request::post("/api/rpc/project_attachment_upload")
                    .header(header::HOST, "127.0.0.1:7761")
                    .header(header::ORIGIN, "http://127.0.0.1:7761")
                    .header(header::COOKIE, &cookie_pair)
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        if size == limit {
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(json_body(response).await["size"], size);
        } else {
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
            assert!(json_body(response).await["error"]
                .as_str()
                .unwrap()
                .contains("exceeds"));
        }
    }

    // Desktop-only commands are refused.
    for cmd in ["project_files_open", "remote_start"] {
        let refused = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/rpc/{cmd}"))
                    .header(header::HOST, "127.0.0.1:7761")
                    .header(header::ORIGIN, "http://127.0.0.1:7761")
                    .header(header::COOKIE, &cookie_pair)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
    }

    // Logout revokes device immediately.
    let out = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/logout")
                .header(header::HOST, "127.0.0.1:7761")
                .header(header::ORIGIN, "http://127.0.0.1:7761")
                .header(header::COOKIE, &cookie_pair)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(out.status(), StatusCode::OK);

    let after_logout = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rpc/workspace_snapshot")
                .header(header::HOST, "127.0.0.1:7761")
                .header(header::ORIGIN, "http://127.0.0.1:7761")
                .header(header::COOKIE, &cookie_pair)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(after_logout.status(), StatusCode::UNAUTHORIZED);

    match prev_home {
        Some(v) => std::env::set_var("TEAROOM_HOME", v),
        None => std::env::remove_var("TEAROOM_HOME"),
    }
}

#[tokio::test]
async fn shutdown_drains_an_open_event_stream_without_client_disconnect() {
    let dir = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let pairings = Arc::new(PairingStore::open(dir.path()).unwrap());
    let state = GatewayState::new(
        pairings.clone(),
        dir.path().to_owned(),
        &format!("http://{addr}"),
        None,
        None,
    )
    .unwrap();
    let (_, invite, _) = pairings.create_invite("browser", 120).unwrap();
    let (_, token) = pairings.redeem_invite(&invite, None).unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        axum::serve(listener, router(state.clone()))
            .with_graceful_shutdown(async move {
                stopped.await.unwrap();
                state.drain_events();
            })
            .await
            .unwrap();
    });
    let mut client = tokio::net::TcpStream::connect(addr).await.unwrap();
    let request = format!(
        "GET /api/events HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\n\r\n"
    );
    tokio::io::AsyncWriteExt::write_all(&mut client, request.as_bytes())
        .await
        .unwrap();
    assert!(read_until_contains(&mut client, "event: change")
        .await
        .contains("event: change"));
    stop.send(()).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2), server)
        .await
        .expect("SSE kept the listener alive")
        .unwrap();
}

#[tokio::test]
async fn bearer_auth_ws_ticket_single_use_and_sse_revision_bump() {
    let dir = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let pairings = Arc::new(PairingStore::open(dir.path()).unwrap());
    let state = GatewayState::new(
        pairings.clone(),
        dir.path().to_owned(),
        &format!("http://{addr}"),
        None,
        None,
    )
    .unwrap();
    let watcher = spawn_change_watcher(state.clone());
    let app = router(state);
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    // Redeem invite in bearer token mode via HTTP.
    let (_, invite, _) = pairings.create_invite("desktop", 120).unwrap();
    let client_app_url = format!("http://{addr}");
    let (device_id, bearer) = pairings.redeem_invite(&invite, Some("Laptop")).unwrap();

    // Request WS ticket over live TCP server using Bearer header.
    let ticket_req = format!(
        "POST /api/ws-ticket HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {bearer}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    tokio::io::AsyncWriteExt::write_all(&mut stream, ticket_req.as_bytes())
        .await
        .unwrap();
    let mut resp = String::new();
    tokio::io::AsyncReadExt::read_to_string(&mut stream, &mut resp)
        .await
        .unwrap();
    let body_str = resp.split("\r\n\r\n").nth(1).unwrap();
    let ticket_json: Value = serde_json::from_str(body_str).unwrap();
    let ticket = ticket_json["ticket"].as_str().unwrap().to_owned();

    // Connect WebSocket once with valid ticket -> should upgrade and close cleanly on missing panel.
    let ws_url = format!("ws://{addr}/ws/terminal?ticket={ticket}");
    let (mut ws, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
    ws.send(Message::Text(
        json!({ "t": "attach", "project": "missing", "bot": "b", "cols": 80, "rows": 24 })
            .to_string()
            .into(),
    ))
    .await
    .unwrap();
    let reply = ws.next().await.unwrap().unwrap();
    assert!(matches!(reply, Message::Text(t) if t.contains("\"close\"")));
    // Standard WS CloseFrame follows the JSON close notice.
    let close_frame = ws.next().await.unwrap().unwrap();
    assert!(
        matches!(close_frame, Message::Close(Some(ref cf)) if u16::from(cf.code) == 1000),
        "expected standard CloseFrame 1000, got: {close_frame:?}"
    );

    // Replaying the same ticket must fail WS upgrade with 401.
    let replay = tokio_tungstenite::connect_async(&ws_url).await;
    assert!(replay.is_err());

    // Issue a fresh WS ticket, revoke the device BEFORE upgrade, and verify upgrade fails.
    let mut ticket_stream2 = tokio::net::TcpStream::connect(addr).await.unwrap();
    tokio::io::AsyncWriteExt::write_all(&mut ticket_stream2, ticket_req.as_bytes())
        .await
        .unwrap();
    let mut resp2 = String::new();
    tokio::io::AsyncReadExt::read_to_string(&mut ticket_stream2, &mut resp2)
        .await
        .unwrap();
    let pre_revoke_ticket = serde_json::from_str::<Value>(resp2.split("\r\n\r\n").nth(1).unwrap())
        .unwrap()["ticket"]
        .as_str()
        .unwrap()
        .to_owned();

    // Open SSE stream over TCP and verify initial revision + bump after SQLite write.
    let mut sse_stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let sse_req = format!(
        "GET /api/events HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {bearer}\r\n\r\n"
    );
    tokio::io::AsyncWriteExt::write_all(&mut sse_stream, sse_req.as_bytes())
        .await
        .unwrap();
    let first_chunk = read_until_contains(&mut sse_stream, "event: change").await;
    assert!(first_chunk.contains("event: change"), "got: {first_chunk}");

    // Mutate SQLite directly (outside HTTP) and confirm SSE emits another event.
    let store = Store::open_or_init(dir.path()).unwrap();
    let _ = store.create_bot("alpha", &["sh".into()]).unwrap();
    let next_chunk = read_until_contains(&mut sse_stream, "\"revision\":2").await;
    assert!(next_chunk.contains("event: change"), "got: {next_chunk}");

    // Revoking device makes HTTP reject immediately and invalidates pre-issued WS tickets.
    assert!(pairings.revoke_device(&device_id).unwrap());
    let revoked_ws = tokio_tungstenite::connect_async(&format!(
        "ws://{addr}/ws/terminal?ticket={pre_revoke_ticket}"
    ))
    .await;
    assert!(
        revoked_ws.is_err(),
        "ticket issued before revocation must not upgrade"
    );
    let mut post_revoke = tokio::net::TcpStream::connect(addr).await.unwrap();
    let check_req = format!(
        "GET /api/session HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {bearer}\r\nConnection: close\r\n\r\n"
    );
    tokio::io::AsyncWriteExt::write_all(&mut post_revoke, check_req.as_bytes())
        .await
        .unwrap();
    let mut post_resp = String::new();
    tokio::io::AsyncReadExt::read_to_string(&mut post_revoke, &mut post_resp)
        .await
        .unwrap();
    let session_body: Value =
        serde_json::from_str(post_resp.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(session_body["paired"], json!(false));
    let _ = client_app_url;

    watcher.abort();
    server.abort();
}

#[tokio::test]
async fn workspace_id_is_stable_across_reopen_and_changes_on_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_or_init(dir.path()).unwrap();
    let first_id = store.workspace_id().unwrap();
    assert!(first_id.starts_with("ws-"), "unexpected id: {first_id}");
    drop(store);

    let reopened = Store::open(dir.path()).unwrap();
    assert_eq!(reopened.workspace_id().unwrap(), first_id);
    drop(reopened);

    let pairings = Arc::new(PairingStore::open(dir.path()).unwrap());
    let (_, invite, _) = pairings.create_invite("Laptop", 120).unwrap();
    let origin = "http://127.0.0.1:7761";
    let state =
        GatewayState::new(pairings, dir.path().to_owned(), origin, Some(7761), None).unwrap();
    let app = router(state);

    // Unauthenticated session must not leak workspaceId.
    let unauth = app
        .clone()
        .oneshot(
            Request::get("/api/session")
                .header(header::HOST, "127.0.0.1:7761")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let unauth_json = json_body(unauth).await;
    assert_eq!(unauth_json["paired"], json!(false));
    assert!(unauth_json["workspaceId"].is_null());

    // Pairing in token mode returns workspaceId.
    let paired = app
        .clone()
        .oneshot(
            Request::post("/api/pair")
                .header(header::HOST, "127.0.0.1:7761")
                .header(header::ORIGIN, origin)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "token": invite, "label": "Laptop", "mode": "token" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(paired.status(), StatusCode::OK);
    let pair_json = json_body(paired).await;
    assert_eq!(pair_json["workspaceId"], json!(first_id));
    let bearer = pair_json["token"].as_str().unwrap().to_owned();

    // Authenticated session returns the same workspaceId.
    let authed = app
        .clone()
        .oneshot(
            Request::get("/api/session")
                .header(header::HOST, "127.0.0.1:7761")
                .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(json_body(authed).await["workspaceId"], json!(first_id));

    // Replacing the Store at the same path yields a distinct workspaceId.
    std::fs::remove_file(dir.path().join("tearoom.sqlite")).unwrap();
    let _ = std::fs::remove_file(dir.path().join("tearoom.sqlite-wal"));
    let _ = std::fs::remove_file(dir.path().join("tearoom.sqlite-shm"));
    let replacement = Store::open_or_init(dir.path()).unwrap();
    let second_id = replacement.workspace_id().unwrap();
    assert_ne!(second_id, first_id);

    let after_replace = app
        .clone()
        .oneshot(
            Request::get("/api/session")
                .header(header::HOST, "127.0.0.1:7761")
                .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        json_body(after_replace).await["workspaceId"],
        json!(second_id)
    );

    // Direct RPC carrying the old X-Tearoom-Workspace-Id is rejected with 409 Conflict.
    let conflict = app
        .oneshot(
            Request::post("/api/rpc/workspace_snapshot")
                .header(header::HOST, "127.0.0.1:7761")
                .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
                .header("X-Tearoom-Workspace-Id", &first_id)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(conflict.status(), StatusCode::CONFLICT);
    let conflict_json = json_body(conflict).await;
    assert_eq!(conflict_json["workspaceId"], json!(second_id));
}
