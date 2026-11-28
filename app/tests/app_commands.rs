//! Command-wiring regression tests: the real handlers run through the mock
//! runtime with the same state management as main.rs. This is the layer the
//! JS harness cannot see — a state that is managed with the wrong type shows
//! up here as an invoke failure instead of a blank window.
#![cfg(unix)]

use serde_json::{json, Value};
use std::path::Path;
use std::sync::Mutex;
use tauri::Manager;
use tearoom_app::commands::AppState;
use tearoom_app::terminal::TerminalState;

static CLI_ENV_LOCK: Mutex<()> = Mutex::new(());

/// Runs Git in a throwaway repository; a failing fixture is a failing test.
fn git(directory: &Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn stub_cli(dir: &std::path::Path) -> std::path::PathBuf {
    // The CLI owns the roster-minimum refusal; the stub speaks it so the
    // command layer's pass-through can be pinned end to end.
    let path = dir.join("tearoom-stub");
    std::fs::write(
        &path,
        "#!/bin/sh\necho 'a Room must keep at least one reusable role; add a replacement before removing the last role' >&2\nexit 1\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn build_app(config: &std::path::Path) -> tauri::App<tauri::test::MockRuntime> {
    // MockRuntime's build() does not run setup closures, so the states are
    // managed here — the same types main.rs manages, in the same order.
    let app = tauri::test::mock_builder()
        .invoke_handler(tearoom_app::handler())
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap();
    app.manage(std::sync::Arc::new(AppState::load(config.to_path_buf())));
    app.manage(std::sync::Arc::new(TerminalState::new()));
    app
}

fn invoke(
    webview: &tauri::WebviewWindow<tauri::test::MockRuntime>,
    command: &str,
    args: serde_json::Value,
) -> Result<tauri::ipc::InvokeResponseBody, serde_json::Value> {
    tauri::test::get_ipc_response(
        webview,
        tauri::webview::InvokeRequest {
            cmd: command.into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: tauri::ipc::InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: tauri::test::INVOKE_KEY.to_string(),
        },
    )
}

#[test]
fn commands_resolve_their_managed_state() {
    let _guard = CLI_ENV_LOCK.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("TEAROOM_CLI", stub_cli(dir.path()));
    let app = build_app(&dir.path().join("workspace.json"));
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();

    // The dashboard command: with a stub registry and an empty history it
    // still succeeds with a list — and it proves `Arc<AppState>` is managed
    // (the previous build failed right here with "state not managed").
    let body = invoke(&webview, "workspaces", json!({})).expect("workspaces must resolve");
    let body: serde_json::Value = body.deserialize().unwrap();
    assert!(body["workspaces"].is_array(), "{body}");

    // The panel-stream state is managed too: a bogus session errors
    // gracefully instead of panicking on missing state.
    let error = invoke(
        &webview,
        "terminal_resize",
        json!({ "session": 999, "cols": 80, "rows": 24 }),
    )
    .expect_err("a closed session must error");
    assert!(
        error.to_string().contains("closed"),
        "unexpected error: {error}"
    );
    std::env::remove_var("TEAROOM_CLI");
}

#[test]
fn room_records_reads_a_real_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let store = tearoom::store::Store::init(dir.path()).unwrap();
    let room = store.create_room("lobby", "").unwrap();
    store
        .append(
            &room.id,
            "tester",
            tearoom::core::AppendRequest {
                content: "\"hello from the records command\"",
                idempotency_key: "",
            },
        )
        .unwrap();
    let app = build_app(&dir.path().join("workspace.json"));
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();

    let body = invoke(
        &webview,
        "room_records",
        json!({ "root": dir.path(), "room": "lobby", "after": 0 }),
    )
    .expect("room_records must resolve");
    let body: serde_json::Value = body.deserialize().unwrap();
    let records = body["records"].as_array().expect("records array");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["author"], "tester");
}

#[test]
fn desktop_task_list_opens_without_project_and_accepts_shared_intake() {
    let _guard = CLI_ENV_LOCK.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let task_root = dir.path().join("task-home");
    let legacy_root = dir.path().join("legacy-project");
    let legacy = tearoom::store::Store::init(&legacy_root).unwrap();
    legacy.create_room("legacy Room", "").unwrap();
    let config = dir.path().join("workspace.json");
    std::fs::write(&config, json!({ "known": [legacy_root] }).to_string()).unwrap();
    std::env::set_var("TEAROOM_TASK_HOME", &task_root);
    let app = build_app(&config);
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let call = |command, args| -> serde_json::Value {
        invoke(&webview, command, args)
            .unwrap_or_else(|error| panic!("{command}: {error}"))
            .deserialize()
            .unwrap()
    };

    let dashboard = call("workspaces", json!({}));
    assert_eq!(dashboard["workspaces"], json!([]));
    assert_eq!(dashboard["taskWorkspace"]["rooms"], json!([]));
    assert!(!task_root.exists());

    // The same intake operation backs the external CLI and the desktop.
    let external = tearoom::tasks::create("External issue", Some("Context"), "external").unwrap();
    let desktop = call(
        "create_task",
        json!({ "title": "Desktop task", "note": "First note", "author": "me" }),
    );
    let desktop_id = desktop["room"]["id"].as_str().unwrap();
    assert_eq!(desktop["room"]["roles"], json!([]));
    assert_eq!(desktop["room"]["progress"], "todo");
    assert!(desktop["room"]["directory"].is_null());
    assert!(!task_root.join("work").exists());

    let bound = call(
        "task_bind_directory",
        json!({ "room": desktop_id, "kind": "managed" }),
    );
    let path = task_root
        .canonicalize()
        .unwrap()
        .join("work")
        .join(desktop_id);
    assert_eq!(bound["directory"], json!(path));
    assert!(path.is_dir());
    let unavailable = path.join("not-found");
    assert!(invoke(
        &webview,
        "task_bind_directory",
        json!({ "room": desktop_id, "kind": "existing", "directory": unavailable }),
    )
    .is_err());

    let dashboard = call("workspaces", json!({}));
    let rooms = dashboard["taskWorkspace"]["rooms"].as_array().unwrap();
    assert_eq!(rooms.len(), 2);
    let external_room = rooms.iter().find(|room| room["id"] == external.id).unwrap();
    assert_eq!(external_room["last"]["text"], "Context");
    let desktop_room = rooms.iter().find(|room| room["id"] == desktop_id).unwrap();
    assert_eq!(desktop_room["last"]["text"], "First note");
    assert_eq!(desktop_room["directory"], bound["directory"]);
    // "Use task directory" stores the managed location, and the header can tell.
    assert_eq!(desktop_room["directoryKind"], "managed");
    assert!(desktop_room.get("directoryMissing").is_none());
    assert!(!legacy_root.join("work").exists());

    let store = tearoom::tasks::open().unwrap().unwrap();
    let evidence = store
        .append(
            &external.id,
            "reviewer",
            tearoom::core::AppendRequest {
                content: r#"{"text":"All checks passed.","room_progress":"delivered"}"#,
                idempotency_key: "",
            },
        )
        .unwrap();
    store
        .append(
            &external.id,
            "external",
            tearoom::core::AppendRequest {
                content: r#""Follow-up filed.""#,
                idempotency_key: "",
            },
        )
        .unwrap();
    let dashboard = call("workspaces", json!({}));
    let delivered = dashboard["taskWorkspace"]["rooms"]
        .as_array()
        .unwrap()
        .iter()
        .find(|room| room["id"] == external.id)
        .unwrap();
    assert_eq!(delivered["progress"], "delivered");
    assert_eq!(delivered["last"]["text"], "Follow-up filed.");
    assert_eq!(delivered["outcome"]["seq"], json!(evidence.seq));
    assert_eq!(delivered["outcome"]["text"], "All checks passed.");
    std::env::remove_var("TEAROOM_TASK_HOME");
}

#[test]
fn task_list_tells_directory_kinds_apart_and_reports_a_missing_directory() {
    let _guard = CLI_ENV_LOCK.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    std::env::set_var("TEAROOM_TASK_HOME", base.join("task-home"));
    let app = build_app(&base.join("workspace.json"));
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let call = |command, args| -> Value {
        invoke(&webview, command, args)
            .unwrap_or_else(|error| panic!("{command}: {error}"))
            .deserialize()
            .unwrap()
    };
    // What the task list says about one task, read like the window reads it.
    let listed = |id: &str| {
        call("workspaces", json!({}))["taskWorkspace"]["rooms"]
            .as_array()
            .unwrap()
            .iter()
            .find(|room| room["id"] == id)
            .cloned()
            .unwrap()
    };
    let create = |title: &str| {
        call(
            "create_task",
            json!({ "title": title, "note": "Reproduce it first.", "author": "me" }),
        )["room"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let bind = |room: &str, kind: &str, directory: Option<&Path>| {
        call(
            "task_bind_directory",
            json!({ "room": room, "kind": kind, "directory": directory }),
        );
        listed(room)
    };

    // A durable directory allocated for unbound work is the managed location:
    // nothing is stored, yet the list knows what the directory is.
    let unbound = create("Triage support report");
    let allocated = base.join("task-home").join("work").join(&unbound);
    std::fs::create_dir_all(&allocated).unwrap();
    let room = listed(&unbound);
    assert_eq!(room["directory"], json!(allocated));
    assert_eq!(room["directoryKind"], "managed");
    assert_eq!(room["directoryBranch"], Value::Null);

    let task = create("Fix Room search");
    let folder = base.join("plain folder");
    std::fs::create_dir(&folder).unwrap();
    let room = bind(&task, "existing", Some(&folder));
    assert_eq!(room["directoryKind"], "folder");
    assert_eq!(room["directoryBranch"], Value::Null);
    assert!(room.get("directoryMissing").is_none());

    // The project's own checkout and a linked worktree share a basename: only
    // the kind and the branch tell them apart.
    let checkout = base.join("own").join("tearoom");
    let worktree = base.join("linked").join("tearoom");
    std::fs::create_dir_all(checkout.parent().unwrap()).unwrap();
    std::fs::create_dir_all(worktree.parent().unwrap()).unwrap();
    std::fs::create_dir(&checkout).unwrap();
    git(&checkout, &["init", "-q", "-b", "main"]);
    git(
        &checkout,
        &[
            "-c",
            "user.name=Tearoom Test",
            "-c",
            "user.email=tearoom@example.test",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "--allow-empty",
            "-m",
            "Initial",
        ],
    );
    let room = bind(&task, "existing", Some(&checkout));
    assert_eq!(room["directoryKind"], "checkout");
    assert_eq!(room["directoryBranch"], "main");

    git(
        &checkout,
        &[
            "worktree",
            "add",
            "--quiet",
            "-b",
            "fix/room-search",
            "--",
            worktree.to_str().unwrap(),
        ],
    );
    let room = bind(&task, "existing", Some(&worktree));
    assert_eq!(room["directoryKind"], "worktree");
    assert_eq!(room["directoryBranch"], "fix/room-search");

    // Once deleted, the list carries the launch's own refusal as the reason.
    std::fs::remove_dir_all(&worktree).unwrap();
    let room = listed(&task);
    assert_eq!(room["directory"], json!(worktree));
    assert_eq!(room["directoryMissing"], true);
    assert_eq!(
        room["directoryError"],
        format!(
            "task directory is unavailable: {}; bind it again before starting the Agent",
            worktree.display()
        )
    );
    assert!(room.get("directoryKind").is_none());
    std::env::remove_var("TEAROOM_TASK_HOME");
}

#[test]
fn desktop_kickoff_and_role_commands_resolve_through_the_handler() {
    let _guard = CLI_ENV_LOCK.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = build_app(&dir.path().join("workspace.json"));
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();

    let agents =
        invoke(&webview, "available_agents", json!({})).expect("available_agents must resolve");
    let agents: serde_json::Value = agents.deserialize().unwrap();
    assert!(agents.is_array(), "{agents}");

    let task_home = dir.path().join("task-home");
    std::env::set_var("TEAROOM_TASK_HOME", &task_home);
    let role_stub = dir.path().join("tearoom-role-stub");
    std::fs::write(
        &role_stub,
        "#!/bin/sh\necho '{\"name\":\"builder\",\"role\":{}}'\n",
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&role_stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::env::set_var("TEAROOM_CLI", &role_stub);
    let boot =
        invoke(&webview, "bootstrap_agents", json!({})).expect("bootstrap_agents must resolve");
    let boot: serde_json::Value = boot.deserialize().unwrap();
    assert!(boot["agents"].is_array(), "{boot}");

    let err = invoke(
        &webview,
        "update_project_role",
        json!({ "root": dir.path(), "name": "", "instructions": "focus on tests", "model": null }),
    )
    .expect_err("blank role name must fail cleanly");
    assert!(err.to_string().contains("role name is required"), "{err}");
    std::env::remove_var("TEAROOM_TASK_HOME");

    std::env::set_var("TEAROOM_CLI", stub_cli(dir.path()));
    let store = tearoom::store::Store::init(dir.path()).unwrap();
    store.create_room("solo", "").unwrap();
    tearoom::collab::Config::update(store.root(), |config| {
        config.roles.insert(
            "builder".into(),
            tearoom::collab::Role {
                agent_type: "probe".into(),
                command: vec!["true".into()],
                ..Default::default()
            },
        );
        config.rooms.insert(
            "solo".into(),
            tearoom::collab::RoomRoles {
                roles: vec!["builder".into()],
                ..Default::default()
            },
        );
        Ok(())
    })
    .unwrap();
    let remove_last = invoke(
        &webview,
        "update_room_roles",
        json!({
            "root": dir.path(),
            "room": "solo",
            "add": [],
            "remove": ["builder"],
            "coordinator": null
        }),
    )
    .expect_err("update_room_roles must surface the CLI's refusal verbatim");
    assert!(
        remove_last
            .to_string()
            .contains("a Room must keep at least one reusable role; add a replacement before removing the last role"),
        "unexpected error: {remove_last}"
    );
    std::env::remove_var("TEAROOM_CLI");
}

#[test]
#[ignore = "runs a real Agent (TEAROOM_E5_AGENT=pi|codex) through the desktop Tauri IPC handlers in an isolated environment"]
fn desktop_task_workspace_e5_with_real_agent() {
    use std::process::Command;
    use std::time::{Duration, Instant};

    let _guard = CLI_ENV_LOCK.lock().unwrap();
    let agent = std::env::var("TEAROOM_E5_AGENT").unwrap_or_else(|_| "claude".to_owned());
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let cli = repo_root.join("bin/tearoom");
    assert!(cli.is_file(), "build bin/tearoom first with `make cli`");

    let sandbox = tempfile::Builder::new()
        .prefix("tr-e5-app-")
        .tempdir_in("/private/tmp")
        .unwrap();
    let base = sandbox.path().canonicalize().unwrap();
    let outside = base.join("outside");
    let task_home = base.join("catalog");
    let service_dir = base.join("service");
    let hc_socket = base.join("hc.sock");
    let hc_session = base.file_name().unwrap().to_str().unwrap().to_owned();
    std::fs::create_dir_all(&outside).unwrap();

    struct EnvGuard {
        cli: std::path::PathBuf,
        vars: Vec<(&'static str, Option<std::ffi::OsString>)>,
    }
    impl Drop for EnvGuard {
        fn drop(&mut self) {
            let _ = Command::new(&self.cli).args(["service", "stop"]).output();
            let _ = Command::new(&self.cli)
                .args(["hc", "server", "stop", "--json"])
                .output();
            for (k, v) in self.vars.drain(..) {
                match v {
                    Some(val) => std::env::set_var(k, val),
                    None => std::env::remove_var(k),
                }
            }
        }
    }

    let keys = [
        "TEAROOM_CLI",
        "TEAROOM_TASK_HOME",
        "TEAROOM_SERVICE_DIR",
        "HC_SOCKET",
        "HC_SESSION",
        "XDG_RUNTIME_DIR",
        "HC_TERMINAL",
        "HC_TERM",
    ];
    let saved = keys
        .iter()
        .map(|k| (*k, std::env::var_os(k)))
        .collect::<Vec<_>>();
    std::env::set_var("TEAROOM_CLI", &cli);
    std::env::set_var("TEAROOM_TASK_HOME", &task_home);
    std::env::set_var("TEAROOM_SERVICE_DIR", &service_dir);
    std::env::set_var("HC_SOCKET", &hc_socket);
    std::env::set_var("HC_SESSION", &hc_session);
    std::env::set_var("XDG_RUNTIME_DIR", &base);
    std::env::remove_var("HC_TERMINAL");
    std::env::remove_var("HC_TERM");
    let _env_guard = EnvGuard {
        cli: cli.clone(),
        vars: saved,
    };

    let app = build_app(&base.join("workspace.json"));
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let call = |command: &str, args: Value| -> Value {
        invoke(&webview, command, args)
            .unwrap_or_else(|error| panic!("{command}: {error}"))
            .deserialize()
            .unwrap()
    };
    let run_cli = |args: &[&str]| -> std::process::Output {
        let out = Command::new(&cli)
            .current_dir(&outside)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "tearoom {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out
    };
    let service_running = || -> bool {
        let out = run_cli(&["service", "status"]);
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["running"] == true
    };
    let task_room = |id: &str| -> Value {
        call("workspaces", json!({}))["taskWorkspace"]["rooms"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .cloned()
            .unwrap()
    };
    let wait_reply = |room: &str, author: &str, after_seq: u64| -> Value {
        let deadline = Instant::now() + Duration::from_secs(90);
        while Instant::now() < deadline {
            let recs = call(
                "room_records",
                json!({ "root": &task_home, "room": room, "after": after_seq }),
            );
            if let Some(found) = recs["records"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["author"] == author)
            {
                return found.clone();
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        panic!(
            "timed out waiting for reply from {author} in {room}\nrecords={}\ndeliveries={}\nscreen={}",
            call("room_records", json!({ "root": &task_home, "room": room, "after": 0 })),
            String::from_utf8_lossy(&run_cli(&["--task-list", "collab", "deliveries"]).stdout),
            {
                let p = tearoom::collab::panel_name(&task_home.join(".tearoom"), room, author).unwrap();
                String::from_utf8_lossy(&run_cli(&["hc", "read", &p, "--lines", "40"]).stdout).into_owned()
            }
        );
    };
    let wait_panel_ready = |room: &str, role: &str| -> Value {
        let deadline = Instant::now() + Duration::from_secs(45);
        let mut trusted = false;
        loop {
            let info = call(
                "panel_info",
                json!({ "root": &task_home, "room": room, "role": role, "includeContext": true }),
            );
            if info["live"] == true {
                if agent == "claude" && info["status"] == "blocked" && !trusted {
                    assert_eq!(
                        task_room(room)["attentionRole"],
                        role,
                        "blocked Claude trust prompt must surface Needs you: {info}"
                    );
                    let panel = info["panel"].as_str().unwrap().to_owned();
                    let stream =
                        tearoom::hc::attach::attach(&hc_socket, &panel, 80, 24, 1000, |_| {})
                            .unwrap();
                    stream.write(b"\x1b[B\r").unwrap();
                    std::thread::sleep(Duration::from_millis(500));
                    stream.detach();
                    trusted = true;
                } else if info["status"] != "blocked" {
                    return info;
                }
            }
            assert!(
                Instant::now() < deadline,
                "{role} panel in {room} never became ready: {info}"
            );
            std::thread::sleep(Duration::from_millis(500));
        }
    };

    // 1. CLI intake appears in desktop dashboard without starting service.
    let cli_created: Value = serde_json::from_slice(
        &run_cli(&[
            "task",
            "add",
            "--title",
            "CLI intake task",
            "--note",
            "Shared note from CLI",
            "--as",
            "intake",
        ])
        .stdout,
    )
    .unwrap();
    let cli_id = cli_created["id"].as_str().unwrap().to_owned();
    assert!(!service_running());
    let cli_listed = task_room(&cli_id);
    assert_eq!(cli_listed["progress"], "todo");
    assert_eq!(cli_listed["roles"], json!([]));
    assert!(cli_listed["directory"].is_null());
    assert_eq!(cli_listed["last"]["text"], "Shared note from CLI");

    // 2. Desktop intake + unstaffed note + Bot setup + first assignment -> managed dir.
    let desk_a = call(
        "create_task",
        json!({ "title": "Desktop managed task", "note": "Initial desktop note", "author": "operator" }),
    );
    let room_a = desk_a["room"]["id"].as_str().unwrap().to_owned();
    assert_eq!(desk_a["room"]["progress"], "todo");
    call(
        "send_message",
        json!({ "root": &task_home, "room": &room_a, "text": "Unstaffed shared note.", "to": [], "author": "operator" }),
    );
    assert!(!service_running());
    assert_eq!(task_room(&room_a)["progress"], "todo");

    let agents = call("available_agents", json!({}));
    assert!(
        agents
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["id"] == agent.as_str()),
        "{agent} must be discovered: {agents}"
    );
    let saved_builder = call(
        "save_project_role",
        json!({
            "root": &task_home,
            "name": "builder",
            "agent": &agent,
            "instructions": "Implement the requested change concisely and reply in the Room.",
        }),
    );
    assert_eq!(saved_builder["roleOptions"][0]["agentType"], agent);
    assert!(task_home.join("bots/builder").is_dir());

    call(
        "update_room_roles",
        json!({ "root": &task_home, "room": &room_a, "add": ["builder"], "remove": [], "coordinator": null }),
    );
    assert!(!service_running());

    call(
        "send_message",
        json!({
            "root": &task_home,
            "room": &room_a,
            "text": "Create hello.txt in your current working directory containing exactly `desktop-e5-ok` followed by a newline. Do not change directory. Reply in this Room as builder with `pwd = <absolute path>`. Do not ask questions.",
            "to": ["builder"],
            "author": "operator",
        }),
    );
    assert!(service_running());
    assert_eq!(task_room(&room_a)["progress"], "in_progress");

    // Observe live panel_info & clear any one-time Claude trust prompt via terminal.attach.
    let live_info = wait_panel_ready(&room_a, "builder");
    let panel_a = live_info["panel"].as_str().unwrap().to_owned();
    let expected_managed = task_home.join("work").join(&room_a);
    assert_eq!(
        Path::new(live_info["directory"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        expected_managed
    );
    let bytes_seen = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let bytes_clone = bytes_seen.clone();
    let stream = tearoom::hc::attach::attach(&hc_socket, &panel_a, 80, 24, 1000, move |event| {
        if let tearoom::hc::attach::PanelEvent::Data(data) = event {
            bytes_clone.fetch_add(data.len(), std::sync::atomic::Ordering::Relaxed);
        }
    })
    .unwrap();
    eprintln!("e5-app: waiting for builder reply in room_a={room_a} panel={panel_a}");
    let reply_a = wait_reply(&room_a, "builder", 0);
    eprintln!("e5-app: room_a replied: {reply_a}");
    stream.detach();
    assert!(
        bytes_seen.load(std::sync::atomic::Ordering::Relaxed) > 0,
        "terminal.attach must receive real PTY output"
    );
    assert_eq!(
        std::fs::read_to_string(expected_managed.join("hello.txt"))
            .unwrap()
            .trim(),
        "desktop-e5-ok"
    );
    assert_eq!(task_room(&room_a)["directoryKind"], "managed");
    let cli_read_a =
        String::from_utf8_lossy(&run_cli(&["--task-list", "read", "--room", &room_a]).stdout)
            .into_owned();
    assert!(cli_read_a.contains(reply_a["content"]["text"].as_str().unwrap_or("")));

    // 3. Worktree task + late reviewer + rebind + deliver + reopen.
    let repo = base.join("repo");
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("README.md"), "desktop e5 repo\n").unwrap();
    git(&repo, &["add", "README.md"]);
    git(
        &repo,
        &[
            "-c",
            "user.name=e5",
            "-c",
            "user.email=e5@example.com",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            "chore: seed",
        ],
    );
    let desk_b = call(
        "create_task",
        json!({ "title": "Desktop worktree task", "author": "operator" }),
    );
    let room_b = desk_b["room"]["id"].as_str().unwrap().to_owned();
    let inspected = call("task_worktrees", json!({ "directory": &repo }));
    assert!(inspected["primary"].is_string(), "{inspected}");
    let created_wt = call(
        "task_create_worktree",
        json!({ "room": &room_b, "directory": &repo, "branch": "fix/desktop-e5" }),
    );
    let wt_path = Path::new(created_wt["directory"].as_str().unwrap()).to_path_buf();
    let listed_b = task_room(&room_b);
    assert_eq!(listed_b["directoryKind"], "worktree");
    assert_eq!(listed_b["directoryBranch"], "fix/desktop-e5");

    call(
        "update_room_roles",
        json!({ "root": &task_home, "room": &room_b, "add": ["builder"], "remove": [], "coordinator": null }),
    );
    call(
        "send_message",
        json!({
            "root": &task_home,
            "room": &room_b,
            "text": "Create note.md containing exactly `worktree-desktop-ok` followed by a newline, stage and commit it with message `test: desktop e5` (using `git -c user.name=e5 -c user.email=e5@example.com -c commit.gpgsign=false commit ...`), then reply in this Room as builder with `head = <git rev-parse HEAD>` and `branch = <git branch --show-current>`. Do not ask questions.",
            "to": ["builder"],
            "author": "operator",
        }),
    );
    let _ = wait_panel_ready(&room_b, "builder");
    let reply_b = wait_reply(&room_b, "builder", 0);
    let seq_b = reply_b["seq"].as_u64().unwrap();
    assert_eq!(
        std::fs::read_to_string(wt_path.join("note.md"))
            .unwrap()
            .trim(),
        "worktree-desktop-ok"
    );
    assert!(!repo.join("note.md").exists());

    call(
        "save_project_role",
        json!({
            "root": &task_home,
            "name": "reviewer",
            "agent": &agent,
            "instructions": "Review independently without modifying any files.",
        }),
    );
    call(
        "update_room_roles",
        json!({ "root": &task_home, "room": &room_b, "add": ["reviewer"], "remove": [], "coordinator": null }),
    );
    let pre_rev = call(
        "panel_info",
        json!({ "root": &task_home, "room": &room_b, "role": "reviewer", "includeContext": true }),
    );
    assert_eq!(pre_rev["live"], false);

    call(
        "send_message",
        json!({
            "root": &task_home,
            "room": &room_b,
            "text": "Review builder's reply in this Room. Verify the commit exists on the current branch and note.md contains worktree-desktop-ok without editing anything. Reply as reviewer with `verdict = PASS` or `FAIL` and the commands you ran.",
            "to": ["reviewer"],
            "author": "operator",
        }),
    );
    let _ = wait_panel_ready(&room_b, "reviewer");
    let reply_r = wait_reply(&room_b, "reviewer", seq_b);
    assert!(
        reply_r["content"]["text"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .contains("pass"),
        "expected PASS verdict from reviewer: {reply_r}"
    );
    let rev_info = call(
        "panel_info",
        json!({ "root": &task_home, "room": &room_b, "role": "reviewer", "includeContext": true }),
    );
    let bld_info = call(
        "panel_info",
        json!({ "root": &task_home, "room": &room_b, "role": "builder", "includeContext": true }),
    );
    assert_eq!(rev_info["live"], true);
    assert_ne!(rev_info["panel"], bld_info["panel"]);
    assert_eq!(rev_info["branch"], "fix/desktop-e5");

    // Rebind keeps history, files, and active Agent cwd.
    let before_count = call(
        "room_records",
        json!({ "root": &task_home, "room": &room_b, "after": 0 }),
    )["records"]
        .as_array()
        .unwrap()
        .len();
    call(
        "task_bind_directory",
        json!({ "room": &room_b, "kind": "managed" }),
    );
    let after_count = call(
        "room_records",
        json!({ "root": &task_home, "room": &room_b, "after": 0 }),
    )["records"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(before_count, after_count);
    assert!(wt_path.join("note.md").is_file());
    let bld_after_rebind = call(
        "panel_info",
        json!({ "root": &task_home, "room": &room_b, "role": "builder", "includeContext": true }),
    );
    assert_eq!(
        Path::new(bld_after_rebind["directory"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        wt_path.canonicalize().unwrap()
    );

    // Deliver & Reopen through desktop send_message.
    call(
        "send_message",
        json!({
            "root": &task_home,
            "room": &room_b,
            "text": "Desktop E5 evidence verified by reviewer.",
            "to": [],
            "author": "operator",
            "roomProgress": "delivered",
        }),
    );
    assert_eq!(task_room(&room_b)["progress"], "delivered");
    let show_delivered: Value = serde_json::from_slice(
        &run_cli(&["--task-list", "room", "show", "--room", &room_b]).stdout,
    )
    .unwrap();
    assert_eq!(show_delivered["progress"], "delivered");
    call(
        "send_message",
        json!({
            "root": &task_home,
            "room": &room_b,
            "text": "Reopen check from desktop.",
            "to": [],
            "author": "operator",
            "roomProgress": "reopened",
        }),
    );
    assert_eq!(task_room(&room_b)["progress"], "in_progress");

    // 4. Missing directory repair state and resume after rebind.
    let gone = base.join("gone-dir");
    std::fs::create_dir(&gone).unwrap();
    let desk_c = call(
        "create_task",
        json!({ "title": "Desktop repair task", "author": "operator" }),
    );
    let room_c = desk_c["room"]["id"].as_str().unwrap().to_owned();
    call(
        "task_bind_directory",
        json!({ "room": &room_c, "kind": "existing", "directory": &gone }),
    );
    call(
        "update_room_roles",
        json!({ "root": &task_home, "room": &room_c, "add": ["builder"], "remove": [], "coordinator": null }),
    );
    std::fs::remove_dir(&gone).unwrap();
    let missing_room = task_room(&room_c);
    assert_eq!(missing_room["directoryMissing"], true);
    assert!(missing_room["directoryError"]
        .as_str()
        .unwrap()
        .contains("bind it again"));
    call(
        "send_message",
        json!({
            "root": &task_home,
            "room": &room_c,
            "text": "Reply in this Room as builder with exactly `REPAIRED_OK`. Do not ask questions.",
            "to": ["builder"],
            "author": "operator",
        }),
    );
    std::thread::sleep(Duration::from_secs(3));
    let blocked_panel = call(
        "panel_info",
        json!({ "root": &task_home, "room": &room_c, "role": "builder", "includeContext": true }),
    );
    assert_eq!(blocked_panel["live"], false);
    assert!(blocked_panel["launchError"]
        .as_str()
        .unwrap_or("")
        .contains("bind it again"));
    call(
        "task_bind_directory",
        json!({ "room": &room_c, "kind": "managed" }),
    );
    let _ = wait_panel_ready(&room_c, "builder");
    let repaired_reply = wait_reply(&room_c, "builder", 0);
    assert!(repaired_reply["content"]["text"]
        .as_str()
        .unwrap_or("")
        .to_uppercase()
        .contains("REPAIRED_OK"));
}
