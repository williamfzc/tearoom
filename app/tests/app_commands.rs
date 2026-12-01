//! Command-wiring integration tests over Format-5 Tauri IPC against the real `tearoom` CLI.
#![cfg(unix)]

use serde_json::{json, Value};
use std::path::Path;
use std::sync::Mutex;
use tauri::Manager;
use tearoom::store::Store;
use tearoom_app::terminal::TerminalState;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn build_app() -> tauri::App<tauri::test::MockRuntime> {
    let app = tauri::test::mock_builder()
        .invoke_handler(tearoom_app::handler())
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap();
    app.manage(std::sync::Arc::new(TerminalState::new()));
    app
}

fn invoke_json(
    webview: &tauri::WebviewWindow<tauri::test::MockRuntime>,
    cmd: &str,
    args: Value,
) -> Result<Value, String> {
    let res = tauri::test::get_ipc_response(
        webview,
        tauri::webview::InvokeRequest {
            cmd: cmd.into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: tauri::ipc::InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: tauri::test::INVOKE_KEY.to_string(),
        },
    );
    match res {
        Ok(tauri::ipc::InvokeResponseBody::Json(s)) => {
            Ok(serde_json::from_str(&s).unwrap_or(Value::Null))
        }
        Ok(tauri::ipc::InvokeResponseBody::Raw(b)) => {
            Ok(serde_json::from_slice(&b).unwrap_or(Value::Null))
        }
        Err(err) => Err(err
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| err.to_string())),
    }
}

fn ensure_cli_binary(dir: &Path) -> std::path::PathBuf {
    let manifest_bin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../bin/tearoom");
    if manifest_bin.is_file() {
        return manifest_bin;
    }
    let debug_bin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/debug/tearoom");
    if debug_bin.is_file() {
        return debug_bin;
    }
    dir.join("missing-tearoom")
}

#[test]
fn desktop_ipc_exercises_bot_room_files_and_send_lifecycle() {
    let _guard = ENV_LOCK.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("ws");
    std::env::set_var("TEAROOM_HOME", &home);
    std::env::set_var("TEAROOM_CLI", ensure_cli_binary(temp.path()));
    std::env::set_var("TEAROOM_SERVICE_DIR", temp.path().join("svc"));
    std::env::set_var("HC_SOCKET", temp.path().join("missing-hc.sock"));

    let app = build_app();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();

    // 1. Uninitialized snapshot.
    let empty = invoke_json(&webview, "workspace_snapshot", json!({})).unwrap();
    assert_eq!(empty["initialized"], false);

    // 2. Agent discovery returns editable command presets.
    let agents = invoke_json(&webview, "available_agents", json!({})).unwrap();
    assert_eq!(agents["agents"].as_array().unwrap().len(), 4);

    // 3. Create Bot via CLI.
    let bot = invoke_json(
        &webview,
        "bot_create",
        json!({
            "name": "Builder",
            "command": ["pi", "--model", "fast"],
            "soul": "# Builder\n\nImplements changes cleanly.",
        }),
    )
    .unwrap();
    let bot_id = bot["id"].as_str().unwrap().to_owned();

    // 4. Scoped Bot files: write SOUL.md / memory/*.md, refuse AGENTS.md write.
    let files = invoke_json(&webview, "bot_files_list", json!({ "bot": bot_id })).unwrap();
    assert!(files["files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["path"] == "AGENTS.md" && f["readonly"] == true));
    let ro_err = invoke_json(
        &webview,
        "bot_file_write",
        json!({ "bot": bot_id, "path": "AGENTS.md", "content": "hack" }),
    )
    .unwrap_err();
    assert!(ro_err.contains("read-only"), "{ro_err}");
    invoke_json(
        &webview,
        "bot_file_write",
        json!({ "bot": bot_id, "path": "memory/notes.md", "content": "- fact 1\n" }),
    )
    .unwrap();
    let read_note = invoke_json(
        &webview,
        "bot_file_read",
        json!({ "bot": bot_id, "path": "memory/notes.md" }),
    )
    .unwrap();
    assert_eq!(read_note["content"], "- fact 1\n");

    // 5. Create top-level Project Room + child Task Room (Save as To do).
    let proj = invoke_json(
        &webview,
        "room_create",
        json!({
            "title": "Tearoom",
            "parent": null,
            "bots": [bot_id],
            "coordinator": bot_id,
            "note": null,
            "assignText": null,
            "idempotencyKey": null,
        }),
    )
    .unwrap();
    let proj_id = proj["id"].as_str().unwrap().to_owned();

    let task = invoke_json(
        &webview,
        "room_create",
        json!({
            "title": "Desktop IPC",
            "parent": proj_id,
            "bots": [bot_id],
            "coordinator": null,
            "note": "Build IPC layer",
            "assignText": null,
            "idempotencyKey": null,
        }),
    )
    .unwrap();
    let task_id = task["id"].as_str().unwrap().to_owned();

    // 6. Removing final Bot is refused by CLI.
    let last_err = invoke_json(
        &webview,
        "room_bots_update",
        json!({ "room": task_id, "add": [], "remove": [bot_id], "coordinator": null }),
    )
    .unwrap_err();
    assert!(last_err.contains("final Bot"), "{last_err}");

    // 7. Send waiting -> delivered progress and inspect detail + snapshot + panel_info.
    invoke_json(
        &webview,
        "send_message",
        json!({
            "room": task_id,
            "text": "Waiting for CI",
            "to": [],
            "author": bot_id,
            "replyTo": null,
            "progress": "waiting",
            "idempotencyKey": "k1",
        }),
    )
    .unwrap();
    let detail = invoke_json(&webview, "room_detail", json!({ "room": task_id })).unwrap();
    assert_eq!(detail["progress"], "waiting");
    assert_eq!(detail["waitingOn"], "Waiting for CI");

    invoke_json(
        &webview,
        "send_message",
        json!({
            "room": task_id,
            "text": "All IPC tests pass",
            "to": [],
            "author": bot_id,
            "replyTo": null,
            "progress": "delivered",
            "idempotencyKey": "k2",
        }),
    )
    .unwrap();

    let snap = invoke_json(&webview, "workspace_snapshot", json!({})).unwrap();
    assert_eq!(snap["initialized"], true);
    assert_eq!(snap["projects"][0]["counts"]["delivered"], 1);
    assert_eq!(snap["bots"][0]["activeCount"], 0);

    let panel = invoke_json(
        &webview,
        "panel_info",
        json!({ "room": task_id, "bot": bot_id, "includeContext": false }),
    )
    .unwrap();
    assert_eq!(panel["live"], false);

    // 8. Delete child, parent, then Bot cleanly.
    invoke_json(
        &webview,
        "room_delete",
        json!({ "room": task_id, "confirm": true }),
    )
    .unwrap();
    invoke_json(
        &webview,
        "room_delete",
        json!({ "room": proj_id, "confirm": true }),
    )
    .unwrap();
    invoke_json(&webview, "bot_delete", json!({ "bot": bot_id })).unwrap();
    assert!(Store::open(&home).unwrap().list_bots().unwrap().is_empty());
}
