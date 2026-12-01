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
        .env("TEAROOM_HERDR_BIN", home.join("missing-herdr"));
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
        .args(["bot", "init", "--name", "b", "--command", "pi"])
        .output()
        .unwrap();
    assert_eq!(out_init.status.code(), Some(4));
}

#[test]
fn bot_room_send_progress_and_known_author_contract() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("ws");

    // 1. Bot init creates pure Markdown home + SQLite entry without hidden default Rooms.
    let bot_out = cmd(&home)
        .args([
            "bot",
            "init",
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

    // 2. Management Room + Child task Room.
    let mgmt_out = cmd(&home)
        .args(["room", "init", "--title", "Tearoom", "--bot", &bot_id])
        .output()
        .unwrap();
    assert!(mgmt_out.status.success());
    let mgmt: serde_json::Value = serde_json::from_slice(&mgmt_out.stdout).unwrap();
    let mgmt_id = mgmt["id"].as_str().unwrap().to_owned();

    let task_out = cmd(&home)
        .args([
            "room",
            "init",
            "--title",
            "Format 5",
            "--parent",
            &mgmt_id,
            "--bot",
            "Builder",
            "--note",
            "Initial brief",
        ])
        .output()
        .unwrap();
    assert!(task_out.status.success());
    let task: serde_json::Value = serde_json::from_slice(&task_out.stdout).unwrap();
    let task_id = task["id"].as_str().unwrap().to_owned();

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
        .args(["room", "show", "--room", &task_id])
        .output()
        .unwrap();
    let show_json: serde_json::Value = serde_json::from_slice(&show.stdout).unwrap();
    assert_eq!(show_json["progress"], "waiting");
    assert_eq!(show_json["waiting_on"], "Waiting for CI");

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
