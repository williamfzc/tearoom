//! Format-6 binary and SQLite checks across independent CLI processes.
#![cfg(unix)]

use rusqlite::Connection;
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn cli(root: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tearoom"));
    cmd.env("TEAROOM_HOME", root.join("workspace"))
        .env("HOME", root.join("home"))
        .env("TEAROOM_SERVICE_DIR", root.join("service"))
        .env("TEAROOM_HC_AUTOSTART", "0")
        .env("HC_SOCKET", root.join("absent-hc.sock"))
        .env_remove("TEAROOM_WORKER")
        .env_remove("TEAROOM_ACTOR")
        .env_remove("TEAROOM_PROJECT");
    cmd
}

fn run(root: &Path, args: &[&str]) -> Output {
    cli(root).args(args).output().unwrap()
}

fn ok(root: &Path, args: &[&str]) -> Value {
    let out = run(root, args);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap_or(Value::Null)
}

fn db(root: &Path) -> Connection {
    Connection::open(root.join("workspace/tearoom.sqlite")).unwrap()
}

fn seed(root: &Path) -> (String, String, String) {
    let bot = ok(
        root,
        &["bot", "create", "--name", "lead", "--command", "/bin/false"],
    );
    let project = ok(
        root,
        &["project", "create", "--title", "Project", "--bot", "lead"],
    );
    let task = ok(
        root,
        &["task", "create", "--project", "Project", "--title", "Task"],
    );
    (id(&project), id(&task), id(&bot))
}

fn id(row: &Value) -> String {
    row["id"]
        .as_str()
        .unwrap_or_else(|| panic!("missing id: {row}"))
        .to_owned()
}

#[test]
fn project_folder_survives_rename_and_is_shared_by_task_lookups() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, task, bot) = seed(root);
    let folder = root.join("workspace/projects").join(&project);
    let show = || ok(root, &["project", "show", "--project", &project]);
    let before = show();
    assert_eq!(before["projectDir"], serde_json::json!(folder));
    assert_eq!(before["filesDir"], serde_json::json!(folder.join("files")));
    assert!(folder.join("files").is_dir());
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    fs::create_dir(folder.join("My notes")).unwrap();
    let note = folder.join("My notes/plan.md");
    fs::write(&note, "shared").unwrap();
    ok(
        root,
        &[
            "project",
            "update",
            "--project",
            &project,
            "--title",
            "Renamed",
        ],
    );
    assert_eq!(show()["projectDir"], before["projectDir"]);
    let custom = dir.path().join("Custom workspace");
    fs::create_dir(&custom).unwrap();
    ok(
        root,
        &[
            "task",
            "update",
            "--task",
            &task,
            "--workspace",
            custom.to_str().unwrap(),
        ],
    );
    let bot_info = ok(root, &["bot", "show", "--bot", &bot]);
    let direct = bot_info["directProjectId"].as_str().unwrap();
    let output = cli(root)
        .env("TEAROOM_ACTOR", &bot)
        .env("TEAROOM_PROJECT", direct)
        .env(
            "TEAROOM_PROJECT_DIR",
            root.join("workspace/projects").join(direct),
        )
        .args(["task", "show", "--task", &task])
        .output()
        .unwrap();
    assert!(output.status.success());
    let detail: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(detail["projectDir"], before["projectDir"]);
    assert_eq!(detail["workspaceDir"], serde_json::json!(custom));
    assert_eq!(fs::read_to_string(note).unwrap(), "shared");
    let other = id(&ok(root, &["project", "create", "--title", "Other"]));
    let other_dir = root.join("workspace/projects").join(&other);
    assert!(!other_dir.join("My notes").exists());
    ok(
        root,
        &["project", "delete", "--project", &project, "--confirm"],
    );
    assert!(!folder.exists());
    assert!(custom.is_dir());
    assert!(other_dir.is_dir());
}

#[test]
fn bot_home_preserves_authorship_when_the_shell_drops_the_actor() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, owner_task, bot) = seed(root);
    let bot_home = root.join("workspace/bots").join(&bot);
    let run_in = |cwd: &Path, args: &[&str]| {
        let output = cli(root).current_dir(cwd).args(args).output().unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let task = id(&run_in(
        &bot_home,
        &[
            "task",
            "create",
            "--project",
            &project,
            "--title",
            "Bot task",
        ],
    ));
    run_in(
        &bot_home,
        &[
            "task",
            "status",
            "--task",
            &task,
            "--set",
            "in_progress",
            "--text",
            "Started",
        ],
    );
    let note = [
        "task", "note", "--task", &task, "--quiet", "--text", "Progress",
    ];
    assert_eq!(run_in(&bot_home.join("memory"), &note)["author"], bot);
    let forced_owner = [&note[..], &["--as", "owner"]].concat();
    assert_eq!(run_in(&bot_home, &forced_owner)["author"], "owner");
    let other_home = root.join("workspace/bots/lead");
    fs::create_dir(&other_home).unwrap();
    assert_eq!(run_in(&other_home, &note)["author"], "owner");
    let sent = run_in(
        &bot_home,
        &[
            "project",
            "send",
            "--project",
            &project,
            "--quiet",
            "--text",
            "Update",
        ],
    );
    assert_eq!(sent["author"], bot);

    let conn = db(root);
    for (task, seq, expected) in [
        (&task, 1, bot.as_str()),
        (&task, 2, bot.as_str()),
        (&owner_task, 1, "owner"),
    ] {
        let author: String = conn
            .query_row(
                "SELECT author FROM task_records WHERE task_id = ?1 AND seq = ?2",
                rusqlite::params![task, seq],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(author, expected);
    }

    // A Bot shell may lose both identity variables. Its registered home still
    // supplies the caller identity and the Bot's direct Project for Workers.
    let bot_info = ok(root, &["bot", "show", "--bot", &bot]);
    let direct_project = bot_info["directProjectId"].as_str().unwrap();
    let worker = run_in(
        &bot_home,
        &[
            "worker",
            "spawn",
            "--task",
            &owner_task,
            "--agent",
            "pi",
            "--prompt",
            "fallback",
            "--idempotency-key",
            "fallback",
        ],
    );
    assert_eq!(worker["caller_bot_id"], bot);
    assert_eq!(worker["caller_project_id"], direct_project);
}

#[test]
fn refuses_missing_and_old_workspaces_without_rewriting_them() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert_eq!(run(root, &["project", "list"]).status.code(), Some(4));
    fs::create_dir(root.join("workspace")).unwrap();
    for version in [0, 2, 3, 5, 7] {
        let conn = db(root);
        conn.pragma_update(None, "user_version", version).unwrap();
        conn.execute_batch(
            "CREATE TABLE sentinel (value TEXT); INSERT INTO sentinel VALUES ('original');",
        )
        .unwrap();
        drop(conn);

        let path = root.join("workspace/tearoom.sqlite");
        let before = fs::read(&path).unwrap();
        for args in [
            vec!["project", "list"],
            vec!["bot", "create", "--name", "lead", "--command", "false"],
        ] {
            assert_eq!(
                run(root, &args).status.code(),
                Some(4),
                "{version}: {args:?}"
            );
        }
        assert_eq!(
            fs::read(&path).unwrap(),
            before,
            "Format-{version} was changed"
        );
        fs::remove_file(path).unwrap();
    }
    let old = root.join("workspace/store.json");
    fs::write(&old, r#"{"format":4}"#).unwrap();
    assert_eq!(
        run(
            root,
            &["bot", "create", "--name", "lead", "--command", "false"]
        )
        .status
        .code(),
        Some(4)
    );
    assert_eq!(fs::read_to_string(&old).unwrap(), r#"{"format":4}"#);
    assert!(!root.join("workspace/tearoom.sqlite").exists());
}

#[test]
fn explicit_ack_is_recipient_scoped_and_cannot_swallow_later_items() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, _, bot) = seed(root);
    ok(
        root,
        &["bot", "create", "--name", "reviewer", "--command", "false"],
    );
    // With hc intentionally unavailable, sends still persist their source and inbox atomically.
    run(
        root,
        &[
            "project",
            "send",
            "--project",
            &project,
            "--text",
            "Implicit address",
        ],
    );
    let read = || {
        run(
            root,
            &["project", "inbox", "--project", &project, "--bot", &bot],
        )
    };
    let first = read();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let first_item: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(first_item["inbox_seq"], 1);
    assert_eq!(read().stdout, first.stdout);

    ok(
        root,
        &[
            "project",
            "update",
            "--project",
            &project,
            "--add-bot",
            "reviewer",
        ],
    );
    ok(
        root,
        &[
            "project",
            "send",
            "--project",
            &project,
            "--text",
            "Quiet after roster change",
        ],
    );
    run(
        root,
        &[
            "project",
            "send",
            "--project",
            &project,
            "--text",
            "Both Bots",
            "--to",
            "@lead,@reviewer",
            "--idempotency-key",
            "both",
        ],
    );
    run(
        root,
        &[
            "project",
            "send",
            "--project",
            &project,
            "--text",
            "Both Bots",
            "--to",
            "@lead,@reviewer",
            "--idempotency-key",
            "both",
        ],
    );
    let ack = run(
        root,
        &[
            "project",
            "inbox",
            "ack",
            "--project",
            &project,
            "--bot",
            &bot,
            "--up-to",
            "1",
        ],
    );
    assert!(
        ack.status.success(),
        "{}",
        String::from_utf8_lossy(&ack.stderr)
    );
    let after: Value = serde_json::from_slice(&read().stdout).unwrap();
    assert_eq!(after["inbox_seq"], 2);
    let peer = run(
        root,
        &[
            "project",
            "inbox",
            "--project",
            &project,
            "--bot",
            "reviewer",
        ],
    );
    let peer: Value = serde_json::from_slice(&peer.stdout).unwrap();
    assert_eq!(peer["inbox_seq"], 1);
    assert_eq!(after["source_key"], peer["source_key"]);
    let records: i64 = db(root)
        .query_row("SELECT count(*) FROM project_records", [], |r| r.get(0))
        .unwrap();
    assert_eq!(records, 3);
}

#[test]
fn new_session_appends_a_boundary_and_drains_only_the_old_inbox() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, _, bot) = seed(root);
    let store = tearoom::store::Store::open(root.join("workspace")).unwrap();
    for (key, text) in [("old-1", "First old ask"), ("old-2", "Second old ask")] {
        store
            .append_project(
                &project,
                tearoom::core::AppendRequest {
                    author: tearoom::core::OWNER_AUTHOR,
                    content: &serde_json::json!({"text": text, "mentions": [bot]}).to_string(),
                    idempotency_key: key,
                    allow_runtime_author: false,
                },
            )
            .unwrap();
    }
    assert_eq!(store.inbox(&project, &bot, false).unwrap().len(), 2);
    db(root).execute(
        "INSERT INTO bot_knocks(project_id,bot_id,panel,in_flight,launch_fails,knock_retries,next_retry_ms,attention)
         VALUES(?1,?2,'tr-test',1,3,3,99,'stuck')",
        rusqlite::params![project, bot],
    ).unwrap();

    let refused = run(
        root,
        &[
            "project",
            "new-session",
            "--project",
            &project,
            "--bot",
            &bot,
        ],
    );
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("--confirm"));
    assert_eq!(store.inbox(&project, &bot, false).unwrap().len(), 2);

    let reset = ok(
        root,
        &[
            "project",
            "new-session",
            "--project",
            &project,
            "--bot",
            &bot,
            "--confirm",
        ],
    );
    assert_eq!(reset["new_session"], true);
    assert_eq!(reset["acknowledged"], 2);
    assert_eq!(reset["seq"], 3);
    let records = store.read_project(&project, 0, None).unwrap();
    assert_eq!(records.len(), 3);
    let boundary: Value = serde_json::from_str(records[2].content.get()).unwrap();
    assert_eq!(records[2].author, "owner");
    assert_eq!(boundary["type"], "session_reset");
    assert_eq!(boundary["bot"], bot);
    assert_eq!(boundary["text"], "Started a new session");
    assert_eq!(boundary["inbox_through"], 2);
    assert!(store.inbox(&project, &bot, false).unwrap().is_empty());
    let knock = db(root)
        .query_row(
            "SELECT in_flight,launch_fails,knock_retries,next_retry_ms,attention
         FROM bot_knocks WHERE project_id=?1 AND bot_id=?2",
            rusqlite::params![project, bot],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(knock, (0, 0, 0, 0, String::new()));

    store
        .append_project(
            &project,
            tearoom::core::AppendRequest {
                author: tearoom::core::OWNER_AUTHOR,
                content: &serde_json::json!({"text": "After boundary", "mentions": [bot]})
                    .to_string(),
                idempotency_key: "new-1",
                allow_runtime_author: false,
            },
        )
        .unwrap();
    let unread = store.inbox(&project, &bot, false).unwrap();
    assert_eq!(unread.len(), 1, "a later event must survive the reset");
    assert_eq!(unread[0].inbox_seq, 3);
}

#[test]
fn closing_a_task_races_safely_with_worker_spawn() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (_, task, _) = seed(root);
    ok(
        root,
        &[
            "task",
            "status",
            "--task",
            &task,
            "--set",
            "in_progress",
            "--text",
            "Ready",
        ],
    );
    let mut spawn = cli(root)
        .args([
            "worker",
            "spawn",
            "--task",
            &task,
            "--command",
            "/bin/false",
            "--prompt",
            "Review",
            "--idempotency-key",
            "review",
        ])
        .spawn()
        .unwrap();
    run(
        root,
        &[
            "task",
            "status",
            "--task",
            &task,
            "--set",
            "delivered",
            "--text",
            "Accepted",
        ],
    );
    spawn.wait().unwrap();
    let conn = db(root);
    let (status, running_without_stop): (String, i64) = conn.query_row(
        "SELECT status, (SELECT count(*) FROM workers WHERE task_id=?1 AND stop_requested=0) FROM tasks WHERE id=?1",
        [&task], |r| Ok((r.get(0)?, r.get(1)?))
    ).unwrap();
    assert_eq!(status, "delivered");
    assert_eq!(running_without_stop, 0);
    let last: String = conn
        .query_row(
            "SELECT content FROM task_records WHERE task_id=?1 ORDER BY seq DESC LIMIT 1",
            [&task],
            |r| r.get(0),
        )
        .unwrap();
    let last: Value = serde_json::from_str(&last).unwrap();
    assert_eq!(last["type"], "task_status");
    assert_eq!(last["to"], "delivered");
    let next = run(
        root,
        &[
            "worker",
            "spawn",
            "--task",
            &task,
            "--command",
            "/bin/true",
            "--prompt",
            "Late",
        ],
    );
    assert!(!next.status.success());
}

#[test]
fn worker_identity_refuses_management_and_late_report() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, task, _) = seed(root);
    run(
        root,
        &[
            "worker",
            "spawn",
            "--task",
            &task,
            "--command",
            "/bin/false",
            "--prompt",
            "Test",
        ],
    );
    let conn = db(root);
    let worker: String = conn
        .query_row("SELECT id FROM workers", [], |r| r.get(0))
        .unwrap();
    let other = id(&ok(
        root,
        &["task", "create", "--project", &project, "--title", "Other"],
    ));
    conn.execute("UPDATE workers SET state='running' WHERE id=?1", [&worker])
        .unwrap();
    for args in [
        vec!["project", "send", "--project", &project, "--text", "no"],
        vec![
            "worker",
            "spawn",
            "--task",
            &task,
            "--command",
            "/bin/false",
            "--prompt",
            "no",
        ],
        vec!["task", "note", "--task", &other, "--text", "no"],
        vec![
            "task",
            "status",
            "--task",
            &task,
            "--set",
            "delivered",
            "--text",
            "no",
        ],
    ] {
        let out = cli(root)
            .env("TEAROOM_WORKER", &worker)
            .env("TEAROOM_TASK", &task)
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}");
    }
    let own = |args: &[&str]| {
        cli(root)
            .env("TEAROOM_WORKER", &worker)
            .env("TEAROOM_TASK", &task)
            .args(args)
            .output()
            .unwrap()
    };
    assert!(own(&["worker", "report", "--text", "Success"])
        .status
        .success());
    conn.execute("UPDATE workers SET state='done' WHERE id=?1", [&worker])
        .unwrap();
    assert_eq!(
        own(&["worker", "report", "--text", "Late"]).status.code(),
        Some(1)
    );
}

#[test]
fn worker_agent_rejects_args_instead_of_silently_dropping_them() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (_, task, _) = seed(root);
    let out = run(
        root,
        &[
            "worker",
            "spawn",
            "--task",
            &task,
            "--agent",
            "codex",
            "--arg",
            "ignored-no-more",
            "--prompt",
            "Review",
        ],
    );
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--arg requires --command"));
    assert_eq!(
        db(root)
            .query_row("SELECT count(*) FROM workers", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn structured_project_recipients_must_be_owner_or_project_bots() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, _, bot) = seed(root);

    let invalid = serde_json::json!({
        "text": "Choose scope",
        "mentions": ["owner", "unknown"],
        "ask": {"options": ["Small", "Full"]}
    });
    let refused = run(
        root,
        &[
            "project",
            "send",
            "--project",
            &project,
            "--as",
            &bot,
            "--json",
            &invalid.to_string(),
        ],
    );
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("not on the Project roster"));
    assert_eq!(
        db(root)
            .query_row("SELECT count(*) FROM project_records", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap(),
        0
    );

    ok(
        root,
        &[
            "project",
            "send",
            "--project",
            &project,
            "--as",
            &bot,
            "--to",
            "@owner",
            "--text",
            "Progress update only",
        ],
    );
    let project_view = || ok(root, &["project", "show", "--project", &project]);
    assert_eq!(project_view()["openAsks"], serde_json::json!([]));
    assert_eq!(project_view()["needs_you"], serde_json::json!([]));

    let ask = serde_json::json!({
        "text": "Choose scope",
        "mentions": ["owner"],
        "ask": {"options": ["Small", "Full"]}
    });
    assert!(run(
        root,
        &[
            "project",
            "send",
            "--project",
            &project,
            "--as",
            &bot,
            "--json",
            &ask.to_string(),
        ],
    )
    .status
    .success());
    assert_eq!(project_view()["openAsks"][0]["text"], "Choose scope");
    let task_a = ok(
        root,
        &[
            "task",
            "create",
            "--project",
            &project,
            "--title",
            "Sibling A",
        ],
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        ok(root, &["task", "show", "--task", &task_a])["needs_you"],
        serde_json::json!([])
    );
    assert!(
        run(
            root,
            &[
                "task",
                "list",
                "--project",
                &project,
                "--status",
                "needs_you"
            ]
        )
        .stdout
        .is_empty(),
        "Project-level asks must not mark Tasks without Task asks as needs_you"
    );
    assert!(run(
        root,
        &[
            "project",
            "send",
            "--project",
            &project,
            "--text",
            "Plain note",
            "--quiet",
        ],
    )
    .status
    .success());
    assert_eq!(
        db(root)
            .query_row("SELECT count(*) FROM project_records", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap(),
        3
    );
}

#[test]
fn idempotent_project_record_retries_survive_roster_changes() {
    use tearoom::core::{AppendRequest, OWNER_AUTHOR};
    use tearoom::store::Store;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, _, _) = seed(root);
    let peer = id(&ok(
        root,
        &["bot", "create", "--name", "peer", "--command", "/bin/false"],
    ));
    ok(
        root,
        &[
            "project",
            "update",
            "--project",
            &project,
            "--add-bot",
            &peer,
        ],
    );

    let store = Store::open(root.join("workspace")).unwrap();
    let content = serde_json::json!({"text": "Peer note", "mentions": [peer]}).to_string();
    let request = || AppendRequest {
        author: OWNER_AUTHOR,
        content: &content,
        idempotency_key: "peer-note",
        allow_runtime_author: false,
    };
    let first = store.append_project(&project, request()).unwrap();
    store
        .update_project(&project, None, &[], std::slice::from_ref(&peer))
        .unwrap();
    let retry = store.append_project(&project, request()).unwrap();
    assert_eq!(retry.seq, first.seq);
    assert_eq!(retry.content.get(), first.content.get());

    let invalid = serde_json::json!({"text": "Unknown", "mentions": ["unknown"]});
    let invalid = store.append_project(
        &project,
        AppendRequest {
            author: OWNER_AUTHOR,
            content: &invalid.to_string(),
            idempotency_key: "unknown-note",
            allow_runtime_author: false,
        },
    );
    assert!(invalid.is_err());
    assert_eq!(store.read_project(&project, 0, None).unwrap().len(), 1);
}

#[test]
fn replaced_wake_firing_cannot_resume_the_task_waiting_on_its_successor() {
    use tearoom::core::AppendRequest;
    use tearoom::store::Store;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, task, bot) = seed(root);
    ok(
        root,
        &[
            "task",
            "status",
            "--task",
            &task,
            "--set",
            "in_progress",
            "--text",
            "Ready",
        ],
    );
    let register = |text: &str, replaces: Option<u64>| {
        let mut payload = serde_json::json!({
            "text": text, "wake": {"to": ["@lead"], "task": task, "in": 3600}
        });
        if let Some(seq) = replaces {
            payload["cancel"] = true.into();
            payload["reply_to"] = seq.into();
        }
        run(
            root,
            &[
                "project",
                "send",
                "--project",
                &project,
                "--json",
                &payload.to_string(),
            ],
        );
        db(root)
            .query_row(
                "SELECT max(seq) FROM project_records WHERE project_id=?1",
                [&project],
                |row| row.get::<_, u64>(0),
            )
            .unwrap()
    };
    let old = register("original wait", None);
    let new = register("replacement wait", Some(old));
    assert!(new > old, "replacement was not persisted");

    let store = Store::open(root.join("workspace")).unwrap();
    let fire = |source| {
        let body = serde_json::json!({
            "type": "wake_event", "source_seq": source, "mentions": [bot],
            "text": "finished", "wake_event": {"ending": "fired", "occurrence": 1}
        });
        store
            .append_project(
                &project,
                AppendRequest {
                    author: "tearoom",
                    content: &body.to_string(),
                    idempotency_key: &format!("wake:{project}:{source}:1"),
                    allow_runtime_author: true,
                },
            )
            .unwrap();
    };
    fire(old);
    let current = store.resolve_task(&task).unwrap();
    assert_eq!(current.status.as_str(), "waiting");
    assert_eq!(current.waiting_wake_seq, Some(new));
    fire(new);
    let current = store.resolve_task(&task).unwrap();
    assert_eq!(current.status.as_str(), "in_progress");
    assert_eq!(current.waiting_wake_seq, None);
}

fn ok_lines(root: &Path, args: &[&str]) -> Vec<Value> {
    let out = run(root, args);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// Run a `sh -c` script with NO inherited environment — in particular none of
/// the sandbox's `TEAROOM_*`/`HC_*` variables — except `PATH` pointing at the
/// built binary directory and a `HOME` different from the sandbox's. The
/// exported recipe lines under test must carry the workspace themselves.
fn scrubbed_sh(root: &Path, script: &str) -> Output {
    Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .env_clear()
        .env(
            "PATH",
            Path::new(env!("CARGO_BIN_EXE_tearoom")).parent().unwrap(),
        )
        .env("HOME", root.join("stranger-home"))
        .output()
        .unwrap()
}

#[test]
fn number_references_resolve_to_the_same_rows_across_read_and_write_commands() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, task, bot) = seed(root);
    let project_ref = format!(
        "#{}",
        ok(root, &["project", "show", "--project", &project])["number"]
            .as_u64()
            .unwrap()
    );
    let task_ref = format!(
        "#{}",
        ok(root, &["task", "show", "--task", &task])["number"]
            .as_u64()
            .unwrap()
    );
    let extra = id(&ok(
        root,
        &[
            "bot",
            "create",
            "--name",
            "extra",
            "--command",
            "/bin/false",
        ],
    ));

    // Reads through '#number' return exactly what the id returns.
    assert_eq!(
        ok(root, &["project", "show", "--project", &project_ref])["id"],
        project.as_str(),
        "{project_ref} must resolve to the same Project"
    );
    assert_eq!(
        run(root, &["project", "read", "--project", &project_ref]).stdout,
        run(root, &["project", "read", "--project", &project]).stdout,
    );
    assert_eq!(
        ok(root, &["task", "show", "--task", &task_ref])["id"],
        task.as_str(),
        "{task_ref} must resolve to the same Task"
    );
    assert_eq!(
        run(root, &["task", "read", "--task", &task_ref]).stdout,
        run(root, &["task", "read", "--task", &task]).stdout,
    );

    // Writes through '#number' land on the same rows. A send that wakes a Bot
    // reports the undeliverable knock and still saves the Record and inbox
    // item (TEAROOM_HC_AUTOSTART=0), so its status is not asserted.
    run(
        root,
        &[
            "project",
            "send",
            "--project",
            &project_ref,
            "--text",
            "sent via number",
        ],
    );
    assert_eq!(
        run(
            root,
            &[
                "project",
                "inbox",
                "--project",
                &project_ref,
                "--bot",
                "lead"
            ]
        )
        .stdout,
        run(
            root,
            &["project", "inbox", "--project", &project, "--bot", "lead"]
        )
        .stdout,
    );
    ok(
        root,
        &[
            "project",
            "inbox",
            "ack",
            "--project",
            &project_ref,
            "--bot",
            "lead",
            "--up-to",
            "1",
        ],
    );
    let acked: i64 = db(root)
        .query_row(
            "SELECT count(*) FROM bot_inbox WHERE acked_at IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        acked, 1,
        "ack through {project_ref} must acknowledge the same Project's inbox"
    );

    let second = id(&ok(
        root,
        &[
            "task",
            "create",
            "--project",
            &project_ref,
            "--title",
            "Second",
        ],
    ));
    let second_ref = format!(
        "#{}",
        ok(root, &["task", "show", "--task", &second])["number"]
            .as_u64()
            .unwrap()
    );
    let parent: String = db(root)
        .query_row("SELECT project_id FROM tasks WHERE id=?1", [&second], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(
        parent, project,
        "{project_ref} must create under the same Project"
    );

    ok(
        root,
        &[
            "worker",
            "spawn",
            "--task",
            &task_ref,
            "--command",
            "/bin/false",
            "--prompt",
            "via number",
        ],
    );
    let bound: String = db(root)
        .query_row("SELECT task_id FROM workers", [], |r| r.get(0))
        .unwrap();
    assert_eq!(bound, task, "{task_ref} must spawn on the same Task");

    ok(
        root,
        &[
            "task",
            "update",
            "--task",
            &task_ref,
            "--add-tag",
            "numbered",
        ],
    );
    assert_eq!(
        ok(root, &["task", "show", "--task", &task])["tags"],
        serde_json::json!(["numbered"]),
    );
    ok(
        root,
        &[
            "task",
            "note",
            "--task",
            &task_ref,
            "--text",
            "noted via number",
        ],
    );
    let noted: i64 = db(root)
        .query_row(
            "SELECT count(*) FROM task_records WHERE task_id=?1 AND content LIKE '%noted via number%'",
            [&task],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        noted, 1,
        "a note through {task_ref} must reach the same Task"
    );
    ok(
        root,
        &[
            "task",
            "status",
            "--task",
            &task_ref,
            "--set",
            "delivered",
            "--text",
            "Done",
        ],
    );
    assert_eq!(
        ok(root, &["task", "show", "--task", &task])["status"],
        "delivered"
    );
    assert_eq!(
        run(root, &["task", "list", "--project", &project_ref]).stdout,
        run(root, &["task", "list", "--project", &project]).stdout,
    );

    ok(
        root,
        &[
            "project",
            "update",
            "--project",
            &project_ref,
            "--add-bot",
            "extra",
        ],
    );
    assert_eq!(
        ok(root, &["project", "show", "--project", &project])["bots"],
        serde_json::json!([bot.as_str(), extra.as_str()]),
    );

    ok(
        root,
        &["task", "delete", "--task", &second_ref, "--confirm"],
    );
    let gone: i64 = db(root)
        .query_row("SELECT count(*) FROM tasks WHERE id=?1", [&second], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(gone, 0, "{second_ref} must delete the same Task");

    let spare = id(&ok(
        root,
        &["project", "create", "--title", "Spare", "--bot", "extra"],
    ));
    let spare_ref = format!(
        "#{}",
        ok(root, &["project", "show", "--project", &spare])["number"]
            .as_u64()
            .unwrap()
    );
    ok(
        root,
        &["project", "delete", "--project", &spare_ref, "--confirm"],
    );
    let gone: i64 = db(root)
        .query_row("SELECT count(*) FROM projects WHERE id=?1", [&spare], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(gone, 0, "{spare_ref} must delete the same Project");
}

#[test]
fn renaming_a_bot_keeps_its_id_membership_records_and_address() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, _, bot) = seed(root);
    // A send that wakes a Bot reports the undeliverable knock under
    // TEAROOM_HC_AUTOSTART=0 while still saving the Record and inbox item.
    run(
        root,
        &[
            "project",
            "send",
            "--project",
            &project,
            "--text",
            "written before the rename",
        ],
    );

    let renamed = ok(root, &["bot", "update", "--bot", "lead", "--name", "chief"]);
    assert_eq!(id(&renamed), bot, "renaming must keep the Bot id");
    assert_eq!(renamed["name"], "chief");
    assert_eq!(
        ok(root, &["project", "show", "--project", &project])["bots"],
        serde_json::json!([bot.as_str()]),
        "renaming must keep Project membership",
    );
    let past: i64 = db(root)
        .query_row(
            "SELECT count(*) FROM project_records WHERE project_id=?1 AND content LIKE '%before the rename%'",
            [&project],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(past, 1, "past Records must survive the rename");
    assert!(
        ok_lines(root, &["bot", "list"])
            .iter()
            .any(|row| row["id"] == bot.as_str() && row["name"] == "chief"),
        "bot list must show the new name for the same id"
    );

    run(
        root,
        &[
            "project",
            "send",
            "--project",
            &project,
            "--to",
            "@chief",
            "--text",
            "after the rename",
        ],
    );
    let inbox = ok_lines(
        root,
        &["project", "inbox", "--project", &project, "--bot", &bot],
    );
    assert_eq!(
        inbox.len(),
        2,
        "@chief must resolve to the same Bot's inbox"
    );
    let stale = run(
        root,
        &[
            "project",
            "send",
            "--project",
            &project,
            "--to",
            "@lead",
            "--text",
            "stale",
        ],
    );
    assert_eq!(
        stale.status.code(),
        Some(1),
        "@lead must no longer resolve after the rename"
    );
    let stale_error = String::from_utf8_lossy(&stale.stderr);
    assert!(
        stale_error.contains("unknown bot") && stale_error.contains("lead"),
        "the refusal must name the stale address, not the knock: {stale_error}"
    );
}

#[test]
fn task_update_edits_title_description_and_tags() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (_, task, _) = seed(root);
    let updated = ok(
        root,
        &[
            "task",
            "update",
            "--task",
            &task,
            "--title",
            "Reframed",
            "--description",
            "Sharper scope",
            "--add-tag",
            " Red ",
            "--add-tag",
            "blue",
        ],
    );
    assert_eq!(updated["title"], "Reframed");
    assert_eq!(updated["description"], "Sharper scope");
    assert_eq!(
        updated["tags"],
        serde_json::json!(["blue", "red"]),
        "tags are normalized and sorted"
    );
    let described = ok(
        root,
        &[
            "task",
            "update",
            "--task",
            &task,
            "--description",
            "Even sharper",
        ],
    );
    assert_eq!(
        described["title"], "Reframed",
        "a description edit keeps the title"
    );
    assert_eq!(described["description"], "Even sharper");
    let removed = ok(
        root,
        &["task", "update", "--task", &task, "--remove-tag", "red"],
    );
    assert_eq!(removed["tags"], serde_json::json!(["blue"]));
}

#[test]
fn task_list_filters_return_exactly_the_matching_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, seeded, _) = seed(root);
    let other = id(&ok(
        root,
        &["project", "create", "--title", "Elsewhere", "--bot", "lead"],
    ));
    let create = |title: &str, project: &str, description: &str, tags: &[&str]| {
        let mut args = vec![
            "task",
            "create",
            "--project",
            project,
            "--title",
            title,
            "--description",
            description,
        ];
        for tag in tags {
            args.push("--tag");
            args.push(tag);
        }
        id(&ok(root, &args))
    };
    let guide = create("Write guide", &project, "", &["alpha"]);
    let summary = create("Write summary", &project, "", &["alpha", "beta"]);
    let polish = create("Polish guide", &project, "", &["beta"]);
    let checklist = create("Checklist", &project, "the marmalade orders", &["gamma"]);
    let elsewhere = create("Write summary", &other, "", &["alpha"]);
    ok(
        root,
        &[
            "task",
            "status",
            "--task",
            &summary,
            "--set",
            "in_progress",
            "--text",
            "Started",
        ],
    );
    ok(
        root,
        &[
            "task",
            "status",
            "--task",
            &polish,
            "--set",
            "in_progress",
            "--text",
            "Started",
        ],
    );
    ok(
        root,
        &[
            "task",
            "status",
            "--task",
            &polish,
            "--set",
            "waiting",
            "--text",
            "Blocked on review",
        ],
    );

    let ids = |args: &[&str]| -> Vec<String> {
        let mut found: Vec<String> = ok_lines(root, args).iter().map(id).collect();
        found.sort();
        found
    };
    let expected = |mut wanted: Vec<&String>| -> Vec<String> {
        wanted.sort();
        wanted.into_iter().cloned().collect()
    };

    assert_eq!(
        ids(&["task", "list", "--project", &project]),
        expected(vec![&seeded, &guide, &summary, &polish, &checklist]),
    );
    assert_eq!(
        ids(&["task", "list", "--status", "in_progress"]),
        expected(vec![&summary])
    );
    assert_eq!(
        ids(&["task", "list", "--status", "waiting"]),
        expected(vec![&polish])
    );
    assert_eq!(
        ids(&["task", "list", "--tag", "alpha", "--tag", "beta"]),
        expected(vec![&summary]),
    );
    assert_eq!(
        ids(&["task", "list", "--query", "polish"]),
        expected(vec![&polish]),
        "--query matches titles",
    );
    assert_eq!(
        ids(&["task", "list", "--query", "marmalade"]),
        expected(vec![&checklist]),
        "--query matches descriptions",
    );
    assert_eq!(
        ids(&[
            "task",
            "list",
            "--project",
            &project,
            "--status",
            "todo",
            "--tag",
            "alpha"
        ]),
        expected(vec![&guide]),
    );
    assert_eq!(
        ids(&["task", "list", "--project", &other, "--tag", "alpha"]),
        expected(vec![&elsewhere]),
    );
    assert_eq!(
        ids(&["task", "list", "--tag", "gamma"]),
        expected(vec![&checklist])
    );
}

#[test]
fn reopened_returns_closed_tasks_to_in_progress_and_requires_a_reason() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (_, task, _) = seed(root);
    ok(
        root,
        &[
            "task",
            "status",
            "--task",
            &task,
            "--set",
            "in_progress",
            "--text",
            "Start",
        ],
    );
    ok(
        root,
        &[
            "task",
            "status",
            "--task",
            &task,
            "--set",
            "delivered",
            "--text",
            "Accepted",
        ],
    );
    let reopened = ok(
        root,
        &[
            "task",
            "status",
            "--task",
            &task,
            "--set",
            "reopened",
            "--text",
            "Needs another pass",
        ],
    );
    assert_eq!(reopened["status"], "in_progress");
    assert_eq!(reopened["status_note"], "Needs another pass");

    ok(
        root,
        &[
            "task", "status", "--task", &task, "--set", "canceled", "--text", "Scrapped",
        ],
    );
    ok(
        root,
        &[
            "task",
            "status",
            "--task",
            &task,
            "--set",
            "reopened",
            "--text",
            "Wrongly scrapped",
        ],
    );
    let content: String = db(root)
        .query_row(
            "SELECT content FROM task_records WHERE task_id=?1 ORDER BY seq DESC LIMIT 1",
            [&task],
            |r| r.get(0),
        )
        .unwrap();
    let audit: Value = serde_json::from_str(&content).unwrap();
    assert_eq!(audit["type"], "task_status");
    assert_eq!(audit["from"], "canceled");
    assert_eq!(
        audit["to"], "in_progress",
        "reopened must append an audit Record back to in_progress",
    );
    assert_eq!(audit["text"], "Wrongly scrapped");

    ok(
        root,
        &[
            "task",
            "status",
            "--task",
            &task,
            "--set",
            "delivered",
            "--text",
            "Close again",
        ],
    );
    for set in ["waiting", "delivered", "canceled", "reopened"] {
        let out = run(root, &["task", "status", "--task", &task, "--set", set]);
        assert_eq!(
            out.status.code(),
            Some(1),
            "{set}: moving without --text must be refused",
        );
    }
    assert_eq!(
        ok(root, &["task", "show", "--task", &task])["status"],
        "delivered",
        "refused moves must not change status",
    );
}

#[test]
fn spawning_past_slot_cap_counts_is_accepted_and_store_claims_enforce_the_caps() {
    use tearoom::store::Store;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, task_a, _) = seed(root);
    let task_b = id(&ok(
        root,
        &[
            "task",
            "create",
            "--project",
            &project,
            "--title",
            "Batch B",
        ],
    ));
    let task_c = id(&ok(
        root,
        &[
            "task",
            "create",
            "--project",
            &project,
            "--title",
            "Batch C",
        ],
    ));
    let spawn = |task: &str, prompt: &str| {
        id(&ok(
            root,
            &[
                "worker",
                "spawn",
                "--task",
                task,
                "--command",
                "/bin/false",
                "--prompt",
                prompt,
            ],
        ))
    };
    let a: Vec<String> = (0..9).map(|i| spawn(&task_a, &format!("a{i}"))).collect();
    let b: Vec<String> = (0..7).map(|i| spawn(&task_b, &format!("b{i}"))).collect();
    let c: Vec<String> = (0..2).map(|i| spawn(&task_c, &format!("c{i}"))).collect();
    let conn = db(root);
    let (total, pending): (i64, i64) = conn
        .query_row(
            "SELECT count(*), sum(state='pending') FROM workers",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        total, 18,
        "9 Workers on one Task and 18 across the workspace must all be accepted",
    );
    assert_eq!(
        pending, 18,
        "spawned Workers wait in pending with no service running",
    );
    assert_eq!(
        ok(root, &["service", "status"])["running"],
        false,
        "spawning must not start a service",
    );

    // The launch-time caps (TASK_SLOTS=8, WORKSPACE_SLOTS=16) live behind
    // Store::claim_worker_launch; prove them at that Store boundary.
    let store = Store::open(root.join("workspace")).unwrap();
    let launch = |conn: &Connection, wid: &str| {
        conn.execute("UPDATE workers SET state='launching' WHERE id=?1", [wid])
            .unwrap();
    };
    for wid in &a[..8] {
        launch(&conn, wid);
    }
    assert!(
        !store.claim_worker_launch(&a[8]).unwrap(),
        "the 9th launch claim on one Task must be refused at 8",
    );
    conn.execute("UPDATE workers SET state='done' WHERE id=?1", [&a[0]])
        .unwrap();
    assert!(
        store.claim_worker_launch(&a[8]).unwrap(),
        "the Task claim succeeds again once one Worker settles",
    );
    for wid in &b[..6] {
        launch(&conn, wid);
    }
    launch(&conn, &c[0]);
    // Busy now: 8 on Task A + 6 on Task B + 1 on Task C = 15 across Tasks.
    assert!(
        store.claim_worker_launch(&b[6]).unwrap(),
        "the 16th claim across Tasks is accepted",
    );
    assert!(
        !store.claim_worker_launch(&c[1]).unwrap(),
        "the 17th concurrent claim must be refused at 16 across Tasks (Task C holds 1)",
    );
    conn.execute("UPDATE workers SET state='done' WHERE id=?1", [&c[0]])
        .unwrap();
    assert!(
        store.claim_worker_launch(&c[1]).unwrap(),
        "the workspace claim succeeds again once one Worker settles",
    );
}

#[test]
fn creating_tasks_wakes_nobody_and_starts_no_service() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, _, _) = seed(root);
    for i in 0..3 {
        ok(
            root,
            &[
                "task",
                "create",
                "--project",
                &project,
                "--title",
                &format!("Quiet {i}"),
            ],
        );
    }
    let conn = db(root);
    let inbox: i64 = conn
        .query_row("SELECT count(*) FROM bot_inbox", [], |r| r.get(0))
        .unwrap();
    let workers: i64 = conn
        .query_row("SELECT count(*) FROM workers", [], |r| r.get(0))
        .unwrap();
    assert_eq!(inbox, 0, "task create must not insert inbox items");
    assert_eq!(workers, 0, "task create must not create Workers");
    assert_eq!(
        ok(root, &["service", "status"])["running"],
        false,
        "creating Tasks must not start a service",
    );
}

#[test]
fn large_task_listings_filter_exactly() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, _, _) = seed(root);
    let other = id(&ok(
        root,
        &["project", "create", "--title", "Overflow", "--bot", "lead"],
    ));
    let tags = ["alpha", "beta", "gamma"];
    // One created Task as this test remembers it: (id, project, status, tags).
    type Created = (String, String, String, Vec<String>);
    // Marmalade holds the ids whose description carries the query word.
    let mut rows: Vec<Created> = Vec::new();
    let mut marmalade: Vec<String> = Vec::new();
    for i in 0..120 {
        let target = if i % 6 == 5 { &other } else { &project };
        let mut args: Vec<String> = vec![
            "task".into(),
            "create".into(),
            "--project".into(),
            target.clone(),
            "--title".into(),
            format!("Fan {i:03}"),
            "--tag".into(),
            tags[i % 3].into(),
            "--tag".into(),
            tags[(i + 1) % 3].into(),
        ];
        if i % 40 == 0 {
            args.push("--description".into());
            args.push(format!("marmalade batch {i}"));
        }
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let created = id(&ok(root, &refs));
        if i % 40 == 0 {
            marmalade.push(created.clone());
        }
        let status = match i % 8 {
            4 => {
                ok(
                    root,
                    &[
                        "task",
                        "status",
                        "--task",
                        &created,
                        "--set",
                        "in_progress",
                        "--text",
                        "Started",
                    ],
                );
                "in_progress".to_owned()
            }
            5 => {
                ok(
                    root,
                    &[
                        "task",
                        "status",
                        "--task",
                        &created,
                        "--set",
                        "in_progress",
                        "--text",
                        "Started",
                    ],
                );
                ok(
                    root,
                    &[
                        "task", "status", "--task", &created, "--set", "waiting", "--text", "Held",
                    ],
                );
                "waiting".to_owned()
            }
            6 => {
                ok(
                    root,
                    &[
                        "task",
                        "status",
                        "--task",
                        &created,
                        "--set",
                        "delivered",
                        "--text",
                        "Done",
                    ],
                );
                "delivered".to_owned()
            }
            7 => {
                ok(
                    root,
                    &[
                        "task", "status", "--task", &created, "--set", "canceled", "--text",
                        "Dropped",
                    ],
                );
                "canceled".to_owned()
            }
            _ => "todo".to_owned(),
        };
        let task_tags = vec![tags[i % 3].to_owned(), tags[(i + 1) % 3].to_owned()];
        rows.push((created, target.clone(), status, task_tags));
    }

    let listed = |args: &[&str]| -> Vec<String> {
        let mut found: Vec<String> = ok_lines(root, args).iter().map(id).collect();
        found.sort();
        found
    };
    let expected = |predicate: &dyn Fn(&Created) -> bool| -> Vec<String> {
        let mut wanted: Vec<String> = rows
            .iter()
            .filter(|row| predicate(row))
            .map(|row| row.0.clone())
            .collect();
        wanted.sort();
        wanted
    };

    // 120 fan-out Tasks plus the one seeded Task.
    assert_eq!(listed(&["task", "list"]).len(), 121);
    assert_eq!(
        listed(&["task", "list", "--status", "canceled"]),
        expected(&|row: &Created| row.2 == "canceled"),
    );
    assert_eq!(
        listed(&["task", "list", "--project", &project, "--status", "waiting"]),
        expected(&|row: &Created| row.1 == project && row.2 == "waiting"),
    );
    assert_eq!(
        listed(&["task", "list", "--tag", "alpha", "--tag", "beta"]),
        expected(&|row: &Created| row.3.contains(&"alpha".to_owned())
            && row.3.contains(&"beta".to_owned())),
    );
    let mut wanted_marmalade = marmalade.clone();
    wanted_marmalade.sort();
    assert_eq!(
        listed(&["task", "list", "--query", "marmalade"]),
        wanted_marmalade
    );
    assert_eq!(
        listed(&[
            "task",
            "list",
            "--project",
            &project,
            "--status",
            "todo",
            "--tag",
            "alpha"
        ]),
        expected(&|row: &Created| row.1 == project
            && row.2 == "todo"
            && row.3.contains(&"alpha".to_owned())),
    );
    // 100 fan-out Tasks in the seeded Project plus the seeded Task itself.
    assert_eq!(listed(&["task", "list", "--project", &project]).len(), 101);
}

#[test]
fn project_join_recipe_reaches_the_workspace_from_a_scrubbed_shell() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, _, bot) = seed(root);
    // A send that wakes a Bot reports the undeliverable knock under
    // TEAROOM_HC_AUTOSTART=0 while still saving the Record.
    run(
        root,
        &[
            "project",
            "send",
            "--project",
            &project,
            "--text",
            "visible from the recipe",
        ],
    );
    let number = ok(root, &["project", "show", "--project", &project])["number"]
        .as_u64()
        .unwrap();
    let recipe = ok(root, &["project", "show", "--project", &project])["joinRecipe"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        recipe.contains(&format!("project show --project '#{number}'")),
        "the recipe must carry the target: {recipe}",
    );
    let exports: Vec<&str> = recipe
        .lines()
        .filter(|line| line.starts_with("export "))
        .collect();
    for name in ["TEAROOM_HOME", "TEAROOM_SERVICE_DIR", "HC_SOCKET"] {
        assert!(
            exports
                .iter()
                .any(|line| line.contains(&format!("export {name}="))),
            "{name} must be exported: {recipe}",
        );
    }
    let reads: Vec<String> = recipe
        .lines()
        .filter(|line| {
            line.starts_with("tearoom project show")
                || line.starts_with("tearoom project read")
                || line.starts_with("tearoom bot list")
        })
        .map(str::to_owned)
        .collect();
    assert_eq!(reads.len(), 3, "the recipe's read commands: {recipe}");

    for line in &reads {
        let out = scrubbed_sh(root, &format!("{}\n{line}", exports.join("\n")));
        assert!(
            out.status.success(),
            "{line}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        if line.contains("project show") {
            let shown: Value = serde_json::from_str(stdout.trim()).unwrap();
            assert_eq!(
                shown["id"],
                project.as_str(),
                "the recipe must reach the sandbox workspace",
            );
        } else if line.contains("project read") {
            assert!(
                stdout.contains("visible from the recipe"),
                "the recipe must read the sandbox Records",
            );
        } else {
            assert!(
                stdout.contains(&bot) && stdout.contains("lead"),
                "the recipe must list the sandbox Bots",
            );
        }
    }
}

#[test]
fn task_join_recipe_reaches_the_workspace_from_a_scrubbed_shell() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (_, task, _) = seed(root);
    let shown = ok(root, &["task", "show", "--task", &task]);
    let recipe = shown["joinRecipe"].as_str().unwrap().to_owned();
    assert!(
        recipe.contains(&task),
        "the recipe must name the Task: {recipe}"
    );
    assert!(
        recipe.contains(&format!("tearoom task show --task '#{}", shown["number"])),
        "the recipe must carry the Task's workspace number: {recipe}"
    );
    let exports: Vec<&str> = recipe
        .lines()
        .filter(|line| line.starts_with("export "))
        .collect();
    assert!(
        exports
            .iter()
            .any(|line| line.contains("export TEAROOM_HOME=")),
        "the recipe must carry the workspace environment: {recipe}",
    );
    let commands: Vec<&str> = recipe
        .lines()
        .filter(|line| line.starts_with("tearoom "))
        .collect();
    assert_eq!(commands.len(), 1, "the recipe's command: {recipe}");
    let out = scrubbed_sh(root, &format!("{}\n{}", exports.join("\n"), commands[0]));
    assert!(
        out.status.success(),
        "{}: {}",
        commands[0],
        String::from_utf8_lossy(&out.stderr)
    );
    let shown: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        shown["id"],
        task.as_str(),
        "the recipe must reach the sandbox workspace",
    );
}

#[test]
fn direct_projects_and_zero_bot_projects_stay_decoupled() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let bot_a = ok(
        root,
        &["bot", "create", "--name", "alpha", "--command", "/bin/true"],
    );
    let direct_id = bot_a["directProjectId"].as_str().unwrap().to_owned();
    assert!(!direct_id.is_empty());

    let proj = ok(root, &["project", "create", "--title", "Solo"]);
    assert_eq!(proj["number"], 1);
    assert_eq!(proj["bots"], serde_json::json!([]));

    let list_out = run(root, &["project", "list"]);
    assert!(list_out.status.success());
    let listed: Vec<Value> = String::from_utf8_lossy(&list_out.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], proj["id"]);
    assert_eq!(
        ok(root, &["project", "show", "--project", "#1"])["id"],
        proj["id"]
    );
    assert_eq!(
        ok(root, &["project", "show", "--project", &direct_id])["directBotId"],
        bot_a["id"]
    );

    let bot_b = ok(
        root,
        &["bot", "create", "--name", "beta", "--command", "/bin/true"],
    );
    let add_peer = run(
        root,
        &[
            "project",
            "update",
            "--project",
            &direct_id,
            "--add-bot",
            bot_b["id"].as_str().unwrap(),
        ],
    );
    assert!(!add_peer.status.success());
    let remove_owner = run(
        root,
        &[
            "project",
            "update",
            "--project",
            &direct_id,
            "--remove-bot",
            bot_a["id"].as_str().unwrap(),
        ],
    );
    assert!(!remove_owner.status.success());
    assert_eq!(
        ok(root, &["project", "show", "--project", &direct_id])["bots"],
        serde_json::json!([bot_a["id"]])
    );

    ok(
        root,
        &[
            "bot",
            "delete",
            "--bot",
            bot_a["id"].as_str().unwrap(),
            "--confirm",
        ],
    );
    assert!(
        run(root, &["project", "show", "--project", &direct_id])
            .status
            .code()
            == Some(1)
    );
}

#[test]
fn task_assignees_wake_via_direct_inbox_and_clear_task_asks() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let lead = ok(
        root,
        &[
            "bot",
            "create",
            "--name",
            "leader",
            "--command",
            "/bin/true",
        ],
    );
    let lead_id = lead["id"].as_str().unwrap().to_owned();
    let lead_direct = lead["directProjectId"].as_str().unwrap().to_owned();
    let rev = ok(
        root,
        &[
            "bot",
            "create",
            "--name",
            "reviewer",
            "--command",
            "/bin/true",
        ],
    );
    let rev_id = rev["id"].as_str().unwrap().to_owned();
    let rev_direct = rev["directProjectId"].as_str().unwrap().to_owned();

    let proj = ok(root, &["project", "create", "--title", "Board"]);
    let task = ok(
        root,
        &[
            "task",
            "create",
            "--project",
            proj["id"].as_str().unwrap(),
            "--title",
            "Ship auth",
            "--assign",
            &lead_id,
            "--handoff",
        ],
    );
    let task_id = task["id"].as_str().unwrap().to_owned();
    assert_eq!(task["assignees"], serde_json::json!([lead_id]));

    let store = tearoom::store::Store::open(root.join("workspace")).unwrap();
    let mut policy = store.worker_policy().unwrap();
    policy.allow_custom_command = true;
    store.save_worker_policy(&mut policy, "owner").unwrap();
    assert!(store
        .task_inbox(&task_id, &lead_id, false)
        .unwrap()
        .is_empty());
    let lead_assignment = store.inbox(&lead_direct, &lead_id, false).unwrap();
    assert_eq!(lead_assignment.len(), 1);
    assert_eq!(
        lead_assignment[0].source_key,
        format!("task_assignment:{task_id}:1")
    );
    assert_eq!(lead_assignment[0].ref_id, format!("task:{task_id}:1"));
    let created_content: String = db(root)
        .query_row(
            "SELECT content FROM task_records WHERE task_id=?1 AND seq=1",
            [&task_id],
            |row| row.get(0),
        )
        .unwrap();
    let created_event: Value = serde_json::from_str(&created_content).unwrap();
    assert_eq!(created_event["woke"], serde_json::json!([lead_id]));

    let updated = ok(
        root,
        &[
            "task",
            "update",
            "--task",
            &task_id,
            "--assign",
            &rev_id,
            "--handoff",
        ],
    );
    assert_eq!(updated["assignees"], serde_json::json!([lead_id, rev_id]));
    assert!(store
        .task_inbox(&task_id, &rev_id, false)
        .unwrap()
        .is_empty());
    let rev_assignment = store.inbox(&rev_direct, &rev_id, false).unwrap();
    assert_eq!(rev_assignment.len(), 1);
    assert_eq!(
        rev_assignment[0].source_key,
        format!("task_assignment:{task_id}:2")
    );
    assert_eq!(rev_assignment[0].ref_id, format!("task:{task_id}:2"));
    let updated_content: String = db(root)
        .query_row(
            "SELECT content FROM task_records WHERE task_id=?1 AND seq=2",
            [&task_id],
            |row| row.get(0),
        )
        .unwrap();
    let updated_event: Value = serde_json::from_str(&updated_content).unwrap();
    assert_eq!(updated_event["woke"], serde_json::json!([rev_id]));
    ok(
        root,
        &["task", "update", "--task", &task_id, "--assign", &rev_id],
    );
    assert_eq!(store.inbox(&rev_direct, &rev_id, false).unwrap().len(), 1);

    // Clear the assignment handoffs via CLI so the comment assertions below
    // only cover the task-note delivery.
    ok(
        root,
        &[
            "project",
            "inbox",
            "ack",
            "--project",
            &lead_direct,
            "--bot",
            &lead_id,
            "--up-to",
            &lead_assignment[0].inbox_seq.to_string(),
        ],
    );
    store
        .ack_inbox(&rev_direct, &rev_id, rev_assignment[0].inbox_seq)
        .unwrap();

    // Bot asks owner a question on the Task (`--to @owner` skips waking bots).
    let ask_rec = ok(
        root,
        &[
            "task",
            "note",
            "--task",
            &task_id,
            "--as",
            &lead_id,
            "--text",
            "Merge PR now?",
            "--to",
            "@owner",
            "--ask-option",
            "Merge",
            "--ask-option",
            "Wait",
        ],
    );
    let ask_seq = ask_rec["seq"].as_u64().unwrap();
    let shown = ok(root, &["task", "show", "--task", &task_id]);
    assert_eq!(shown["openAsks"].as_array().unwrap().len(), 1);
    assert_eq!(shown["needs_you"].as_array().unwrap().len(), 1);
    assert_eq!(
        ok(root, &["project", "show", "--project", "#1"])["needs_you"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Owner comment via Store delivers to both assignees' Direct Project inboxes.
    let reply_body = serde_json::json!({"text": "Go ahead", "reply_to": ask_seq}).to_string();
    let comment_rec = store
        .append_task_comment(
            &task_id,
            tearoom::core::AppendRequest {
                author: "owner",
                content: &reply_body,
                idempotency_key: "",
                allow_runtime_author: false,
            },
            &[lead_id.clone(), rev_id.clone()],
        )
        .unwrap();
    assert_eq!(
        ok(root, &["task", "show", "--task", &task_id])["openAsks"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let lead_mail = store.inbox(&lead_direct, &lead_id, false).unwrap();
    let rev_mail = store.inbox(&rev_direct, &rev_id, false).unwrap();
    assert_eq!(lead_mail.len(), 1);
    assert_eq!(rev_mail.len(), 1);
    assert!(store
        .task_inbox(&task_id, &lead_id, false)
        .unwrap()
        .is_empty());
    assert!(store
        .task_inbox(&task_id, &rev_id, false)
        .unwrap()
        .is_empty());
    assert_eq!(
        lead_mail[0].source_key,
        format!("task_note:{task_id}:{}", comment_rec.seq)
    );
    assert_eq!(
        lead_mail[0].ref_id,
        format!("task:{task_id}:{}", comment_rec.seq)
    );

    // Quiet CLI comment never enqueues inbox items.
    ok(
        root,
        &[
            "task", "note", "--task", &task_id, "--text", "silent", "--quiet",
        ],
    );
    assert_eq!(store.inbox(&lead_direct, &lead_id, false).unwrap().len(), 1);

    // Worker spawned with caller_task_id still delivers its settlement callback to the Bot's Direct Project inbox.
    let unassign = ok(
        root,
        &["task", "update", "--task", &task_id, "--unassign", &rev_id],
    );
    assert_eq!(unassign["assignees"], serde_json::json!([lead_id]));
    let task_worker_out = cli(root)
        .env("TEAROOM_ACTOR", &rev_id)
        .env("TEAROOM_TASK", &task_id)
        .env("TEAROOM_PROJECT", proj["id"].as_str().unwrap())
        .args([
            "worker",
            "spawn",
            "--task",
            &task_id,
            "--command",
            "/bin/true",
            "--cwd",
            "/tmp",
            "--prompt",
            "audit",
            "--idempotency-key",
            "w1",
        ])
        .output()
        .unwrap();
    assert!(
        task_worker_out.status.success(),
        "{}",
        String::from_utf8_lossy(&task_worker_out.stderr)
    );
    let spawned: Value = serde_json::from_slice(&task_worker_out.stdout).unwrap();
    assert_eq!(spawned["caller_task_id"], task_id);
    assert!(spawned["caller_project_id"].is_null());
    store
        .settle_worker(
            spawned["id"].as_str().unwrap(),
            tearoom::core::WorkerState::Done,
            Some(0),
            None,
            None,
        )
        .unwrap();
    assert_eq!(store.inbox(&rev_direct, &rev_id, false).unwrap().len(), 2);
    assert!(store
        .task_inbox(&task_id, &rev_id, false)
        .unwrap()
        .is_empty());
    assert_eq!(
        store.resolve_task(&task_id).unwrap().assignees,
        vec![lead_id.clone()]
    );

    // An explicit handoff may ping an existing assignee without changing
    // ownership or relying on a field-level assignment diff.
    let before = store.inbox(&lead_direct, &lead_id, false).unwrap().len();
    ok(
        root,
        &[
            "task",
            "update",
            "--task",
            &task_id,
            "--assign",
            &lead_id,
            "--handoff",
        ],
    );
    let inbox = store.inbox(&lead_direct, &lead_id, false).unwrap();
    assert_eq!(inbox.len(), before + 1);
    let seq: i64 = db(root)
        .query_row(
            "SELECT MAX(seq) FROM task_records WHERE task_id=?1",
            [&task_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        inbox.last().unwrap().source_key,
        format!("task_assignment:{task_id}:{seq}")
    );

    // project new-session --confirm on Direct Project appends session_reset and acks old Direct/Task inbox items.
    let reset = ok(
        root,
        &[
            "project",
            "new-session",
            "--project",
            &lead_direct,
            "--bot",
            &lead_id,
            "--confirm",
        ],
    );
    assert_eq!(reset["new_session"], true);
    assert_eq!(reset["acknowledged"], 2);
    assert!(store
        .inbox(&lead_direct, &lead_id, false)
        .unwrap()
        .is_empty());
}

#[test]
fn task_create_without_assignment_and_plain_or_self_assignment_do_not_wake() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let bot = ok(
        root,
        &[
            "bot",
            "create",
            "--name",
            "worker",
            "--command",
            "/bin/true",
        ],
    );
    let bot_id = bot["id"].as_str().unwrap().to_owned();
    let direct = bot["directProjectId"].as_str().unwrap().to_owned();
    let peer = ok(
        root,
        &["bot", "create", "--name", "peer", "--command", "/bin/true"],
    );
    let peer_id = peer["id"].as_str().unwrap().to_owned();
    let peer_direct = peer["directProjectId"].as_str().unwrap().to_owned();
    let project = ok(root, &["project", "create", "--title", "Board"]);
    let task = ok(
        root,
        &[
            "task",
            "create",
            "--project",
            project["id"].as_str().unwrap(),
            "--title",
            "Unassigned",
        ],
    );
    let task_id = task["id"].as_str().unwrap().to_owned();
    assert_eq!(task["assignees"], serde_json::json!([]));
    let store = tearoom::store::Store::open(root.join("workspace")).unwrap();
    assert!(store.inbox(&direct, &bot_id, false).unwrap().is_empty());
    assert!(store
        .inbox(&peer_direct, &peer_id, false)
        .unwrap()
        .is_empty());

    // Plain assignment records ownership only; it does not queue a handoff.
    let assigned_peer = ok(
        root,
        &["task", "update", "--task", &task_id, "--assign", &peer_id],
    );
    assert_eq!(assigned_peer["assignees"], serde_json::json!([peer_id]));
    assert!(store
        .inbox(&peer_direct, &peer_id, false)
        .unwrap()
        .is_empty());

    let assigned = ok(
        root,
        &[
            "task", "update", "--task", &task_id, "--assign", &bot_id, "--as", &bot_id,
        ],
    );
    assert_eq!(assigned["assignees"], serde_json::json!([peer_id, bot_id]));
    assert!(store.inbox(&direct, &bot_id, false).unwrap().is_empty());
    let content: String = db(root)
        .query_row(
            "SELECT content FROM task_records WHERE task_id=?1 ORDER BY seq DESC LIMIT 1",
            [&task_id],
            |row| row.get(0),
        )
        .unwrap();
    let event: Value = serde_json::from_str(&content).unwrap();
    assert_eq!(event["assigned"], serde_json::json!([bot_id]));
    assert!(event.get("woke").is_none(), "self-assignment must not wake");
}

#[test]
fn worker_policy_denies_unapproved_bot_agents_and_persists_owner_changes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, task, bot) = seed(root);
    let spawn = |agent: &str| {
        cli(root)
            .env("TEAROOM_ACTOR", &bot)
            .env("TEAROOM_PROJECT", &project)
            .args([
                "worker",
                "spawn",
                "--task",
                &task,
                "--agent",
                agent,
                "--prompt",
                "policy check",
            ])
            .output()
            .unwrap()
    };

    let denied = spawn("codex");
    assert!(!denied.status.success());
    let message = String::from_utf8_lossy(&denied.stderr);
    assert!(message.contains("not allowed for Workers"), "{message}");
    let audit: String = db(root)
        .query_row(
            "SELECT content FROM task_records WHERE task_id=?1 ORDER BY seq DESC LIMIT 1",
            [&task],
            |row| row.get(0),
        )
        .unwrap();
    let audit: Value = serde_json::from_str(&audit).unwrap();
    assert_eq!(audit["type"], "worker_policy_denied");
    assert_eq!(audit["requested"], "codex");

    let denied = cli(root)
        .env("TEAROOM_ACTOR", &bot)
        .env("TEAROOM_PROJECT", &project)
        .args([
            "worker",
            "spawn",
            "--task",
            &task,
            "--command",
            "/bin/true",
            "--prompt",
            "policy check",
        ])
        .output()
        .unwrap();
    assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("custom Worker commands are disabled"));

    let policy = serde_json::json!({
        "defaultAgent": "pi",
        "allowCustomCommand": false,
        "agents": {
            "pi": {"allowed": true, "model": null},
            "codex": {"allowed": true, "model": "gpt-test"}
        }
    });
    let raw = policy.to_string();
    ok(
        root,
        &["worker", "policy", "set", "--json", &raw, "--as", "owner"],
    );
    let shown = ok(root, &["worker", "policy"]);
    assert_eq!(shown["agents"]["codex"]["allowed"], true);
    assert_eq!(shown["agents"]["codex"]["model"], "gpt-test");

    let wrong_model = cli(root)
        .env("TEAROOM_ACTOR", &bot)
        .env("TEAROOM_PROJECT", &project)
        .args([
            "worker",
            "spawn",
            "--task",
            &task,
            "--agent",
            "codex",
            "--model",
            "other",
            "--prompt",
            "policy check",
        ])
        .output()
        .unwrap();
    assert!(!wrong_model.status.success());
    assert!(String::from_utf8_lossy(&wrong_model.stderr).contains("only allows model"));
}

#[test]
fn worker_policy_partial_flags_update_in_place_and_enforce_guards() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (_project, _task, bot) = seed(root);

    // Bot without --as owner is refused.
    let denied = cli(root)
        .env("TEAROOM_ACTOR", &bot)
        .args(["worker", "policy", "set", "--allow", "codex"])
        .output()
        .unwrap();
    assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("only owner"));

    // Worker is refused even with --as owner.
    let worker_denied = cli(root)
        .env("TEAROOM_WORKER", "worker-1")
        .args([
            "worker", "policy", "set", "--allow", "codex", "--as", "owner",
        ])
        .output()
        .unwrap();
    assert!(!worker_denied.status.success());
    assert!(String::from_utf8_lossy(&worker_denied.stderr).contains("a Worker may not"));

    // Partial update preserves existing defaults (pi stays allowed) and applies requested changes.
    let updated = cli(root)
        .env("TEAROOM_ACTOR", &bot)
        .args([
            "worker",
            "policy",
            "set",
            "--allow",
            "codex",
            "--allow",
            "claude",
            "--model",
            "codex=gpt-5",
            "--default-agent",
            "codex",
            "--allow-custom-command",
            "true",
            "--worktree-prompt",
            "true",
            "--as",
            "owner",
        ])
        .output()
        .unwrap();
    assert!(
        updated.status.success(),
        "{}",
        String::from_utf8_lossy(&updated.stderr)
    );
    let shown: Value = serde_json::from_slice(&updated.stdout).unwrap();
    assert_eq!(shown["defaultAgent"], "codex");
    assert_eq!(shown["allowCustomCommand"], true);
    assert_eq!(shown["worktreePrompt"], true);
    assert_eq!(shown["agents"]["pi"]["allowed"], true);
    assert_eq!(shown["agents"]["codex"]["allowed"], true);
    assert_eq!(shown["agents"]["codex"]["model"], "gpt-5");
    assert_eq!(shown["agents"]["claude"]["allowed"], true);

    // Follow-up partial update clears codex model, denies claude, disables worktreePrompt,
    // and leaves unspecified fields intact.
    let patched = ok(
        root,
        &[
            "worker",
            "policy",
            "set",
            "--deny",
            "claude",
            "--model",
            "codex=",
            "--worktree-prompt",
            "false",
            "--as",
            "owner",
        ],
    );
    assert_eq!(patched["defaultAgent"], "codex");
    assert_eq!(patched["allowCustomCommand"], true);
    assert_eq!(patched["worktreePrompt"], false);
    assert_eq!(patched["agents"]["pi"]["allowed"], true);
    assert_eq!(patched["agents"]["codex"]["allowed"], true);
    assert_eq!(patched["agents"]["codex"]["model"], Value::Null);
    assert_eq!(patched["agents"]["claude"]["allowed"], false);

    // Validation errors: mixing --json and partial flags, no flags, bad bool, bad --model.
    for (args, expected) in [
        (
            vec![
                "worker", "policy", "set", "--json", "{}", "--allow", "codex",
            ],
            "cannot be combined",
        ),
        (
            vec!["worker", "policy", "set", "--as", "owner"],
            "provide --json or at least one policy flag",
        ),
        (
            vec!["worker", "policy", "set", "--worktree-prompt", "yes"],
            "must be true or false",
        ),
        (
            vec!["worker", "policy", "set", "--model", "codex"],
            "expects <agent>=<model>",
        ),
    ] {
        let out = run(root, &args);
        assert!(!out.status.success(), "expected failure for {args:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(expected), "stderr for {args:?}: {err}");
    }
}

#[test]
fn task_help_prints_usage_and_exits_zero() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for flag in ["--help", "-h", "help"] {
        let out = run(root, &["task", flag]);
        assert!(
            out.status.success(),
            "task {flag} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            String::from_utf8_lossy(&out.stdout).contains("Usage: tearoom task <"),
            "unexpected stdout for task {flag}: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert!(out.stderr.is_empty());
    }
}

#[test]
fn wake_list_includes_bot_schedules_on_direct_projects() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let bot = ok(
        root,
        &["bot", "create", "--name", "lead", "--command", "/bin/false"],
    );
    let direct = bot["directProjectId"].as_str().unwrap().to_owned();
    let wake = ok(
        root,
        &[
            "wake",
            "create",
            "--project",
            &direct,
            "--every",
            "60",
            "--text",
            "Direct routine",
            "--to",
            "@lead",
        ],
    );
    let seq = wake["seq"].as_u64().unwrap().to_string();

    let listed = ok_lines(root, &["wake", "list"]);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["projectId"], direct);
    assert_eq!(listed[0]["seq"], wake["seq"]);
    assert_eq!(listed[0]["text"], "Direct routine");

    // User-visible project list still omits Bot direct Projects.
    assert!(ok_lines(root, &["project", "list"]).is_empty());

    ok(
        root,
        &["wake", "pause", "--project", &direct, "--seq", &seq],
    );
    assert!(ok_lines(root, &["wake", "list"]).is_empty());
    let all = ok_lines(root, &["wake", "list", "--all"]);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["projectId"], direct);
    assert_eq!(all[0]["paused"], true);
}

#[test]
fn worker_read_and_input_enforce_worker_isolation_and_mode_guards() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, _bot, _) = seed(root);
    let task = id(&ok(
        root,
        &["task", "create", "--project", &project, "--title", "Build"],
    ));
    let worker = id(&ok(
        root,
        &[
            "worker",
            "spawn",
            "--task",
            &task,
            "--command",
            "/bin/true",
            "--prompt",
            "check",
        ],
    ));

    // A Worker cannot read or send input to any Worker terminal.
    let read_as_worker = cli(root)
        .env("TEAROOM_WORKER", &worker)
        .args(["worker", "read", "--worker", &worker])
        .output()
        .unwrap();
    assert!(!read_as_worker.status.success());
    assert!(String::from_utf8_lossy(&read_as_worker.stderr).contains("read Worker terminals"));

    let input_as_worker = cli(root)
        .env("TEAROOM_WORKER", &worker)
        .args(["worker", "input", "--worker", &worker, "--key", "enter"])
        .output()
        .unwrap();
    assert!(!input_as_worker.status.success());
    assert!(
        String::from_utf8_lossy(&input_as_worker.stderr).contains("send input to Worker terminals")
    );

    // Mutually exclusive input modes are enforced.
    let bad_none = run(root, &["worker", "input", "--worker", &worker]);
    assert!(!bad_none.status.success());
    assert!(String::from_utf8_lossy(&bad_none.stderr).contains("exactly one of --text"));

    let bad_both = run(
        root,
        &[
            "worker", "input", "--worker", &worker, "--text", "y", "--key", "enter",
        ],
    );
    assert!(!bad_both.status.success());
    assert!(String::from_utf8_lossy(&bad_both.stderr).contains("exactly one of --text"));

    // A stopped/settled Worker refuses input.
    ok(root, &["worker", "stop", "--worker", &worker]);
    let after_stop = run(
        root,
        &["worker", "input", "--worker", &worker, "--key", "enter"],
    );
    assert!(!after_stop.status.success());
    assert!(String::from_utf8_lossy(&after_stop.stderr).contains("cannot accept input"));
}

#[test]
fn skill_command_supports_progressive_disclosure_topics() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    let overview = run(root, &["skill"]);
    assert!(overview.status.success());
    let overview_text = String::from_utf8_lossy(&overview.stdout);
    assert!(overview_text.contains("tearoom skill decisions"));
    assert!(overview_text.contains("tearoom skill workers"));

    for topic in ["decisions", "tasks", "workers", "wakes", "ops"] {
        let out = run(root, &["skill", topic]);
        assert!(out.status.success(), "skill {topic} failed");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            text.contains(&format!("tearoom skill: {topic}")),
            "skill {topic} missing header"
        );
    }

    let alias = run(root, &["--skill", "decisions"]);
    assert!(alias.status.success());
    assert!(String::from_utf8_lossy(&alias.stdout).contains("--ask-json"));

    let unknown = run(root, &["skill", "nonexistent"]);
    assert!(!unknown.status.success());
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("unknown skill topic"));

    let conflict = run(root, &["skill", "decisions", "--osc-adapter"]);
    assert!(!conflict.status.success());
    assert!(String::from_utf8_lossy(&conflict.stderr).contains("cannot combine"));
}

#[test]
fn task_note_ask_json_projects_structured_options_and_multi_questions() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    let bot = ok(
        root,
        &["bot", "create", "--name", "lead", "--command", "pi"],
    );
    let bot_id = bot["id"].as_str().unwrap().to_owned();
    let project = ok(
        root,
        &["project", "create", "--title", "Release", "--bot", &bot_id],
    );
    let project_id = project["id"].as_str().unwrap().to_owned();
    let task = ok(
        root,
        &[
            "task",
            "create",
            "--project",
            &project_id,
            "--title",
            "Ship",
        ],
    );
    let task_id = task["id"].as_str().unwrap().to_owned();

    // --ask-json with structured options + multi-question array implicitly addresses @owner.
    let ask_json = serde_json::json!({
        "questions": [
            {
                "question": "Rollout scope?",
                "options": [
                    {"label": "Canary 10%", "description": "Lower blast radius", "recommended": true},
                    {"label": "All users", "description": "Faster feedback"}
                ]
            },
            {
                "question": "Keep legacy toggle?",
                "options": [
                    {"label": "Yes, 1 release", "recommended": true},
                    {"label": "Remove now"}
                ]
            }
        ]
    })
    .to_string();
    let rec = ok(
        root,
        &[
            "task",
            "note",
            "--task",
            &task_id,
            "--as",
            &bot_id,
            "--text",
            "Two release choices:",
            "--ask-json",
            &ask_json,
        ],
    );
    let shown = ok(root, &["task", "show", "--task", &task_id]);
    assert_eq!(shown["openAsks"].as_array().unwrap().len(), 1);
    assert_eq!(shown["openAsks"][0]["seq"], rec["seq"]);
    assert_eq!(
        shown["openAsks"][0]["questions"][0]["question"],
        "Rollout scope?"
    );
    assert_eq!(
        shown["openAsks"][0]["questions"][0]["options"][0]["recommended"],
        true
    );

    // Combining --ask-option and --ask-json is refused.
    let both = run(
        root,
        &[
            "task",
            "note",
            "--task",
            &task_id,
            "--as",
            &bot_id,
            "--text",
            "Conflict",
            "--ask-option",
            "A",
            "--ask-json",
            "{}",
        ],
    );
    assert!(!both.status.success());
    assert!(String::from_utf8_lossy(&both.stderr).contains("cannot be combined"));

    // Invalid ask payloads fail fast on both task note and project send.
    let bad_task = run(
        root,
        &[
            "task",
            "note",
            "--task",
            &task_id,
            "--as",
            &bot_id,
            "--text",
            "Bad",
            "--ask-json",
            r#"{"questions":[]}"#,
        ],
    );
    assert!(!bad_task.status.success());
    assert!(String::from_utf8_lossy(&bad_task.stderr).contains("cannot be empty"));

    let bad_proj = run(
        root,
        &[
            "project",
            "send",
            "--project",
            &project_id,
            "--as",
            &bot_id,
            "--json",
            r#"{"text":"Bad","mentions":["owner"],"ask":{"options":[{"label":""}]}}"#,
        ],
    );
    assert!(!bad_proj.status.success());
    assert!(String::from_utf8_lossy(&bad_proj.stderr).contains("invalid ask"));
}

#[test]
fn project_restart_stop_drains_unread_inbox_without_session_reset() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    let bot = ok(
        root,
        &["bot", "create", "--name", "lead", "--command", "pi"],
    );
    let bot_id = bot["id"].as_str().unwrap().to_owned();
    let direct = bot["directProjectId"].as_str().unwrap().to_owned();

    // Send a message so bot_inbox has 1 unread item (service autostart is off in unit tests).
    let _ = run(
        root,
        &[
            "project",
            "send",
            "--project",
            &direct,
            "--text",
            "Start work",
        ],
    );
    let store = tearoom::store::Store::open(root.join("workspace")).unwrap();
    assert_eq!(store.inbox(&direct, &bot_id, false).unwrap().len(), 1);

    // --stop drains unread inbox items without appending a session_reset boundary.
    let stopped = ok(
        root,
        &[
            "project",
            "restart",
            "--project",
            &direct,
            "--bot",
            &bot_id,
            "--confirm",
            "--stop",
        ],
    );
    assert_eq!(stopped["stopped"], true);
    assert_eq!(stopped["acknowledged"], 1);
    assert!(store.inbox(&direct, &bot_id, false).unwrap().is_empty());
    let records = store.read_project(&direct, 0, None).unwrap();
    assert_eq!(
        records.len(),
        1,
        "stop must not append a session_reset record"
    );
}

#[test]
fn worker_policy_priority_migrates_and_preserves_disabled_order() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let legacy = r#"{"defaultAgent":"pi","agents":{"pi":{"allowed":true},"codex":{"allowed":true},"claude":{"allowed":false}}}"#;
    seed(root);
    db(root).execute("INSERT INTO workspace_settings(key,value_json,updated_at,updated_by) VALUES('worker_policy',?1,'','owner') ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json", [legacy]).unwrap();
    let loaded = ok(root, &["worker", "policy", "show"]);
    assert_eq!(
        loaded["priority"],
        serde_json::json!(["pi", "claude", "codex"])
    );
    let policy = ok(
        root,
        &["worker", "policy", "set", "--json", legacy, "--as", "owner"],
    );
    assert_eq!(
        policy["priority"],
        serde_json::json!(["pi", "claude", "codex"])
    );
    let policy = ok(
        root,
        &[
            "worker",
            "policy",
            "set",
            "--priority",
            "codex,pi,claude",
            "--as",
            "owner",
        ],
    );
    assert_eq!(policy["defaultAgent"], "codex");
    let policy = ok(
        root,
        &[
            "worker", "policy", "set", "--deny", "codex", "--as", "owner",
        ],
    );
    assert_eq!(policy["defaultAgent"], "pi");
    let policy = ok(
        root,
        &[
            "worker", "policy", "set", "--allow", "codex", "--as", "owner",
        ],
    );
    assert_eq!(policy["defaultAgent"], "codex");
    let policy = ok(
        root,
        &[
            "worker",
            "policy",
            "set",
            "--default-agent",
            "pi",
            "--as",
            "owner",
        ],
    );
    assert_eq!(
        policy["priority"],
        serde_json::json!(["pi", "codex", "claude"])
    );
    for args in [
        vec!["--priority", "pi,pi"],
        vec!["--priority", "bogus"],
        vec!["--deny", "pi", "--deny", "codex"],
        vec!["--default-agent", "claude"],
    ] {
        let output = cli(root)
            .args(["worker", "policy", "set"])
            .args(args)
            .args(["--as", "owner"])
            .output()
            .unwrap();
        assert!(!output.status.success());
    }
    assert_eq!(
        ok(root, &["worker", "policy", "show"])["priority"],
        policy["priority"]
    );
}

#[test]
fn task_note_ask_action_skip_writes_explicit_field_and_clears_ask() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let bot = ok(
        root,
        &["bot", "create", "--name", "lead", "--command", "/bin/true"],
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let project = ok(
        root,
        &["project", "create", "--title", "Board", "--bot", "lead"],
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let task = ok(
        root,
        &[
            "task",
            "create",
            "--project",
            &project,
            "--title",
            "Verify skip",
            "--assign",
            &bot,
        ],
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let ask = ok(
        root,
        &[
            "task",
            "note",
            "--task",
            &task,
            "--as",
            &bot,
            "--text",
            "Ship now?",
            "--ask-option",
            "Yes",
            "--ask-option",
            "No",
        ],
    );
    let ask_seq = ask["seq"].as_u64().unwrap();
    assert_eq!(
        ok(root, &["task", "show", "--task", &task])["openAsks"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Reject missing --reply-to and unknown --ask-action values.
    assert!(!cli(root)
        .args([
            "task",
            "note",
            "--task",
            &task,
            "--text",
            "Skipped",
            "--ask-action",
            "skip",
        ])
        .output()
        .unwrap()
        .status
        .success());
    assert!(!cli(root)
        .args([
            "task",
            "note",
            "--task",
            &task,
            "--text",
            "Skipped",
            "--reply-to",
            &ask_seq.to_string(),
            "--ask-action",
            "dismiss",
        ])
        .output()
        .unwrap()
        .status
        .success());

    let skip = ok(
        root,
        &[
            "task",
            "note",
            "--task",
            &task,
            "--text",
            "Skipped",
            "--reply-to",
            &ask_seq.to_string(),
            "--quiet",
            "--ask-action",
            "skip",
        ],
    );
    assert_eq!(skip["content"]["ask_action"], "skip");
    assert_eq!(skip["content"]["reply_to"], ask_seq);
    assert_eq!(skip["content"]["quiet"], true);
    assert!(ok(root, &["task", "show", "--task", &task])["openAsks"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn worker_policy_show_surfaces_active_quota_cooldowns_and_recommended_agent() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let _ = seed(root);

    ok(
        root,
        &[
            "worker",
            "policy",
            "set",
            "--allow",
            "codex",
            "--allow",
            "pi",
            "--priority",
            "codex,pi",
            "--as",
            "owner",
        ],
    );
    let clean = ok(root, &["worker", "policy", "show"]);
    assert_eq!(clean["defaultAgent"], "codex");
    assert!(clean.get("cooldowns").is_none());
    assert!(clean.get("recommendedAgent").is_none());

    let store = tearoom::store::Store::open(root.join("workspace")).unwrap();
    store
        .record_agent_cooldown(
            "codex",
            "w-limit01",
            "You've hit your usage limit. Try again at 10:12 PM.",
            900,
        )
        .unwrap();

    let cooling = ok(root, &["worker", "policy", "show"]);
    assert_eq!(cooling["defaultAgent"], "codex");
    assert_eq!(cooling["recommendedAgent"], "pi");
    assert_eq!(cooling["cooldowns"]["codex"]["workerId"], "w-limit01");
    assert!(cooling["cooldowns"]["codex"]["reason"]
        .as_str()
        .unwrap()
        .contains("usage limit"));
}

#[test]
fn project_send_ack_up_to_acknowledges_inbox_atomically_and_validates_early() {
    use tearoom::core::{AppendRequest, OWNER_AUTHOR};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (project, _task, bot) = seed(root);

    // Seed two owner messages addressing Bot (inbox_seq 1, 2) without needing a live service.
    let store = tearoom::store::Store::open(root.join("workspace")).unwrap();
    for (idx, body) in [(1, "first"), (2, "second")] {
        store
            .append_project(
                &project,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &serde_json::json!({"text": body, "mentions": [&bot]}).to_string(),
                    idempotency_key: &format!("seed-{idx}"),
                    allow_runtime_author: false,
                },
            )
            .unwrap();
    }

    // Invalid --ack-up-to 0 and owner actor fail before writing any Record.
    let before_count: i64 = db(root)
        .query_row(
            "SELECT COUNT(*) FROM project_records WHERE project_id=?1",
            [&project],
            |r| r.get(0),
        )
        .unwrap();
    let bad_zero = run(
        root,
        &[
            "project",
            "send",
            "--project",
            &project,
            "--as",
            &bot,
            "--text",
            "nope",
            "--ack-up-to",
            "0",
        ],
    );
    assert!(!bad_zero.status.success());
    let bad_owner = run(
        root,
        &[
            "project",
            "send",
            "--project",
            &project,
            "--as",
            "owner",
            "--text",
            "nope",
            "--ack-up-to",
            "1",
        ],
    );
    assert!(!bad_owner.status.success());
    let after_failed: i64 = db(root)
        .query_row(
            "SELECT COUNT(*) FROM project_records WHERE project_id=?1",
            [&project],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(before_count, after_failed);

    // Partial ack via --as + --text.
    let first_reply = ok(
        root,
        &[
            "project",
            "send",
            "--project",
            &project,
            "--as",
            &bot,
            "--text",
            "handled first",
            "--ack-up-to",
            "1",
        ],
    );
    assert_eq!(first_reply["acknowledged"], 1);
    let remaining_out = run(
        root,
        &["project", "inbox", "--project", &project, "--bot", &bot],
    );
    let remaining: Vec<Value> = String::from_utf8_lossy(&remaining_out.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0]["inbox_seq"], 2);

    // Remaining ack via TEAROOM_ACTOR + --json.
    let second_out = cli(root)
        .env("TEAROOM_ACTOR", &bot)
        .args([
            "project",
            "send",
            "--project",
            &project,
            "--json",
            r#"{"text":"handled second"}"#,
            "--ack-up-to",
            "2",
        ])
        .output()
        .unwrap();
    assert!(
        second_out.status.success(),
        "{}",
        String::from_utf8_lossy(&second_out.stderr)
    );
    let second_reply: Value = serde_json::from_slice(&second_out.stdout).unwrap();
    assert_eq!(second_reply["acknowledged"], 1);
    let empty_out = run(
        root,
        &["project", "inbox", "--project", &project, "--bot", &bot],
    );
    assert!(String::from_utf8_lossy(&empty_out.stdout).trim().is_empty());
}

#[test]
fn task_note_ack_up_to_uses_env_flag_or_direct_project_and_blocks_workers() {
    use tearoom::core::{AppendRequest, OWNER_AUTHOR};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (_project, task, bot) = seed(root);

    let store = tearoom::store::Store::open(root.join("workspace")).unwrap();
    let direct_project = store.bot_direct_project(&bot).unwrap().unwrap();

    // Seed two Task comment notifications in Bot's Direct Project inbox (inbox_seq 1, 2).
    for (idx, body) in [(1, "please check"), (2, "follow up")] {
        store
            .append_task_comment(
                &task,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &serde_json::json!({"text": body, "mentions": [&bot]}).to_string(),
                    idempotency_key: &format!("note-{idx}"),
                    allow_runtime_author: false,
                },
                std::slice::from_ref(&bot),
            )
            .unwrap();
    }
    let unread = store.inbox(&direct_project, &bot, false).unwrap();
    assert_eq!(unread.len(), 2);

    // --project without --ack-up-to is refused.
    let bad_proj = run(
        root,
        &[
            "task",
            "note",
            "--task",
            &task,
            "--as",
            &bot,
            "--project",
            &direct_project,
            "--text",
            "bad",
        ],
    );
    assert!(!bad_proj.status.success());

    // Ack seq 1 using TEAROOM_PROJECT + TEAROOM_ACTOR.
    let first_out = cli(root)
        .env("TEAROOM_ACTOR", &bot)
        .env("TEAROOM_PROJECT", &direct_project)
        .args([
            "task",
            "note",
            "--task",
            &task,
            "--text",
            "ack 1 via env",
            "--ack-up-to",
            "1",
        ])
        .output()
        .unwrap();
    assert!(
        first_out.status.success(),
        "{}",
        String::from_utf8_lossy(&first_out.stderr)
    );
    let first_json: Value = serde_json::from_slice(&first_out.stdout).unwrap();
    assert_eq!(first_json["acknowledged"], 1);
    assert_eq!(store.inbox(&direct_project, &bot, false).unwrap().len(), 1);

    // Ack seq 2 using explicit --as + fallback to Direct Project (no --project / TEAROOM_PROJECT).
    let second_json = ok(
        root,
        &[
            "task",
            "note",
            "--task",
            &task,
            "--as",
            &bot,
            "--text",
            "ack 2 via direct project",
            "--ack-up-to",
            "2",
        ],
    );
    assert_eq!(second_json["acknowledged"], 1);
    assert!(store
        .inbox(&direct_project, &bot, false)
        .unwrap()
        .is_empty());

    // Ack seq 3 using explicit --project + --as.
    store
        .append_task_comment(
            &task,
            AppendRequest {
                author: OWNER_AUTHOR,
                content: &serde_json::json!({"text": "one more", "mentions": [&bot]}).to_string(),
                idempotency_key: "note-3",
                allow_runtime_author: false,
            },
            std::slice::from_ref(&bot),
        )
        .unwrap();
    let third_json = ok(
        root,
        &[
            "task",
            "note",
            "--task",
            &task,
            "--as",
            &bot,
            "--project",
            &direct_project,
            "--text",
            "ack 3 via flag",
            "--ack-up-to",
            "3",
        ],
    );
    assert_eq!(third_json["acknowledged"], 1);
    assert!(store
        .inbox(&direct_project, &bot, false)
        .unwrap()
        .is_empty());

    // A Worker may not pass --ack-up-to.
    let worker_bad = cli(root)
        .env("TEAROOM_WORKER", "w-fake")
        .env("TEAROOM_TASK", &task)
        .args([
            "task",
            "note",
            "--task",
            &task,
            "--text",
            "worker note",
            "--ack-up-to",
            "2",
        ])
        .output()
        .unwrap();
    assert!(!worker_bad.status.success());
    assert!(String::from_utf8_lossy(&worker_bad.stderr).contains("Worker may not pass --ack-up-to"));
}
