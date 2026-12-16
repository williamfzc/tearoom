//! Checks the Format-6 Tauri command wiring against isolated Store and CLI processes.
#![cfg(unix)]

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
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

struct Sandbox {
    temp: tempfile::TempDir,
    root: PathBuf,
    cli: PathBuf,
    socket: PathBuf,
}

impl Sandbox {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("workspace");
        let cli = ensure_cli_binary(temp.path());
        assert!(cli.is_file(), "build the CLI with make cli");
        let socket = temp.path().join("hc.sock");
        for (name, path) in [
            ("TEAROOM_HOME", root.clone()),
            ("TEAROOM_CLI", cli.clone()),
            ("TEAROOM_SERVICE_DIR", temp.path().join("service")),
            ("HC_SOCKET", socket.clone()),
            ("XDG_STATE_HOME", temp.path().join("state")),
            ("XDG_RUNTIME_DIR", temp.path().join("runtime")),
            ("XDG_CONFIG_HOME", temp.path().join("config")),
        ] {
            std::env::set_var(name, path);
        }
        for name in [
            "TEAROOM_ACTOR",
            "TEAROOM_PROJECT",
            "TEAROOM_WORKER",
            "TEAROOM_TASK",
            "HC_TERMINAL_ID",
        ] {
            std::env::remove_var(name);
        }
        std::env::set_var("TEAROOM_HC_AUTOSTART", "0");
        std::env::set_var("HC_SESSION", format!("tr-m2-{}", std::process::id()));
        Self {
            temp,
            root,
            cli,
            socket,
        }
    }

    fn cli(&self, args: &[&str]) -> Output {
        let out = Command::new(&self.cli).args(args).output().unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out
    }

    fn hc(&self, args: &[&str]) -> Output {
        let out = Command::new(&self.cli)
            .env_remove("TEAROOM_HC_AUTOSTART")
            .arg("hc")
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out
    }

    fn assert_service_absent(&self) {
        assert!(!self.temp.path().join("service/service.sock").exists());
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        if self.socket.exists() {
            let _ = Command::new(&self.cli)
                .args(["hc", "server", "stop", "--json"])
                .output();
        }
    }
}

fn identifier(row: &Value) -> &str {
    row["id"]
        .as_str()
        .unwrap_or_else(|| panic!("missing id in {row}"))
}

#[test]
fn desktop_ipc_projects_tasks_workers_and_scoped_files() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let sandbox = Sandbox::new();
    let app = build_app();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let invoke = |cmd, args| invoke_json(&webview, cmd, args);
    let ok = |cmd, args| invoke(cmd, args).unwrap_or_else(|error| panic!("{cmd}: {error}"));

    assert_eq!(ok("workspace_snapshot", json!({}))["initialized"], false);
    let available = ok("available_agents", json!({}))["agents"]
        .as_array()
        .unwrap()
        .clone();
    assert!(
        available.len() >= 18,
        "expected full hc-aligned catalog: {available:?}"
    );
    for builtin in [
        "claude", "codex", "agy", "opencode", "pi", "gemini", "cursor", "trae", "aider", "amp",
        "goose",
    ] {
        assert!(
            available.iter().any(|a| a["id"] == builtin),
            "missing builtin preset {builtin}"
        );
    }
    assert!(!sandbox.root.exists());
    let bot = ok(
        "bot_create",
        json!({
            "name":"Builder", "command":["/bin/false"], "soul":"# Builder\n\nReview changes."
        }),
    );
    let direct = bot["directProjectId"].as_str().unwrap();
    let bot = identifier(&bot);
    assert!(ok("bot_files_list", json!({"bot":bot}))["files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|file| file["path"] == "AGENTS.md" && file["readonly"] == true));
    let refuse_guide = invoke(
        "bot_file_write",
        json!({
            "bot":bot,"path":"AGENTS.md","content":"replacement"
        }),
    )
    .unwrap_err();
    assert!(refuse_guide.contains("read-only"), "{refuse_guide}");
    ok(
        "bot_file_write",
        json!({"bot":bot,"path":"memory/notes.md","content":"Verified source\n"}),
    );
    assert_eq!(
        ok("bot_file_read", json!({"bot":bot,"path":"memory/notes.md"}))["content"],
        "Verified source\n"
    );

    let project = ok(
        "project_create",
        json!({"title":"Desktop Review","bots":[bot]}),
    );
    let project = identifier(&project);
    let task = ok(
        "task_create",
        json!({
            "project":project,"title":"Verify new IPC","description":"Check preview and timeline","tags":["IPC","backend"]
        }),
    );
    let task = identifier(&task);
    let solo = ok(
        "project_update",
        json!({"project":project,"removeBots":[bot]}),
    );
    assert_eq!(solo["bots"], json!([]));
    ok("project_update", json!({"project":project,"addBots":[bot]}));
    let bare = ok("project_create", json!({"title":"Pure Task Project"}));
    assert_eq!(bare["bots"], json!([]));

    let work = ok("workspace_snapshot", json!({}));
    assert_eq!(work["initialized"], true);
    assert_eq!(work["workspaceTags"], json!(["backend", "ipc"]));
    assert!(work["projects"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["id"] == project));
    let initial_snap = ok("workspace_snapshot", json!({}));
    assert_eq!(initial_snap["bots"][0]["unread"], 0);
    assert_eq!(initial_snap["bots"][0]["attention"], "");
    assert_eq!(initial_snap["projects"][0]["counts"]["activeWorkers"], 0);
    assert!(
        ok("project_detail", json!({"project":project}))["joinRecipe"]
            .as_str()
            .unwrap()
            .contains("tearoom project")
    );
    assert_eq!(
        ok("panel_info", json!({"project":project,"bot":bot}))["live"],
        false
    );
    sandbox.assert_service_absent();
    assert!(!sandbox.socket.exists());

    let direct_update = sandbox.cli(&[
        "project",
        "send",
        "--project",
        direct,
        "--as",
        bot,
        "--json",
        r#"{"text":"Progress update only","mentions":["owner"]}"#,
    ]);
    assert!(direct_update.status.success(), "{:?}", direct_update);
    assert_eq!(
        ok("workspace_snapshot", json!({}))["bots"][0]["openAskCount"],
        0
    );

    let direct_ask = sandbox.cli(&[
        "project",
        "send",
        "--project",
        direct,
        "--as",
        bot,
        "--json",
        r#"{"text":"Is the handoff ready?","mentions":["owner"],"ask":{}}"#,
    ]);
    assert!(direct_ask.status.success(), "{:?}", direct_ask);
    let direct_ask: Value = serde_json::from_slice(&direct_ask.stdout).unwrap();
    assert_eq!(
        ok("workspace_snapshot", json!({}))["bots"][0]["openAskCount"],
        1
    );
    ok(
        "project_send",
        json!({"project":direct,"text":"Ready","replyTo":direct_ask["seq"],"quiet":true}),
    );
    assert_eq!(
        ok("workspace_snapshot", json!({}))["bots"][0]["openAskCount"],
        0
    );

    let addressed =
        json!({"project":project,"text":"Please review the report","idempotencyKey":"send-once"});
    for payload in [addressed.clone(), addressed] {
        let error = invoke("project_send", payload).unwrap_err();
        assert!(
            error.contains("Record e1 is saved") && error.contains("TEAROOM_HC_AUTOSTART=0"),
            "{error}"
        );
    }
    let quiet = ok(
        "project_send",
        json!({"project":project,"text":"Keep this in history","quiet":true}),
    );
    assert!(quiet["content"].is_string() || quiet["content"]["mentions"].is_null());
    let store = Store::open(&sandbox.root).unwrap();
    assert_eq!(store.inbox(project, bot, false).unwrap().len(), 1);
    let reset = invoke("reset_knock", json!({"project":project,"bot":bot})).unwrap_err();
    assert!(reset.contains("knock reset saved") && reset.contains("TEAROOM_HC_AUTOSTART=0"));
    let records = store.read_project(project, 0, None).unwrap();
    assert_eq!(records.len(), 2);
    let message_seq = records[0].seq;

    let ask = sandbox.cli(&[
        "project",
        "send",
        "--project",
        project,
        "--as",
        bot,
        "--json",
        r#"{"text":"Choose scope","mentions":["owner"],"ask":{"options":["Small","Full"]}}"#,
    ]);
    let ask: Value = serde_json::from_slice(&ask.stdout).unwrap();
    let detail = ok("project_detail", json!({"project":project}));
    assert!(detail["openAsks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["seq"] == ask["seq"]));
    let snapshot = ok("workspace_snapshot", json!({}));
    let card = &snapshot["projects"][0];
    assert_eq!(card["counts"]["needsYou"], 1, "one Project ask");
    ok(
        "project_send",
        json!({"project":project,"text":"Small","replyTo":ask["seq"],"quiet":true}),
    );
    assert!(ok("project_detail", json!({"project":project}))["openAsks"]
        .as_array()
        .unwrap()
        .is_empty());

    let task_ask = sandbox.cli(&[
        "task",
        "note",
        "--task",
        task,
        "--as",
        bot,
        "--text",
        "Pick Task strategy",
        "--ask-option",
        "Fast",
        "--ask-option",
        "Thorough",
    ]);
    let task_ask: Value = serde_json::from_slice(&task_ask.stdout).unwrap();
    let task_snap = ok("workspace_snapshot", json!({}));
    assert_eq!(
        task_snap["projects"][0]["tasks"][0]["needsYou"][0]["reason"],
        "ask"
    );
    assert_eq!(
        task_snap["projects"][0]["tasks"][0]["openAsks"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        ok("task_detail", json!({"task":task}))["openAsks"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    ok(
        "task_note",
        json!({"task":task,"text":"Fast","replyTo":task_ask["seq"],"quiet":true}),
    );
    assert!(ok("task_detail", json!({"task":task}))["openAsks"]
        .as_array()
        .unwrap()
        .is_empty());

    let launch = json!({"task":task,"command":["/bin/false"],"prompt":"Read Task files","idempotencyKey":"worker-once"});
    let worker = ok("worker_spawn", launch.clone());
    let worker = identifier(&worker);
    assert_eq!(ok("worker_spawn", launch)["id"], worker);
    assert_eq!(
        ok("workspace_snapshot", json!({}))["projects"][0]["counts"]["activeWorkers"],
        1
    );
    let workers = ok("worker_list", json!({"task":task}));
    assert_eq!(workers["workers"][0]["id"], worker);
    assert_eq!(ok("panel_info", json!({"worker":worker}))["live"], false);
    assert!(invoke(
        "panel_info",
        json!({"worker":worker,"project":project,"bot":bot})
    )
    .is_err());
    ok(
        "worker_stop",
        json!({"worker":worker,"reason":"Manual stop"}),
    );
    assert!(store.get_worker(worker).unwrap().unwrap().stop_requested);

    // Historical settled `lost` Workers do not raise `Needs you` on the Task
    // or Project (see `src/collab/needs.rs`).
    let vanished = ok(
        "worker_spawn",
        json!({
            "task":task,"command":["/bin/false"],"prompt":"Disappear"
        }),
    );
    let vanished = identifier(&vanished);
    store
        .settle_worker(
            vanished,
            tearoom::core::WorkerState::Lost,
            None,
            None,
            Some("hc lost the session"),
        )
        .unwrap();
    let has_worker_attention = |needs: &Value| {
        needs
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["reason"] == "attention" && r["worker"] == vanished)
    };
    let snapshot = ok("workspace_snapshot", json!({}));
    let card = snapshot["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == project)
        .unwrap();
    let task_card = card["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == task)
        .unwrap();
    assert!(!has_worker_attention(&task_card["needsYou"]));
    assert!(!has_worker_attention(&card["needsYou"]));
    let detail = ok("task_detail", json!({"task":task}));
    assert!(!has_worker_attention(&detail["needsYou"]));
    let cli_detail: Value =
        serde_json::from_slice(&sandbox.cli(&["task", "show", "--task", task]).stdout).unwrap();
    assert_eq!(detail["joinRecipe"], cli_detail["joinRecipe"]);
    assert!(detail["joinRecipe"]
        .as_str()
        .is_some_and(|recipe| recipe.contains("tearoom task show --task '#")));

    let wake = json!({"text":"Check later","wake":{"to":[bot],"task":task,"in":3600}}).to_string();
    let register = Command::new(&sandbox.cli)
        .args(["project", "send", "--project", project, "--json", &wake])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&register.stderr).contains("is saved"));
    let wake_seq = store.read_project(project, 0, Some(1)).unwrap()[0].seq;
    assert_eq!(ok("task_detail", json!({"task":task}))["status"], "waiting");
    let detail = ok("project_detail", json!({"project":project}));
    assert!(detail["openWakes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["seq"] == wake_seq));
    let cancel = json!({"project":project,"wakeSeq":wake_seq,"idempotencyKey":"cancel-once"});
    let canceled = ok("wake_cancel", cancel.clone());
    assert_eq!(ok("wake_cancel", cancel)["seq"], canceled["seq"]);
    assert!(invoke("wake_cancel", json!({"project":project,"wakeSeq":wake_seq})).is_err());
    assert_eq!(
        ok("task_detail", json!({"task":task}))["status"],
        "in_progress"
    );

    let files = store.task_files_dir(task);
    std::fs::write(files.join("walkthrough.html"), "<h1>Verified</h1>").unwrap();
    std::fs::write(files.join("clip.webm"), b"media").unwrap();
    std::fs::write(files.join("checklist.md"), "# Checklist\n\n- Owner ready").unwrap();
    std::fs::write(files.join("notes.txt"), b"read me").unwrap();
    std::fs::write(files.join("archive.bin"), [0_u8, 159, 146, 150]).unwrap();
    assert_eq!(
        ok(
            "task_file_preview",
            json!({"task":task,"file":"walkthrough.html"})
        )["html"],
        "<h1>Verified</h1>"
    );
    assert_eq!(
        ok(
            "task_file_preview",
            json!({"task":task,"file":"checklist.md"})
        ),
        json!({"kind":"text","file":"checklist.md","text":"# Checklist\n\n- Owner ready"})
    );
    assert_eq!(
        ok(
            "task_file_preview",
            json!({"task":task,"file":"archive.bin"})
        )["kind"],
        "unsupported"
    );
    assert!(
        ok("task_file_preview", json!({"task":task,"file":"clip.webm"}))["dataUrl"]
            .as_str()
            .unwrap()
            .starts_with("data:video/webm;base64,")
    );
    std::os::unix::fs::symlink(files.join("walkthrough.html"), files.join("alias.html")).unwrap();
    assert_eq!(
        ok("task_detail", json!({"task":task}))["files"],
        json!([
            "archive.bin",
            "checklist.md",
            "clip.webm",
            "notes.txt",
            "walkthrough.html"
        ])
    );
    for file in ["../walkthrough.html", "alias.html"] {
        assert!(invoke("task_file_preview", json!({"task":task,"file":file})).is_err());
    }
    let original = files.with_file_name("files-original");
    std::fs::rename(&files, &original).unwrap();
    std::os::unix::fs::symlink(&original, &files).unwrap();
    assert!(invoke(
        "task_file_preview",
        json!({"task":task,"file":"walkthrough.html"})
    )
    .is_err());
    std::fs::remove_file(&files).unwrap();
    std::fs::rename(&original, &files).unwrap();

    ok(
        "task_note",
        json!({"task":task,"text":"Evidence verified","idempotencyKey":"note-once"}),
    );
    let delivery =
        json!({"task":task,"set":"delivered","text":"Reviewed","idempotencyKey":"delivered-once"});
    ok("task_status", delivery.clone());
    ok("task_status", delivery);
    let records = ok("task_records", json!({"task":task,"after":0}));
    assert_eq!(
        records["records"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["content"]["to"] == "delivered")
            .count(),
        1
    );
    assert_eq!(
        ok("task_detail", json!({"task":task}))["status"],
        "delivered"
    );
    assert!(ok(
        "project_records",
        json!({"project":project,"after":message_seq})
    )["records"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["seq"].as_u64().unwrap() > message_seq));
    sandbox.assert_service_absent();
    assert!(!sandbox.socket.exists());
}

#[test]
fn desktop_ipc_new_session_and_runtime_status_share_the_cli_contract() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let sandbox = Sandbox::new();
    let app = build_app();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let invoke = |cmd, args| invoke_json(&webview, cmd, args);

    let bot: Value = serde_json::from_slice(
        &sandbox
            .cli(&["bot", "create", "--name", "Lead", "--command", "/bin/false"])
            .stdout,
    )
    .unwrap();
    let bot = identifier(&bot).to_owned();
    let project: Value = serde_json::from_slice(
        &sandbox
            .cli(&["project", "create", "--title", "Recovery", "--bot", &bot])
            .stdout,
    )
    .unwrap();
    let project = identifier(&project).to_owned();
    let store = Store::open(&sandbox.root).unwrap();
    store
        .append_project(
            &project,
            tearoom::core::AppendRequest {
                author: tearoom::core::OWNER_AUTHOR,
                content: &json!({"text": "Stuck", "mentions": [bot]}).to_string(),
                idempotency_key: "stuck",
                allow_runtime_author: false,
            },
        )
        .unwrap();

    let status = invoke("runtime_status", json!({})).unwrap();
    assert_eq!(status["running"], false, "{status}");
    assert_eq!(status["service"]["running"], false, "{status}");
    assert_eq!(status["hc"]["reachable"], false, "{status}");
    assert!(status["hc"]["socket"].as_str().is_some());
    let refused = invoke(
        "project_new_session",
        json!({"project": project, "bot": bot}),
    )
    .unwrap_err();
    assert!(refused.contains("--confirm"), "{refused}");
    let refused_hc = invoke("hc_restart", json!({"confirm": false})).unwrap_err();
    assert!(refused_hc.contains("confirmation"), "{refused_hc}");

    let reset = invoke(
        "project_new_session",
        json!({"project": project, "bot": bot, "confirm": true}),
    )
    .unwrap();
    assert_eq!(reset["acknowledged"], 1, "{reset}");
    assert_eq!(reset["seq"], 2, "{reset}");
    assert!(store.inbox(&project, &bot, false).unwrap().is_empty());

    let again = invoke(
        "project_restart",
        json!({"project": project, "bot": bot, "confirm": true, "newSession": true}),
    )
    .unwrap();
    assert_eq!(again["seq"], 3, "{again}");
    let records = store.read_project(&project, 0, None).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(records[2].content.get()).unwrap()["type"],
        "session_reset"
    );
}

#[test]
fn snapshot_keeps_an_empty_home_empty_and_refuses_a_retired_workspace() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let sandbox = Sandbox::new();
    let app = build_app();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let ok = |cmd, args| {
        invoke_json(&webview, cmd, args).unwrap_or_else(|error| panic!("{cmd}: {error}"))
    };

    // No workspace yet: report uninitialized and create nothing on disk.
    assert_eq!(ok("workspace_snapshot", json!({}))["initialized"], false);
    assert!(!sandbox.root.exists());

    // A retired Format-4 root surfaces the CLI's refusal, not onboarding.
    std::fs::create_dir_all(&sandbox.root).unwrap();
    std::fs::write(sandbox.root.join("store.json"), "{}").unwrap();
    let refusal = invoke_json(&webview, "workspace_snapshot", json!({})).unwrap_err();
    assert!(refusal.contains("incompatible store format 4"), "{refusal}");
    assert!(!sandbox.root.join("tearoom.sqlite").exists());
}

#[test]
fn desktop_ipc_creates_a_project_before_bot_setup() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let sandbox = Sandbox::new();
    let app = build_app();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();

    let before = invoke_json(&webview, "workspace_snapshot", json!({})).unwrap();
    assert_eq!(before["initialized"], false);
    assert!(!sandbox.root.exists());

    let project =
        invoke_json(&webview, "project_create", json!({"title":"First Project"})).unwrap();
    let project_id = identifier(&project);
    assert_eq!(project["title"], "First Project");
    assert_eq!(project["bots"], json!([]));
    assert!(sandbox.root.join("tearoom.sqlite").is_file());

    let store = Store::open(&sandbox.root).unwrap();
    let stored = store.resolve_project(project_id).unwrap();
    assert_eq!(stored.title, "First Project");
    assert!(stored.bots.is_empty());
    let after = invoke_json(&webview, "workspace_snapshot", json!({})).unwrap();
    assert_eq!(after["initialized"], true);
    assert!(after["projects"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["id"] == project_id));
}

#[test]
fn desktop_opens_the_project_root_but_previews_only_attachments() {
    use std::os::unix::fs::PermissionsExt;

    let _guard = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let sandbox = Sandbox::new();
    let app = build_app();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let invoke = |command, args| invoke_json(&webview, command, args);
    let created = invoke("project_create", json!({"title":"Shared notes"})).unwrap();
    let project = identifier(&created);
    let folder = sandbox.root.join("projects").join(project);
    std::fs::write(folder.join("notes.txt"), "Project notes").unwrap();
    assert!(invoke(
        "project_file_preview",
        json!({"project":project,"file":"notes.txt","mime":"text/plain"})
    )
    .is_err());

    // Capture the native opener's argument without launching a file manager.
    let opener = sandbox.temp.path().join(if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    });
    std::fs::write(
        &opener,
        r#"#!/bin/sh
printf '%s' "$1" > "$TEAROOM_HOME/opened"
"#,
    )
    .unwrap();
    std::fs::set_permissions(&opener, std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = std::env::var_os("PATH").unwrap();
    std::env::set_var("PATH", sandbox.temp.path());
    let result = invoke("project_files_open", json!({"project":project}));
    std::env::set_var("PATH", path);
    result.unwrap();
    let opened = std::fs::read_to_string(sandbox.root.join("opened")).unwrap();
    assert_eq!(Path::new(&opened), folder.canonicalize().unwrap());
}

#[test]
fn desktop_attachments_keep_bytes_and_scope_when_sending_without_text() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let _sandbox = Sandbox::new();
    let app = build_app();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let invoke = |command, args| invoke_json(&webview, command, args);
    let project = invoke("project_create", json!({"title":"Attachments"})).unwrap();
    let project_id = identifier(&project);
    let task = invoke(
        "task_create",
        json!({"project":project_id,"title":"Accept a file"}),
    )
    .unwrap();
    let task_id = identifier(&task);
    let file = invoke(
        "project_attachment_upload",
        json!({"project":project_id,"name":"bytes.txt","mime":"text/plain","data":"ACr/"}),
    )
    .unwrap();
    let send = json!({"project":project_id,"text":"","quiet":true,"attachments":[file.clone()],
        "idempotencyKey":"project-upload"});
    let record = invoke("project_send", send.clone()).unwrap();
    assert_eq!(record["content"]["attachments"][0], file);
    assert_eq!(invoke("project_send", send).unwrap()["seq"], record["seq"]);
    let download = invoke(
        "project_file_preview",
        json!({"project":project_id,"file":file["file"],"mime":file["mime"]}),
    )
    .unwrap();
    assert_eq!(download["kind"], "download");
    assert_eq!(
        download["dataUrl"],
        "data:application/octet-stream;base64,ACr/"
    );
    assert!(invoke(
        "task_note",
        json!({"task":task_id,"text":"","attachments":[file]})
    )
    .is_err());
    let task_file = invoke(
        "task_attachment_upload",
        json!({"task":task_id,"name":"data.bin","mime":"application/octet-stream","data":"AQID"}),
    )
    .unwrap();
    let record = invoke(
        "task_note",
        json!({"task":task_id,"text":"","attachments":[task_file.clone()]}),
    )
    .unwrap();
    assert_eq!(record["content"]["attachments"][0], task_file);
}

#[test]
fn desktop_terminal_viewers_follow_exact_bot_worker_and_wake_instances() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let sandbox = Sandbox::new();
    let app = build_app();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let ok = |cmd, args| {
        invoke_json(&webview, cmd, args).unwrap_or_else(|error| panic!("{cmd}: {error}"))
    };

    let bot = ok(
        "bot_create",
        json!({"name":"Builder","command":["/bin/false"]}),
    );
    let bot = identifier(&bot);
    let project = ok("project_create", json!({"title":"Terminal","bots":[bot]}));
    let project = identifier(&project);
    let task = ok(
        "task_create",
        json!({"project":project,"title":"Observe Worker"}),
    );
    let task = identifier(&task);
    let worker = ok(
        "worker_spawn",
        json!({"task":task,"command":["/bin/false"],"prompt":"Inspect"}),
    );
    let worker = identifier(&worker);

    sandbox.hc(&["ls", "--json"]);
    let store = Store::open(&sandbox.root).unwrap();
    let stored_worker = store.get_worker(worker).unwrap().unwrap();
    let workspace = tearoom::collab::workspace_label(store.root()).unwrap();
    let bot_panel = tearoom::collab::panel_name(store.root(), project, bot).unwrap();
    let client = tearoom::hc::HcClient::new(&sandbox.socket);
    let run = |name: &str, labels: Value, script: &str| {
        client
            .call_existing(
                "terminal.run",
                json!({
                   "name":name,"labels":labels,"argv":["/bin/sh","-c",script],"no_parent":true
                }),
                std::time::Duration::from_secs(8),
            )
            .unwrap()
    };
    let live_bot = run(
        &bot_panel,
        json!({"tearoom.workspace":workspace,"tearoom.project":tearoom::collab::stable_label(project),"tearoom.bot":tearoom::collab::stable_label(bot)}),
        r#"printf '\033]7501;state=idle\007'; exec sleep 60"#,
    );
    let live_worker = run(
        &stored_worker.panel,
        json!({"tearoom.workspace":workspace,"tearoom.task":task,"tearoom.worker":worker}),
        r#"printf '\033]7501;state=blocked:kind=permission\007'; exec sleep 60"#,
    );
    assert!(store.claim_worker_launch(worker).unwrap());
    let address = live_worker["address"].as_str().unwrap();
    store.bind_worker_launch(worker, address, None).unwrap();
    store
        .set_worker_running(worker, Some(address), Some(0), 0)
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(9);
    loop {
        let info = ok("panel_info", json!({"worker":worker}));
        if info["status"] == "blocked" {
            assert_eq!(info["address"], live_worker["address"]);
            assert_eq!(info["reason"], "permission");
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{info}");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(
        ok("panel_info", json!({"project":project,"bot":bot}))["address"],
        live_bot["address"]
    );
    loop {
        let snapshot = ok("workspace_snapshot", json!({}));
        let reasons = &snapshot["projects"][0]["tasks"][0]["needsYou"];
        if reasons[0]["reason"] == "blocked" {
            assert_eq!(reasons[0]["worker"], worker);
            assert_eq!(
                ok("worker_list", json!({"task":task}))["workers"][0]["panelStatus"],
                "blocked"
            );
            assert_eq!(
                ok("project_detail", json!({"project":project}))["botSessions"][0]["status"],
                "idle"
            );
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{snapshot}");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let first = ok(
        "attach_panel",
        json!({"worker":worker,"cols":80,"rows":24,"on":"__CHANNEL__:1"}),
    );
    let second = ok(
        "attach_panel",
        json!({"project":project,"bot":bot,"cols":80,"rows":24,"on":"__CHANNEL__:2"}),
    );
    assert_ne!(first["session"], second["session"]);
    ok("detach_panel", json!({"session":first["session"]}));
    ok(
        "terminal_resize",
        json!({"session":second["session"],"cols":90,"rows":28}),
    );
    ok("detach_panel", json!({"session":second["session"]}));
    let third = ok(
        "attach_panel",
        json!({"worker":worker,"cols":80,"rows":24,"on":"__CHANNEL__:3"}),
    );
    assert_ne!(third["session"], second["session"]);
    ok("detach_panel", json!({"session":third["session"]}));
    assert_eq!(ok("panel_info", json!({"worker":worker}))["live"], true);
    assert_eq!(
        ok("panel_info", json!({"project":project,"bot":bot}))["live"],
        true
    );
    let wake = store
        .append_project(
            project,
            tearoom::core::AppendRequest {
                author: "owner",
                content: &json!({"text":"Run checks","wake":{"in":60,"to":[bot]}}).to_string(),
                idempotency_key: "wake-terminal-fixture",
                allow_runtime_author: false,
            },
        )
        .unwrap();
    let wake_panel = "review-wake-command";
    assert!(store
        .insert_wake_run(&tearoom::store::wake_rows::WakeRunRow {
            project_id: project.to_owned(),
            wake_seq: wake.seq,
            occurrence: 1,
            name: wake_panel.to_owned(),
            started_ms: 1,
            finished_ms: None,
            exit_code: None,
            signal: None,
            timed_out: false,
            settled: None,
            refusal: None,
        })
        .unwrap());
    let live_wake = run(
        wake_panel,
        json!({"tearoom.workspace":workspace,"tearoom.wake.project":project,
            "tearoom.wake.seq":wake.seq.to_string(),"tearoom.wake.occ":"1"}),
        "exec sleep 60",
    );
    let wake_target = json!({"project":project,"wake":{"seq":wake.seq,"occurrence":1}});
    assert_eq!(
        ok("panel_info", wake_target.clone())["address"],
        live_wake["address"]
    );
    assert!(invoke_json(
        &webview,
        "attach_panel",
        json!({"project":project,"wake":{"seq":wake.seq,"occurrence":2},"cols":80,"rows":24,"on":"__CHANNEL__:4"}),
    ).unwrap_err().contains("Wake command is no longer running"));
    let wake_viewer = ok(
        "attach_panel",
        json!({"project":project,"wake":wake_target["wake"],"cols":80,"rows":24,"on":"__CHANNEL__:5"}),
    );
    assert_eq!(wake_viewer["panel"], wake_panel);
    ok("detach_panel", json!({"session":wake_viewer["session"]}));
    assert_eq!(ok("panel_info", wake_target)["live"], true);
    sandbox.assert_service_absent();
}

#[test]
fn available_agents_discovers_local_clis_and_templates() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sandbox = Sandbox::new();
    let saved_home = std::env::var_os("HOME");
    let saved_xdg = std::env::var_os("XDG_CONFIG_HOME");
    std::env::remove_var("XDG_CONFIG_HOME");
    let fake_home = sandbox.temp.path().join("fake-home");
    std::fs::create_dir_all(fake_home.join(".config/herdr-core/templates")).unwrap();
    std::fs::write(
        fake_home.join(".config/herdr-core/templates/trae.md"),
        "---\ncommand: trae\ndescription: Custom Trae CLI\nready: quiet\n---\n",
    )
    .unwrap();
    std::env::set_var("HOME", &fake_home);
    let app = build_app();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let saved = invoke_json(
        &webview,
        "hc_template_save",
        json!({"name": "my-custom", "command": "my-cli --fast", "description": "Custom", "readyQuiet": true}),
    );
    let res = invoke_json(&webview, "available_agents", json!({}));
    match saved_home {
        Some(val) => std::env::set_var("HOME", val),
        None => std::env::remove_var("HOME"),
    }
    match saved_xdg {
        Some(val) => std::env::set_var("XDG_CONFIG_HOME", val),
        None => std::env::remove_var("XDG_CONFIG_HOME"),
    }
    let saved = saved.unwrap();
    assert_eq!(saved["readyQuiet"], true);
    let agents = res.unwrap()["agents"].as_array().unwrap().clone();
    let by_id = |id: &str| agents.iter().find(|a| a["id"] == id).unwrap().clone();
    assert_eq!(by_id("template:my-custom")["readiness"], "hc_quiet");
    let pi = by_id("pi");
    let pi_base = pi["baseCommand"].as_array().unwrap();
    assert_eq!(pi_base.len(), 1);
    let pi_bin = Path::new(pi_base[0].as_str().unwrap())
        .file_name()
        .unwrap()
        .to_str()
        .unwrap();
    assert!(pi_bin == "pi" || pi_bin == "pi-real", "{pi_base:?}");
    let codex = by_id("codex");
    assert!(codex["baseCommand"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x == "--no-daemon"));
    let trae = by_id("template:trae");
    assert_eq!(trae["name"], "trae (hc template · quiet)");
    assert_eq!(trae["baseCommand"], json!(["trae"]));
}

#[test]
fn desktop_wake_create_show_and_decoupled_task_wait_round_trip() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let _sandbox = Sandbox::new();
    let app = build_app();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let invoke = |cmd, args| invoke_json(&webview, cmd, args);
    let ok = |cmd, args| invoke(cmd, args).unwrap_or_else(|error| panic!("{cmd}: {error}"));
    let bot = ok(
        "bot_create",
        json!({"name": "scheduler", "command": ["echo", "ok"]}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let snap = ok("workspace_snapshot", json!({}));
    let direct_project = snap["bots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == bot)
        .unwrap()["directProjectId"]
        .as_str()
        .unwrap()
        .to_owned();

    // Bot-owned recurring schedule on its direct project.
    let sched = ok(
        "wake_create",
        json!({
            "project": direct_project,
            "text": "Morning summary",
            "cron": "0 9 * * *",
            "tz": "Asia/Shanghai",
            "to": [bot],
            "idempotencyKey": "sched-1"
        }),
    );
    let sched_seq = sched["seq"].as_u64().unwrap();
    let shown = ok(
        "wake_show",
        json!({"project": direct_project, "wakeSeq": sched_seq}),
    );
    assert_eq!(shown["life"], "routine");
    assert_eq!(shown["schedule"]["kind"], "cron");
    ok(
        "wake_pause",
        json!({"project": direct_project, "wakeSeq": sched_seq}),
    );
    assert_eq!(
        ok(
            "wake_show",
            json!({"project": direct_project, "wakeSeq": sched_seq})
        )["paused"],
        true
    );
    ok(
        "wake_resume",
        json!({"project": direct_project, "wakeSeq": sched_seq}),
    );
    assert_eq!(
        ok(
            "wake_show",
            json!({"project": direct_project, "wakeSeq": sched_seq})
        )["paused"],
        false
    );

    // Task-bound wait on a decoupled Project (zero project roster bots).
    let project = ok("project_create", json!({"title": "Board"}))["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let task = ok(
        "task_create",
        json!({"project": project, "title": "Await reply"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(
        "task_status",
        json!({"task": task, "set": "in_progress", "text": "Started"}),
    );
    let wait = ok(
        "wake_create",
        json!({
            "project": project,
            "task": task,
            "text": "Wait 30m for reply",
            "inSecs": 1800,
            "to": [bot],
            "idempotencyKey": "wait-1"
        }),
    );
    let wait_seq = wait["seq"].as_u64().unwrap();
    let task_view = ok("task_detail", json!({"task": task}));
    assert_eq!(task_view["status"], "waiting");
    assert_eq!(task_view["waitingWake"]["seq"], wait_seq);
    assert_eq!(task_view["waitingWake"]["task"], task);
    assert_eq!(task_view["waitingWake"]["life"], "wait");
    ok(
        "wake_cancel",
        json!({"project": project, "wakeSeq": wait_seq}),
    );
    let resumed = ok("task_detail", json!({"task": task}));
    assert_eq!(resumed["status"], "in_progress");
    assert!(resumed["waitingWake"].is_null());
}

#[test]
fn desktop_task_bot_sessions_project_warm_direct_session_and_terminal_target() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let sandbox = Sandbox::new();
    let app = build_app();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let invoke = |cmd, args| invoke_json(&webview, cmd, args);
    let ok = |cmd, args| invoke(cmd, args).unwrap_or_else(|error| panic!("{cmd}: {error}"));

    let bot_row = ok(
        "bot_create",
        json!({"name": "Builder", "command": ["/bin/false"]}),
    );
    let bot = identifier(&bot_row);
    let direct = bot_row["directProjectId"].as_str().unwrap();
    let project = ok("project_create", json!({"title": "Board"}));
    let project = identifier(&project);
    let task = ok(
        "task_create",
        json!({"project": project, "title": "Unified warm session", "assignBots": [bot], "handoff": true}),
    );
    let task = identifier(&task);

    // task_detail includes botSessions pointing to the Bot's Direct Project warm session.
    let store = Store::open(&sandbox.root).unwrap();
    let expected_panel = tearoom::collab::panel_name(store.root(), direct, bot).unwrap();
    let detail = ok("task_detail", json!({"task": task}));
    let sessions = detail["botSessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["bot"], bot);
    assert_eq!(sessions[0]["panel"], expected_panel);
    assert_eq!(sessions[0]["unread"], 1);
    assert_eq!(sessions[0]["live"], false);

    // Launch a live hc terminal for the Bot's Direct Project and inspect/attach via both { project, bot } and { task, bot }.
    sandbox.hc(&["ls", "--json"]);
    let workspace = tearoom::collab::workspace_label(store.root()).unwrap();
    let client = tearoom::hc::HcClient::new(&sandbox.socket);
    let live_direct_bot = client
        .call_existing(
            "terminal.run",
            json!({
                "name": expected_panel,
                "labels": {
                    "tearoom.workspace": workspace,
                    "tearoom.project": tearoom::collab::stable_label(direct),
                    "tearoom.bot": tearoom::collab::stable_label(bot)
                },
                "argv": ["/bin/sh", "-c", r#"printf '\033]7501;state=idle\007'; exec sleep 60"#],
                "no_parent": true
            }),
            std::time::Duration::from_secs(8),
        )
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(9);
    loop {
        let info = ok("panel_info", json!({"task": task, "bot": bot}));
        if info["live"] == true && info["status"] == "idle" {
            assert_eq!(info["panel"], expected_panel);
            assert_eq!(info["address"], live_direct_bot["address"]);
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{info}");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let attached = ok(
        "attach_panel",
        json!({"task": task, "bot": bot, "cols": 80, "rows": 24, "on": "__CHANNEL__:1"}),
    );
    assert_eq!(attached["panel"], expected_panel);
    ok("detach_panel", json!({"session": attached["session"]}));

    // project_new_session on Direct Project requires confirm, stops the panel, and acks unread mail.
    assert!(invoke(
        "project_new_session",
        json!({"project": direct, "bot": bot})
    )
    .is_err());
    let reset = ok(
        "project_new_session",
        json!({"project": direct, "bot": bot, "confirm": true}),
    );
    assert_eq!(reset["new_session"], true);
    assert_eq!(reset["acknowledged"], 1);
    let after_reset = ok("panel_info", json!({"project": direct, "bot": bot}));
    assert_eq!(after_reset["live"], false);
    let detail_after = ok("task_detail", json!({"task": task}));
    assert_eq!(detail_after["botSessions"][0]["unread"], 0);
}

#[test]
fn desktop_direct_session_attention_does_not_double_count_across_tasks() {
    struct MissingRuntime;
    impl tearoom::collab::runtime::Runtime for MissingRuntime {
        fn status(&self, _: &str) -> anyhow::Result<tearoom::collab::runtime::PanelStatus> {
            Ok(tearoom::collab::runtime::PanelStatus::Missing)
        }
        fn launch(&self, _: &str, _: &str, _: &tearoom::core::Bot, _: &Path) -> anyhow::Result<()> {
            Ok(())
        }
        fn stop(&self, _: &str) -> anyhow::Result<()> {
            Ok(())
        }
        fn stop_project(&self, _: &str) -> anyhow::Result<Vec<String>> {
            Ok(Vec::new())
        }
        fn submit(
            &self,
            _: &str,
            _: &str,
            _: tearoom::collab::runtime::PanelStatus,
        ) -> anyhow::Result<tearoom::collab::runtime::SubmitResult> {
            Ok(tearoom::collab::runtime::SubmitResult::default())
        }
    }

    let _guard = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let sandbox = Sandbox::new();
    let app = build_app();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let ok = |cmd, args| {
        invoke_json(&webview, cmd, args).unwrap_or_else(|error| panic!("{cmd}: {error}"))
    };

    let bot_row = ok(
        "bot_create",
        json!({"name": "Builder", "command": ["/bin/false"]}),
    );
    let bot = identifier(&bot_row);
    let direct = bot_row["directProjectId"].as_str().unwrap();
    let project = ok("project_create", json!({"title": "Board"}));
    let project = identifier(&project);
    let task1 = ok(
        "task_create",
        json!({"project": project, "title": "First assigned task", "assignBots": [bot], "handoff": true}),
    );
    let task1 = identifier(&task1);
    let task2 = ok(
        "task_create",
        json!({"project": project, "title": "Second assigned task", "assignBots": [bot]}),
    );
    let _task2 = identifier(&task2);

    let store = Store::open(&sandbox.root).unwrap();
    let mut pump = tearoom::collab::inbox::InboxPump::default();
    for tick in 1..=4_u64 {
        pump.tick(&store, &MissingRuntime, tick * 1_000, 1_800_000)
            .unwrap();
    }

    // Direct Project mailbox attention surfaces on the Bot, NOT duplicated onto unrelated Tasks.
    let expected_panel = tearoom::collab::panel_name(store.root(), direct, bot).unwrap();
    sandbox.hc(&["ls", "--json"]);
    let workspace = tearoom::collab::workspace_label(store.root()).unwrap();
    let client = tearoom::hc::HcClient::new(&sandbox.socket);
    client
        .call_existing(
            "terminal.run",
            json!({
                "name": expected_panel,
                "labels": {
                    "tearoom.workspace": workspace,
                    "tearoom.project": tearoom::collab::stable_label(direct),
                    "tearoom.bot": tearoom::collab::stable_label(bot)
                },
                "argv": ["/bin/sh", "-c", r#"printf '\033]7501;state=blocked:kind=permission\007'; exec sleep 60"#],
                "no_parent": true
            }),
            std::time::Duration::from_secs(8),
        )
        .unwrap();

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(9);
    loop {
        let snap = ok("workspace_snapshot", json!({}));
        let bot_card = &snap["bots"][0];
        if bot_card["status"] == "blocked"
            && !bot_card["attention"].as_str().unwrap_or("").is_empty()
        {
            let card = &snap["projects"][0];
            assert_eq!(card["counts"]["needsYou"], 0);
            assert_eq!(card["tasks"][0]["needsYou"], json!([]));
            assert_eq!(card["tasks"][1]["needsYou"], json!([]));
            assert!(card["tasks"][0].get("botThreads").is_none());
            assert!(card["tasks"][1].get("botThreads").is_none());

            // Meanwhile task_detail still reflects the assigned Bot's warm Direct session state.
            let detail = ok("task_detail", json!({"task": task1}));
            assert_eq!(detail["botSessions"][0]["status"], "blocked");
            assert!(!detail["botSessions"][0]["attention"]
                .as_str()
                .unwrap_or("")
                .is_empty());
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{snap}");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    let has_bot_reason = |list: &Value, kind: &str| {
        list.as_array()
            .is_some_and(|items| items.iter().any(|r| r["reason"] == kind && r["bot"] == bot))
    };
    let direct_view = ok("project_detail", json!({"project": direct}));
    assert!(has_bot_reason(&direct_view["needsYou"], "attention"));
    assert!(has_bot_reason(&direct_view["needsYou"], "blocked"));
    let project_view = ok("project_detail", json!({"project": project}));
    assert_eq!(project_view["needsYou"], json!([]));

    let cli_task: Value = serde_json::from_slice(
        &sandbox
            .cli(&["task", "show", "--task", task1, "--observe"])
            .stdout,
    )
    .unwrap();
    assert_eq!(cli_task["needs_you"], json!([]));
    assert_eq!(cli_task["botSessions"][0]["status"], "blocked");
    assert!(!cli_task["botSessions"][0]["attention"]
        .as_str()
        .unwrap_or("")
        .is_empty());
    let cli_direct: Value = serde_json::from_slice(
        &sandbox
            .cli(&["project", "show", "--project", direct, "--observe"])
            .stdout,
    )
    .unwrap();
    assert!(has_bot_reason(&cli_direct["needs_you"], "attention"));
    assert!(has_bot_reason(&cli_direct["needs_you"], "blocked"));
    let cli_project: Value = serde_json::from_slice(
        &sandbox
            .cli(&["project", "show", "--project", project, "--observe"])
            .stdout,
    )
    .unwrap();
    assert_eq!(cli_project["needs_you"], json!([]));
}

#[test]
fn desktop_ipc_task_workspace_and_worktree_prompt_policy() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let sandbox = Sandbox::new();
    let app = build_app();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let ok = |cmd: &str, args: Value| -> Value {
        invoke_json(&webview, cmd, args).unwrap_or_else(|e| panic!("IPC {cmd} failed: {e}"))
    };

    let project_val = ok("project_create", json!({"title": "Workspace Board"}));
    let project = identifier(&project_val);

    // Default Task workspace points to <TEAROOM_HOME>/tasks/<id>.
    let auto_val = ok(
        "task_create",
        json!({"project": project, "title": "Default workspace"}),
    );
    let auto_id = identifier(&auto_val);
    let auto_detail = ok("task_detail", json!({"task": auto_id}));
    let expected_auto = sandbox
        .root
        .join("tasks")
        .join(auto_id)
        .display()
        .to_string();
    assert!(auto_detail["workspace"].is_null(), "{auto_detail}");
    assert_eq!(auto_detail["workspaceDir"], expected_auto);

    // Bind a Git worktree directory as the Task workspace and verify branch detection + Worker default cwd.
    let repo = sandbox.temp.path().join("repo");
    let wt = sandbox.temp.path().join("wt-task-20");
    std::fs::create_dir_all(repo.join(".git/worktrees/wt-task-20")).unwrap();
    std::fs::write(repo.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::create_dir_all(&wt).unwrap();
    std::fs::write(
        wt.join(".git"),
        format!(
            "gitdir: {}\n",
            repo.join(".git/worktrees/wt-task-20").display()
        ),
    )
    .unwrap();
    std::fs::write(
        repo.join(".git/worktrees/wt-task-20/HEAD"),
        "ref: refs/heads/wt/task-20\n",
    )
    .unwrap();

    let wt_str = wt.display().to_string();
    ok("task_update", json!({"task": auto_id, "workspace": wt_str}));
    let bound_detail = ok("task_detail", json!({"task": auto_id}));
    assert_eq!(bound_detail["workspace"], wt_str);
    assert_eq!(bound_detail["workspaceDir"], wt_str);
    assert_eq!(bound_detail["workspaceBranch"], "wt/task-20");

    // A Worker spawned without --cwd inherits the Task's workspace.
    let spawned: Value = serde_json::from_slice(
        &sandbox
            .cli(&[
                "worker",
                "spawn",
                "--task",
                auto_id,
                "--command",
                "echo",
                "--prompt",
                "check cwd",
            ])
            .stdout,
    )
    .unwrap();
    assert_eq!(spawned["cwd"], wt_str, "{spawned}");

    // Resetting workspace with empty string falls back to tasks/<id>.
    ok("task_update", json!({"task": auto_id, "workspace": ""}));
    let reset_detail = ok("task_detail", json!({"task": auto_id}));
    assert!(reset_detail["workspace"].is_null(), "{reset_detail}");
    assert_eq!(reset_detail["workspaceDir"], expected_auto);
    assert!(reset_detail["workspaceBranch"].is_null(), "{reset_detail}");

    // Settings worktreePrompt toggle persists through worker_policy_update and workspace_snapshot.
    ok(
        "worker_policy_update",
        json!({
            "policy": {
                "defaultAgent": "pi",
                "allowCustomCommand": false,
                "worktreePrompt": true,
                "agents": { "pi": { "allowed": true, "model": null } }
            }
        }),
    );
    let snap = ok("workspace_snapshot", json!({}));
    assert_eq!(snap["workerPolicy"]["worktreePrompt"], true, "{snap}");

    // Theme config defaults in workspace_snapshot, persists to theme.toml, and preserves manual overrides.
    assert_eq!(snap["theme"]["appearance"], "system", "{snap}");
    assert_eq!(snap["theme"]["theme"], "celadon", "{snap}");
    let updated_theme = ok(
        "theme_update",
        json!({"appearance": "light", "theme": "celadon"}),
    );
    assert_eq!(updated_theme["appearance"], "light");
    assert_eq!(updated_theme["theme"], "celadon");
    let theme_path = sandbox.root.join("theme.toml");
    assert!(theme_path.is_file(), "expected {}", theme_path.display());
    std::fs::write(
        &theme_path,
        "appearance = \"light\"\ntheme = \"stone\"\n\n[dark]\naccent = \"#4EB5A6\"\n",
    )
    .unwrap();
    let updated_appearance = ok("theme_update", json!({"appearance": "dark"}));
    assert_eq!(updated_appearance["appearance"], "dark");
    assert_eq!(updated_appearance["theme"], "celadon");
    assert_eq!(updated_appearance["dark"]["accent"], "#4EB5A6");
    let snap_after_theme = ok("workspace_snapshot", json!({}));
    assert_eq!(snap_after_theme["theme"]["appearance"], "dark");
    assert_eq!(snap_after_theme["theme"]["theme"], "celadon");
    assert_eq!(snap_after_theme["theme"]["dark"]["accent"], "#4EB5A6");
}

#[test]
fn desktop_ipc_bot_side_threads_lifecycle_and_isolation() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let sandbox = Sandbox::new();
    let app = build_app();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let invoke = |cmd, args| invoke_json(&webview, cmd, args);
    let ok = |cmd, args| invoke(cmd, args).unwrap_or_else(|error| panic!("{cmd}: {error}"));

    let bot = ok(
        "bot_create",
        json!({"name": "TabsBot", "command": ["/bin/false"]}),
    );
    let bot_id = identifier(&bot).to_owned();
    let direct_id = bot["directProjectId"].as_str().unwrap().to_owned();

    let snap0 = ok("workspace_snapshot", json!({}));
    let threads0 = snap0["bots"][0]["threads"].as_array().unwrap();
    assert_eq!(threads0.len(), 1, "{snap0}");
    assert_eq!(threads0[0]["id"], direct_id);
    assert_eq!(threads0[0]["title"], "Main");
    assert_eq!(threads0[0]["kind"], "main");
    assert!(snap0["projects"].as_array().unwrap().is_empty());

    let side = ok("bot_thread_create", json!({"bot": bot_id}));
    let side_id = identifier(&side).to_owned();
    assert_eq!(side["title"], "Side 1", "{side}");
    assert_eq!(side["side_bot_id"], bot_id, "{side}");

    let snap1 = ok("workspace_snapshot", json!({}));
    assert!(
        snap1["projects"].as_array().unwrap().is_empty(),
        "side sessions must not pollute top-level projects: {snap1}"
    );
    let threads1 = snap1["bots"][0]["threads"].as_array().unwrap();
    assert_eq!(threads1.len(), 2, "{snap1}");
    assert_eq!(threads1[1]["id"], side_id);
    assert_eq!(threads1[1]["title"], "Side 1");
    assert_eq!(threads1[1]["kind"], "side");

    // Records written to Main and Side tabs remain completely isolated.
    ok(
        "project_send",
        json!({"project": direct_id, "text": "Main message", "quiet": true}),
    );
    ok(
        "project_send",
        json!({"project": side_id, "text": "Side tangent", "quiet": true}),
    );
    let main_records = ok("project_records", json!({"project": direct_id, "after": 0}));
    let side_records = ok("project_records", json!({"project": side_id, "after": 0}));
    let text_of = |rec: &Value| {
        rec["content"]
            .as_str()
            .or_else(|| rec["content"]["text"].as_str())
            .unwrap_or("")
            .to_owned()
    };
    assert_eq!(main_records["records"].as_array().unwrap().len(), 1);
    assert_eq!(text_of(&main_records["records"][0]), "Main message");
    assert_eq!(side_records["records"].as_array().unwrap().len(), 1);
    assert_eq!(text_of(&side_records["records"][0]), "Side tangent");

    // Renaming a side tab works via project_update and reflects in snapshot threads.
    ok(
        "project_update",
        json!({"project": side_id, "title": "Scratchpad"}),
    );
    let snap2 = ok("workspace_snapshot", json!({}));
    assert_eq!(snap2["bots"][0]["threads"][1]["title"], "Scratchpad");
    assert_eq!(snap2["bots"][0]["threads"][1]["recordCount"], 1);

    // CLI `bot thread list` reports Main + Side threads.
    let list_out = sandbox.cli(&["bot", "thread", "list", "--bot", &bot_id]);
    let list_lines: Vec<Value> = String::from_utf8(list_out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(list_lines.len(), 2);
    assert_eq!(list_lines[0]["kind"], "main");
    assert_eq!(list_lines[1]["kind"], "side");
    assert_eq!(list_lines[1]["title"], "Scratchpad");

    // Refuses closing Main direct chat or closing without confirmation.
    assert!(invoke(
        "bot_thread_close",
        json!({"project": direct_id, "confirm": true})
    )
    .is_err());
    assert!(invoke(
        "bot_thread_close",
        json!({"project": side_id, "confirm": false})
    )
    .is_err());

    // Closing the side tab deletes it while keeping Main intact.
    let closed = ok(
        "bot_thread_close",
        json!({"project": side_id, "confirm": true}),
    );
    assert_eq!(closed["closed"], true);
    assert_eq!(closed["deleted"], true);
    let snap3 = ok("workspace_snapshot", json!({}));
    assert_eq!(snap3["bots"][0]["threads"].as_array().unwrap().len(), 1);
    assert_eq!(
        ok("project_records", json!({"project": direct_id, "after": 0}))["records"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
