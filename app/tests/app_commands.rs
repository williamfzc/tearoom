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
    // No step here may start an hc core, and none may touch the user's own
    // herdr-core session: an unreachable hc must stay unreachable.
    std::env::set_var("TEAROOM_HC_AUTOSTART", "0");
    std::env::set_var("HC_SESSION", format!("tr-app-ipc-{}", std::process::id()));
    std::env::set_var("XDG_STATE_HOME", temp.path().join("state"));
    std::env::set_var("XDG_RUNTIME_DIR", temp.path().join("runtime"));
    std::env::set_var("XDG_CONFIG_HOME", temp.path().join("config"));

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
            "tags": ["IPC", "Backend"],
            "note": "Build IPC layer",
            "assignText": null,
            "idempotencyKey": null,
        }),
    )
    .unwrap();
    let task_id = task["id"].as_str().unwrap().to_owned();
    assert_eq!(task["number"], 2);
    assert_eq!(task["tags"], json!(["backend", "ipc"]));

    // 6. Removing final Bot is refused by CLI.
    let last_err = invoke_json(
        &webview,
        "room_update",
        json!({ "room": task_id, "removeBots": [bot_id] }),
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
    assert_eq!(snap["bots"][0]["cliBadge"], "pi · fast");
    assert_eq!(snap["workspaceTags"], json!(["backend", "ipc"]));
    assert_eq!(snap["projects"][0]["counts"]["delivered"], 1);
    assert_eq!(snap["projects"][0]["counts"]["canceled"], 0);
    assert_eq!(snap["bots"][0]["activeCount"], 0);

    // 7b. Optional title derivation, tag update, @owner needsYou, canceled history, preview & restart.
    let task2 = invoke_json(
        &webview,
        "room_create",
        json!({
            "title": null,
            "parent": proj_id,
            "bots": [bot_id],
            "tags": ["smoke"],
            "note": "Check preview flow.\nMore lines.",
        }),
    )
    .unwrap();
    let task2_id = task2["id"].as_str().unwrap().to_owned();
    assert_eq!(task2["number"], 3);
    assert_eq!(task2["title"], "Check preview flow.");

    invoke_json(
        &webview,
        "send_message",
        json!({
            "room": task2_id,
            "text": "Need decision on screenshot",
            "to": ["@owner"],
            "author": bot_id,
        }),
    )
    .unwrap();
    let detail2 = invoke_json(&webview, "room_detail", json!({ "room": "#3" })).unwrap();
    assert_eq!(detail2["openAsks"][0]["seq"], 2);
    assert_eq!(
        detail2["openAsks"][0]["text"],
        "Need decision on screenshot"
    );
    assert_eq!(detail2["needsYou"], json!(["ask"]));
    assert_eq!(detail2["roster"][0]["cliBadge"], "pi · fast");

    let store = Store::open(&home).unwrap();
    let files_dir = store.ensure_room_files_dir(&task2_id).unwrap();
    std::fs::write(
        files_dir.join("walkthrough.svg"),
        "<svg xmlns='http://www.w3.org/2000/svg' width='1' height='1'></svg>",
    )
    .unwrap();
    std::fs::write(files_dir.join("report.html"), "<h1>OK</h1>").unwrap();

    let svg_prev = invoke_json(
        &webview,
        "room_file_preview",
        json!({ "room": "#3", "file": "walkthrough.svg" }),
    )
    .unwrap();
    assert_eq!(svg_prev["kind"], "image");
    assert!(svg_prev["dataUrl"]
        .as_str()
        .unwrap()
        .starts_with("data:image/svg+xml;base64,"));

    let html_prev = invoke_json(
        &webview,
        "room_file_preview",
        json!({ "room": "#3", "file": "report.html" }),
    )
    .unwrap();
    assert_eq!(html_prev["kind"], "html");
    assert_eq!(html_prev["html"], "<h1>OK</h1>");

    let trav_err = invoke_json(
        &webview,
        "room_file_preview",
        json!({ "room": "#3", "file": "../tearoom.sqlite" }),
    )
    .unwrap_err();
    assert!(trav_err.contains("single name"), "{trav_err}");

    invoke_json(
        &webview,
        "room_update",
        json!({ "room": "#3", "addTags": ["ux"], "removeTags": ["smoke"] }),
    )
    .unwrap();
    invoke_json(
        &webview,
        "send_message",
        json!({
            "room": "#3",
            "text": "Canceled after review",
            "to": [],
            "progress": "canceled",
        }),
    )
    .unwrap();
    let snap2 = invoke_json(&webview, "workspace_snapshot", json!({})).unwrap();
    assert_eq!(snap2["projects"][0]["counts"]["delivered"], 1);
    assert_eq!(snap2["projects"][0]["counts"]["canceled"], 1);
    assert_eq!(snap2["projects"][0]["history"].as_array().unwrap().len(), 2);

    let restart_err = invoke_json(
        &webview,
        "room_restart",
        json!({ "room": task_id, "bot": bot_id, "confirm": true }),
    )
    .unwrap_err();
    assert!(
        restart_err.contains("service") || restart_err.contains("not running"),
        "{restart_err}"
    );

    invoke_json(
        &webview,
        "room_delete",
        json!({ "room": task2_id, "confirm": true }),
    )
    .unwrap();

    let panel = invoke_json(
        &webview,
        "panel_info",
        json!({ "room": task_id, "bot": bot_id, "includeContext": false }),
    )
    .unwrap();
    assert_eq!(panel["live"], false);

    // 7c. A Bot's direct Room is looked up or created and never becomes a project.
    let direct = invoke_json(&webview, "bot_direct_room", json!({ "bot": bot_id })).unwrap();
    let direct_again = invoke_json(&webview, "bot_direct_room", json!({ "bot": bot_id })).unwrap();
    assert_eq!(direct["kind"], "direct");
    assert_eq!(direct_again["id"], direct["id"]);
    let snap = invoke_json(&webview, "workspace_snapshot", json!({})).unwrap();
    assert_eq!(snap["projects"].as_array().unwrap().len(), 1);
    assert_eq!(snap["bots"][0]["directRoom"]["id"], direct["id"]);

    // 8. Delete child and parent, then the Bot together with its direct Room.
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
    let delete_err = invoke_json(&webview, "bot_delete", json!({ "bot": bot_id })).unwrap_err();
    assert!(delete_err.contains("--confirm"), "{delete_err}");
    invoke_json(
        &webview,
        "bot_delete",
        json!({ "bot": bot_id, "confirm": true }),
    )
    .unwrap();
    let store = Store::open(&home).unwrap();
    assert!(store.list_bots().unwrap().is_empty());
    assert!(store
        .get_room(direct["id"].as_str().unwrap())
        .unwrap()
        .is_none());
}

struct RealAgentGuard {
    cli: std::path::PathBuf,
    home: std::path::PathBuf,
    service_dir: std::path::PathBuf,
    session: String,
    socket: std::path::PathBuf,
}

impl RealAgentGuard {
    fn new(root: &Path, cli: std::path::PathBuf) -> Self {
        let home = root.join("home");
        let service_dir = root.join("svc");
        let socket = root.join("hc.sock");
        let session = format!("tr-app-real-{}", std::process::id());
        std::env::set_var("TEAROOM_HOME", &home);
        std::env::set_var("TEAROOM_CLI", &cli);
        std::env::set_var("TEAROOM_SERVICE_DIR", &service_dir);
        std::env::set_var("HC_SESSION", &session);
        std::env::set_var("HC_SOCKET", &socket);
        Self {
            cli,
            home,
            service_dir,
            session,
            socket,
        }
    }

    fn run_cli(&self, args: &[&str]) -> std::process::Output {
        std::process::Command::new(&self.cli)
            .args(args)
            .env("TEAROOM_HOME", &self.home)
            .env("TEAROOM_SERVICE_DIR", &self.service_dir)
            .env("HC_SESSION", &self.session)
            .env("HC_SOCKET", &self.socket)
            .output()
            .unwrap()
    }
}

impl Drop for RealAgentGuard {
    fn drop(&mut self) {
        let _ = self.run_cli(&["service", "stop"]);
        let _ = self.run_cli(&["hc", "server", "stop", "--json"]);
    }
}

fn agy_command() -> Vec<String> {
    let bin = std::path::Path::new("/Users/fengzhangchi/.local/bin/agy");
    let prog = if bin.is_file() {
        bin.display().to_string()
    } else {
        "agy".to_owned()
    };
    vec![
        prog,
        "--dangerously-skip-permissions".into(),
        "--model".into(),
        "gemini-4-hydrogen-low".into(),
    ]
}

fn wait_until<T>(label: &str, timeout_secs: u64, mut f: impl FnMut() -> Option<T>) -> T {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
    while std::time::Instant::now() < deadline {
        if let Some(val) = f() {
            return val;
        }
        std::thread::sleep(std::time::Duration::from_millis(800));
    }
    panic!("timed out waiting for {label}");
}

#[test]
#[ignore = "exercises real local agy CLI over Tauri desktop IPC in an isolated TEAROOM_HOME"]
fn desktop_app_user_stories_with_real_agent() {
    let _guard = ENV_LOCK.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let cli = ensure_cli_binary(temp.path());
    assert!(cli.is_file(), "missing binary {}", cli.display());
    let env = RealAgentGuard::new(temp.path(), cli);

    let app = build_app();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();

    // S1: Onboarding snapshot, agent preset check, Bot creation, file write, and rename.
    let init = invoke_json(&webview, "workspace_snapshot", json!({})).unwrap();
    assert_eq!(init["initialized"], false);
    let agents = invoke_json(&webview, "available_agents", json!({})).unwrap();
    let agy_preset = agents["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == "agy")
        .unwrap();
    let preset_cmd: Vec<String> = agy_preset["command"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    assert!(
        preset_cmd
            .iter()
            .any(|s| s == "--dangerously-skip-permissions"),
        "expected --dangerously-skip-permissions in agy preset: {preset_cmd:?}"
    );

    let cmd = agy_command();
    let builder = invoke_json(
        &webview,
        "bot_create",
        json!({ "name": "builder", "command": cmd, "soul": "# builder\n\nBuilds and verifies deliverables." }),
    )
    .unwrap();
    let builder_id = builder["id"].as_str().unwrap().to_owned();
    let reviewer = invoke_json(
        &webview,
        "bot_create",
        json!({ "name": "reviewer", "command": agy_command(), "soul": "# reviewer\n\nReviews artifacts independently." }),
    )
    .unwrap();
    let reviewer_id = reviewer["id"].as_str().unwrap().to_owned();

    invoke_json(
        &webview,
        "bot_file_write",
        json!({ "bot": builder_id, "path": "MEMORY.md", "content": "# Memory\n\nAlways verify outputs.\n" }),
    )
    .unwrap();
    invoke_json(
        &webview,
        "bot_update",
        json!({ "bot": builder_id, "name": "builder-renamed", "command": null, "soul": null }),
    )
    .unwrap();
    let renamed = invoke_json(
        &webview,
        "bot_update",
        json!({ "bot": builder_id, "name": "builder", "command": null, "soul": null }),
    )
    .unwrap();
    assert_eq!(renamed["id"], builder_id);

    // S2: Top-level Project Room + quiet Save-as-To-do child Task Room.
    let proj = invoke_json(
        &webview,
        "room_create",
        json!({
            "title": "AppAcceptProj",
            "parent": null,
            "bots": [builder_id],
            "coordinator": builder_id,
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
            "title": "AppArtifactTask",
            "parent": proj_id,
            "bots": [builder_id],
            "coordinator": null,
            "note": "To do before assign.",
            "assignText": null,
            "idempotencyKey": null,
        }),
    )
    .unwrap();
    let task_id = task["id"].as_str().unwrap().to_owned();
    assert_eq!(
        invoke_json(
            &webview,
            "panel_info",
            json!({ "room": task_id, "bot": builder_id, "includeContext": false })
        )
        .unwrap()["live"],
        false
    );

    // S3 & S5: Addressed send wakes real agy, inspects live panel_info & PTY attach, writes artifact & delivers.
    let files_dir = env.home.join("rooms").join(&task_id).join("files");
    let bot_home = env.home.join("bots").join(&builder_id);
    let task_prompt = format!(
        "Run this verification task cleanly: 1. Confirm pwd is {}. 2. Write APP_OK to {}. 3. Mark delivered using: {} send --room {} --progress delivered --text \"Wrote app-ok.txt (APP_OK).\"",
        bot_home.display(),
        files_dir.join("app-ok.txt").display(),
        env.cli.display(),
        task_id,
    );
    invoke_json(
        &webview,
        "send_message",
        json!({
            "room": task_id,
            "text": task_prompt,
            "to": [builder_id],
            "author": null,
            "replyTo": null,
            "progress": null,
            "idempotencyKey": "app-e5-1",
        }),
    )
    .unwrap();

    let mut saw_live_panel = false;
    let mut attached_pty = false;
    let mut cleared_panels = std::collections::BTreeSet::new();
    wait_until("agy completes AppArtifactTask via desktop IPC", 120, || {
        if let Ok(info) = invoke_json(
            &webview,
            "panel_info",
            json!({ "room": task_id, "bot": builder_id, "includeContext": true }),
        ) {
            if info["live"] == true {
                saw_live_panel = true;
                if let Some(dir) = info["directory"].as_str() {
                    assert!(dir.ends_with(&builder_id), "unexpected cwd {dir}");
                }
                if !attached_pty {
                    if let Some(panel_name) = info["panel"].as_str() {
                        if let Ok(client) = tearoom::hc::HcClient::from_env() {
                            if let Ok(session) = tearoom::hc::attach::attach(
                                client.socket(),
                                panel_name,
                                80,
                                24,
                                1000,
                                |_| {},
                            ) {
                                let _ = session.resize(80, 24);
                                attached_pty = true;
                            }
                        }
                    }
                }
                if info["status"] == "blocked" {
                    if let Some(panel_name) = info["panel"].as_str() {
                        if cleared_panels.insert(panel_name.to_owned()) {
                            let _ = env.run_cli(&["hc", "keys", panel_name, "enter"]);
                        }
                    }
                }
            }
        }
        let detail = invoke_json(&webview, "room_detail", json!({ "room": task_id })).ok()?;
        (detail["progress"] == "delivered").then_some(detail)
    });
    assert!(saw_live_panel, "expected live hc panel via panel_info");
    assert!(
        attached_pty,
        "expected live PTY attach via tearoom::hc::attach"
    );
    assert_eq!(
        std::fs::read_to_string(files_dir.join("app-ok.txt"))
            .unwrap()
            .trim(),
        "APP_OK"
    );

    let detail_delivered =
        invoke_json(&webview, "room_detail", json!({ "room": task_id })).unwrap();
    assert!(detail_delivered["files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f == "app-ok.txt"));
    let snap = invoke_json(&webview, "workspace_snapshot", json!({})).unwrap();
    assert_eq!(snap["projects"][0]["counts"]["delivered"], 1);

    let parent_recs = wait_until("parent Project receives child_progress event", 15, || {
        let recs = invoke_json(
            &webview,
            "room_records",
            json!({ "room": proj_id, "after": 0 }),
        )
        .unwrap()["records"]
            .as_array()
            .unwrap()
            .clone();
        recs.iter()
            .any(|r| r["author"] == "tearoom" && r["content"]["type"] == "child_progress")
            .then_some(recs)
    });
    assert!(!parent_recs.is_empty());

    // S4: Add independent reviewer Bot via Participants IPC and trigger review reply.
    invoke_json(
        &webview,
        "room_update",
        json!({ "room": task_id, "addBots": [reviewer_id] }),
    )
    .unwrap();
    invoke_json(
        &webview,
        "send_message",
        json!({
            "room": task_id,
            "text": format!("Inspect {} and reply in room {} using `{} send` with verdict PASS.", files_dir.join("app-ok.txt").display(), task_id, env.cli.display()),
            "to": [reviewer_id],
            "author": null,
            "replyTo": null,
            "progress": null,
            "idempotencyKey": "app-s4-1",
        }),
    )
    .unwrap();
    wait_until("reviewer replies in Room", 120, || {
        if let Ok(info) = invoke_json(
            &webview,
            "panel_info",
            json!({ "room": task_id, "bot": reviewer_id, "includeContext": false }),
        ) {
            if info["live"] == true && info["status"] == "blocked" {
                if let Some(panel_name) = info["panel"].as_str() {
                    if cleared_panels.insert(panel_name.to_owned()) {
                        let _ = env.run_cli(&["hc", "keys", panel_name, "enter"]);
                    }
                }
            }
        }
        let recs = invoke_json(
            &webview,
            "room_records",
            json!({ "room": task_id, "after": 0 }),
        )
        .ok()?["records"]
            .as_array()?
            .clone();
        recs.into_iter().find(|r| r["author"] == reviewer_id)
    });

    // S6: Wait for all deliveries to finish and idle panels to release, then stop service, reopen, and verify fresh resume from Room history.
    wait_until(
        "all deliveries completed and builder idle panel released",
        30,
        || {
            let store = Store::open(&env.home).ok()?;
            let all_done = store
                .list_deliveries(Some(&task_id))
                .ok()?
                .iter()
                .all(|d| d.state == tearoom::store::dispatch_db::DeliveryState::Completed);
            let info = invoke_json(
                &webview,
                "panel_info",
                json!({ "room": task_id, "bot": builder_id, "includeContext": false }),
            )
            .ok()?;
            (all_done && info["live"] == false).then_some(())
        },
    );
    assert!(env.run_cli(&["service", "stop"]).status.success());
    cleared_panels.clear();
    invoke_json(
        &webview,
        "send_message",
        json!({
            "room": task_id,
            "text": "Reopen for history resume check.",
            "to": [],
            "author": null,
            "replyTo": null,
            "progress": "reopened",
            "idempotencyKey": "app-s6-reopen",
        }),
    )
    .unwrap();
    let baseline = invoke_json(
        &webview,
        "room_records",
        json!({ "room": task_id, "after": 0 }),
    )
    .unwrap()["records"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["seq"]
        .as_u64()
        .unwrap();
    invoke_json(
        &webview,
        "send_message",
        json!({
            "room": task_id,
            "text": format!("Read room {} history and confirm via `{} send --room {}` what exact token is in app-ok.txt.", task_id, env.cli.display(), task_id),
            "to": [builder_id],
            "author": null,
            "replyTo": null,
            "progress": null,
            "idempotencyKey": "app-s6-wake",
        }),
    )
    .unwrap();
    wait_until("fresh builder answers from Room history", 120, || {
        if let Ok(info) = invoke_json(
            &webview,
            "panel_info",
            json!({ "room": task_id, "bot": builder_id, "includeContext": false }),
        ) {
            if info["live"] == true && info["status"] == "blocked" {
                if let Some(panel_name) = info["panel"].as_str() {
                    if cleared_panels.insert(panel_name.to_owned()) {
                        let _ = env.run_cli(&["hc", "keys", panel_name, "enter"]);
                    }
                }
            }
        }
        let recs = invoke_json(
            &webview,
            "room_records",
            json!({ "room": task_id, "after": baseline }),
        )
        .ok()?["records"]
            .as_array()?
            .clone();
        recs.into_iter()
            .find(|r| r["author"] == builder_id && r.to_string().contains("APP_OK"))
    });

    // S7: Copy room link recipe contains TEAROOM_HOME and works from outside.
    let copy_link = detail_delivered["copyLink"].as_str().unwrap();
    assert!(copy_link.contains("TEAROOM_HOME"));
    assert!(copy_link.contains(&task_id));
    let ext = env.run_cli(&[
        "send",
        "--room",
        &task_id,
        "--text",
        "S7 external recipe check.",
    ]);
    assert!(ext.status.success());
}
