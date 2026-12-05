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
