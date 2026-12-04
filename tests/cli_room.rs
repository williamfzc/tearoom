//! Black-box contract for Format-5 Bot, Room, Record, and single-workspace CLI commands.
use std::path::Path;
use std::process::Command;

fn cmd(home: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tearoom"));
    command
        .env("TEAROOM_HOME", home)
        .env("TEAROOM_SERVICE_DIR", home.join(".service"))
        .env("HC_SESSION", format!("tearoom-test-{}", std::process::id()))
        .env("HC_SOCKET", home.join(".hc.sock"))
        .env("PATH", "/usr/bin:/bin")
        .env("TEAROOM_HC_AUTOSTART", "0");
    command
}

#[test]
fn installed_skill_exposes_pi_extension_without_a_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let output = cmd(dir.path())
        .args(["skill", "--pi-extension"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, include_bytes!("../scripts/pi-hc-status.ts"));
    assert!(!dir.path().join("tearoom.sqlite").exists());

    let guide = cmd(dir.path()).arg("skill").output().unwrap();
    assert!(guide.status.success());
    assert!(String::from_utf8(guide.stdout)
        .unwrap()
        .contains("tearoom agent guide"));
}

#[test]
fn missing_or_retired_format4_workspace_exits_with_code_4() {
    let empty = tempfile::tempdir().unwrap();
    let out = cmd(empty.path()).args(["bot", "list"]).output().unwrap();
    assert_eq!(out.status.code(), Some(4));

    let f4 = tempfile::tempdir().unwrap();
    std::fs::write(
        f4.path().join("store.json"),
        r#"{"format":4,"backend":"jsonl"}"#,
    )
    .unwrap();
    let out_open = cmd(f4.path()).args(["bot", "list"]).output().unwrap();
    assert_eq!(out_open.status.code(), Some(4));
    let out_init = cmd(f4.path())
        .args(["bot", "create", "--name", "b", "--command", "pi"])
        .output()
        .unwrap();
    assert_eq!(out_init.status.code(), Some(4));
}

#[test]
fn bot_room_send_progress_and_known_author_contract() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("ws");

    // 1. Bot create initializes pure Markdown home + SQLite entry without hidden default Rooms.
    let bot_out = cmd(&home)
        .args([
            "bot",
            "create",
            "--name",
            "Builder",
            "--command",
            "pi",
            "--arg",
            "--model",
            "--arg",
            "fast",
            "--soul",
            "# Builder\n\nBuilds and checks work.",
        ])
        .output()
        .unwrap();
    assert!(
        bot_out.status.success(),
        "{}",
        String::from_utf8_lossy(&bot_out.stderr)
    );
    let bot: serde_json::Value = serde_json::from_slice(&bot_out.stdout).unwrap();
    let bot_id = bot["id"].as_str().unwrap().to_owned();
    assert_eq!(bot["name"], "Builder");
    assert_eq!(bot["purpose"], "Builds and checks work.");
    assert!(home.join("bots").join(&bot_id).join("SOUL.md").is_file());
    assert!(home.join("bots").join(&bot_id).join("AGENTS.md").is_file());
    assert!(home.join("bots").join(&bot_id).join("CLAUDE.md").is_file());
    assert!(!home.join("bots").join(&bot_id).join("bot.json").exists());

    // No hidden General Room auto-created.
    let list_rooms = cmd(&home).args(["room", "list"]).output().unwrap();
    assert!(list_rooms.status.success());
    assert!(list_rooms.stdout.is_empty());

    // 2. Management Room + Child task Room (#number, starter title, tags).
    let mgmt_out = cmd(&home)
        .args([
            "room", "create", "--title", "Tearoom", "--bot", &bot_id, "--tag", "Core",
        ])
        .output()
        .unwrap();
    assert!(mgmt_out.status.success());
    let mgmt: serde_json::Value = serde_json::from_slice(&mgmt_out.stdout).unwrap();
    let mgmt_id = mgmt["id"].as_str().unwrap().to_owned();
    assert_eq!(mgmt["number"], 1);
    assert_eq!(mgmt["tags"], serde_json::json!(["core"]));

    let task_out = cmd(&home)
        .args([
            "room",
            "create",
            "--parent",
            "#1",
            "--bot",
            "Builder",
            "--tag",
            "auth",
            "--tag",
            "v2",
            "--note",
            "Fix login flow.\nMore details here.",
        ])
        .output()
        .unwrap();
    assert!(
        task_out.status.success(),
        "{}",
        String::from_utf8_lossy(&task_out.stderr)
    );
    let task: serde_json::Value = serde_json::from_slice(&task_out.stdout).unwrap();
    let task_id = task["id"].as_str().unwrap().to_owned();
    assert_eq!(task["number"], 2);
    assert_eq!(task["title"], "Fix login flow.");
    assert_eq!(task["tags"], serde_json::json!(["auth", "v2"]));

    // Update room title & tags via unified `room update` using #number reference.
    assert!(cmd(&home)
        .args([
            "room",
            "update",
            "--room",
            "#2",
            "--title",
            "Format 5",
            "--add-tag",
            "urgent",
            "--remove-tag",
            "v2",
        ])
        .output()
        .unwrap()
        .status
        .success());

    // Filter via --tag, --status, --query.
    let by_tag = cmd(&home)
        .args(["room", "list", "--tag", "auth", "--tag", "urgent"])
        .output()
        .unwrap();
    assert!(by_tag.status.success());
    assert_eq!(String::from_utf8(by_tag.stdout).unwrap().lines().count(), 1);

    // Top-level Room refuses --progress.
    let bad_mgmt = cmd(&home)
        .args([
            "send",
            "--room",
            &mgmt_id,
            "--progress",
            "delivered",
            "--text",
            "nope",
        ])
        .output()
        .unwrap();
    assert_eq!(bad_mgmt.status.code(), Some(1));

    // Unknown author and reserved tearoom author are refused.
    let bad_author = cmd(&home)
        .args(["send", "--room", &task_id, "--as", "ghost", "--text", "hi"])
        .output()
        .unwrap();
    assert_eq!(bad_author.status.code(), Some(1));
    let bad_runtime = cmd(&home)
        .args([
            "send", "--room", &task_id, "--as", "tearoom", "--text", "hi",
        ])
        .output()
        .unwrap();
    assert_eq!(bad_runtime.status.code(), Some(1));

    // Progress transitions work on child Room and project via room show & room list --bot.
    assert!(cmd(&home)
        .args([
            "send",
            "--room",
            &task_id,
            "--as",
            "Builder",
            "--progress",
            "waiting",
            "--text",
            "Waiting for CI",
        ])
        .output()
        .unwrap()
        .status
        .success());
    let show = cmd(&home)
        .args(["room", "show", "--room", "#2"])
        .output()
        .unwrap();
    let show_json: serde_json::Value = serde_json::from_slice(&show.stdout).unwrap();
    assert_eq!(show_json["progress"], "waiting");
    assert_eq!(show_json["waiting_on"], "Waiting for CI");
    assert_eq!(show_json["number"], 2);
    assert_eq!(show_json["tags"], serde_json::json!(["auth", "urgent"]));

    // Bot can ask @owner and later resolve via canceled or delivered.
    assert!(cmd(&home)
        .args([
            "send",
            "--room",
            "#2",
            "--as",
            &bot_id,
            "--to",
            "@owner",
            "--text",
            "Approve target scope?",
        ])
        .output()
        .unwrap()
        .status
        .success());
    let ask_show: serde_json::Value = serde_json::from_slice(
        &cmd(&home)
            .args(["room", "show", "--room", "#2"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert_eq!(ask_show["owner_ask_seq"], 3);

    assert!(cmd(&home)
        .args([
            "send",
            "--room",
            "#2",
            "--progress",
            "canceled",
            "--text",
            "Superseded by another plan",
        ])
        .output()
        .unwrap()
        .status
        .success());
    let by_canceled = cmd(&home)
        .args(["room", "list", "--status", "canceled", "--query", "Format"])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(by_canceled.stdout)
            .unwrap()
            .lines()
            .count(),
        1
    );

    assert!(cmd(&home)
        .args([
            "send",
            "--room",
            &task_id,
            "--as",
            &bot_id,
            "--progress",
            "delivered",
            "--text",
            "All checks passed",
        ])
        .output()
        .unwrap()
        .status
        .success());
    let by_bot = cmd(&home)
        .args(["room", "list", "--bot", "Builder"])
        .output()
        .unwrap();
    let lines: Vec<serde_json::Value> = String::from_utf8(by_bot.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1]["progress"], "delivered");

    // Rename Bot preserves history and roster.
    assert!(cmd(&home)
        .args(["bot", "update", "--bot", "Builder", "--name", "Maker"])
        .output()
        .unwrap()
        .status
        .success());
    // Deleting Bot on a roster is refused; deleting child then parent succeeds.
    assert!(!cmd(&home)
        .args(["bot", "delete", "--bot", "Maker"])
        .output()
        .unwrap()
        .status
        .success());
    assert!(!cmd(&home)
        .args(["room", "delete", "--room", &mgmt_id, "--confirm"])
        .output()
        .unwrap()
        .status
        .success());
    assert!(cmd(&home)
        .args(["room", "delete", "--room", &task_id, "--confirm"])
        .output()
        .unwrap()
        .status
        .success());
    assert!(cmd(&home)
        .args(["room", "delete", "--room", &mgmt_id, "--confirm"])
        .output()
        .unwrap()
        .status
        .success());
    assert!(cmd(&home)
        .args(["bot", "delete", "--bot", "Maker"])
        .output()
        .unwrap()
        .status
        .success());
}

/// Runs one command and returns its success flag and parsed last stdout line.
fn run(home: &Path, args: &[&str]) -> (bool, serde_json::Value) {
    let out = cmd(home).args(args).output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    let last = text
        .trim()
        .lines()
        .rev()
        .find_map(|l| serde_json::from_str(l).ok());
    (
        out.status.success(),
        last.unwrap_or(serde_json::Value::Null),
    )
}

#[test]
fn a_bot_direct_room_is_looked_up_or_created_and_never_a_parent() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("ws");
    let (ok, bot) = run(
        &home,
        &["bot", "create", "--name", "Builder", "--command", "pi"],
    );
    assert!(ok);
    let bot_id = bot["id"].as_str().unwrap().to_owned();

    let (ok, first) = run(&home, &["room", "create", "--direct", "--bot", "Builder"]);
    assert!(ok);
    assert_eq!(first["kind"], "direct");
    assert_eq!(first["title"], "Builder");
    assert_eq!(first["roster"], serde_json::json!([bot_id]));
    let number = format!("#{}", first["number"]);
    let (_, again) = run(&home, &["room", "create", "--direct", "--bot", &bot_id]);
    assert_eq!(again["id"], first["id"]);
    assert!(
        !run(
            &home,
            &["room", "create", "--direct", "--bot", "Builder", "--title", "X"]
        )
        .0
    );
    assert!(
        !run(
            &home,
            &["room", "create", "--parent", &number, "--bot", "Builder"]
        )
        .0
    );
    assert!(
        !run(
            &home,
            &[
                "room",
                "update",
                "--room",
                &number,
                "--coordinator",
                "Builder"
            ]
        )
        .0
    );
    // A direct Room carries no tags, so tag patches are refused like roster edits.
    assert!(
        !run(
            &home,
            &["room", "update", "--room", &number, "--add-tag", "pinned"]
        )
        .0
    );
    assert!(
        !run(
            &home,
            &[
                "room",
                "update",
                "--room",
                &number,
                "--remove-tag",
                "pinned"
            ]
        )
        .0
    );

    // The direct Room is a Room, but not a project.
    let (ok, project) = run(
        &home,
        &["room", "create", "--title", "Release", "--bot", "Builder"],
    );
    assert!(ok);
    assert_eq!(project["kind"], "project");
    let listed = cmd(&home)
        .args(["room", "list", "--top-level"])
        .output()
        .unwrap();
    let top: Vec<serde_json::Value> = String::from_utf8(listed.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(top.len(), 1);
    assert_eq!(top[0]["id"], project["id"]);

    // A structured ask needs the owner until a referenced owner reply lands.
    let ask = r#"{"text":"A or B?","mentions":["owner"],"ask":{"options":["A","B"]}}"#;
    let (ok, _) = run(
        &home,
        &["send", "--room", &number, "--as", &bot_id, "--json", ask],
    );
    assert!(ok);
    let (_, asked) = run(&home, &["room", "show", "--room", &number]);
    assert_eq!(asked["kind"], "direct");
    assert_eq!(asked["needs_you"], serde_json::json!(["ask"]));
    assert_eq!(asked["owner_ask_seq"], 1);
    let reply = format!("{number}#1");
    let (ok, _) = run(
        &home,
        &[
            "send",
            "--room",
            &number,
            "--reply-to",
            &reply,
            "--text",
            "A",
        ],
    );
    assert!(ok);
    let (_, answered) = run(&home, &["room", "show", "--room", &number]);
    assert_eq!(answered["needs_you"], serde_json::json!([]));
    assert!(answered.get("owner_ask_seq").is_none());

    // Deleting the Builder takes its conversation, once confirmed. A project
    // roster still protects it; the direct Room alone needs only --confirm.
    let project_ref = project["id"].as_str().unwrap();
    assert!(!run(&home, &["bot", "delete", "--bot", "Builder", "--confirm"]).0);
    assert!(
        run(
            &home,
            &["room", "delete", "--room", project_ref, "--confirm"]
        )
        .0
    );
    assert!(!run(&home, &["bot", "delete", "--bot", "Builder"]).0);
    assert!(run(&home, &["bot", "delete", "--bot", "Builder", "--confirm"]).0);
    assert!(!run(&home, &["room", "show", "--room", &number]).0);
}

#[test]
fn confirmed_bot_deletion_waits_until_its_direct_panel_is_released() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("ws");
    let (ok, bot) = run(
        &home,
        &["bot", "create", "--name", "Builder", "--command", "pi"],
    );
    assert!(ok);
    let (ok, room) = run(&home, &["room", "create", "--direct", "--bot", "Builder"]);
    assert!(ok);
    let bot_id = bot["id"].as_str().unwrap();
    let room_id = room["id"].as_str().unwrap();
    let store = tearoom::store::Store::open(&home).unwrap();
    store.mark_active_panel(room_id, bot_id).unwrap();

    let args = ["bot", "delete", "--bot", bot_id, "--confirm"];
    assert!(!run(&home, &args).0);
    assert!(store.get_room(room_id).unwrap().is_some());
    store.clear_active_panel(room_id, bot_id).unwrap();
    assert!(!run(&home, &args[..4]).0);
    assert!(run(&home, &args).0);
    assert!(store.get_room(room_id).unwrap().is_none());
}
