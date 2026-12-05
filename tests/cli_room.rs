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
    // `room create` projects like `room list`: a fresh task Room is todo.
    assert_eq!(task["progress"], "todo");
    // A child Room advertises its parent's files directory from birth (the
    // wake envelope names it TEAROOM_PARENT_FILES), so the directory exists
    // before any Agent looks at it.
    assert!(
        home.join("rooms").join(&mgmt_id).join("files").is_dir(),
        "room create --parent creates the parent's files directory"
    );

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
    // Nothing is queued for this Room yet, and the join recipe reaches it.
    assert_eq!(show_json["undelivered"], 0);
    let recipe = show_json["joinRecipe"].as_str().unwrap();
    assert!(recipe.contains("export TEAROOM_HOME="), "{recipe}");
    assert!(recipe.contains("export HC_SOCKET="), "{recipe}");
    assert!(recipe.contains("tearoom send --room '#2'"), "{recipe}");
    assert!(recipe.ends_with("say what you want from the Bot in the send line above"));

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

    // History search finds by outcome too: the delivered note is matched
    // case-insensitively even though only `title` says "Format".
    let by_outcome = cmd(&home)
        .args([
            "room",
            "list",
            "--status",
            "delivered",
            "--query",
            "checks passed",
        ])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(by_outcome.stdout)
            .unwrap()
            .lines()
            .count(),
        1,
        "--query matches the projected outcome text"
    );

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

/// Runs a command expected to fail; gives its success and its stderr.
fn refused(home: &Path, args: &[&str]) -> (bool, String) {
    let out = cmd(home).args(args).output().unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stderr).to_string(),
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

    // A direct Room's title follows its Bot while it still equals the Bot's
    // previous name — both directions here, since the owner never titled it.
    assert!(
        run(
            &home,
            &["bot", "update", "--bot", "Builder", "--name", "Namer"]
        )
        .0
    );
    let (_, titled) = run(&home, &["room", "show", "--room", &number]);
    assert_eq!(titled["title"], "Namer");
    assert!(
        run(
            &home,
            &["bot", "update", "--bot", "Namer", "--name", "Builder"]
        )
        .0
    );
    let (_, retitled) = run(&home, &["room", "show", "--room", &number]);
    assert_eq!(retitled["title"], "Builder");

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

/// A `wake` clause is validated against the Room roster and the writer before
/// anything is stored, `wake.to` is rewritten to resolved Bot ids, `room
/// show` reports `openWakes`, and an open one-shot wait implies `waiting`
/// (docs/architecture/wakes.md). The service scheduler acts on open wakes;
/// these are the write-path refusals and the read-side projection.
#[test]
fn wake_clauses_validate_on_write_and_project_as_open_wakes() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("ws");
    let (ok, bot) = run(
        &home,
        &["bot", "create", "--name", "Builder", "--command", "pi"],
    );
    assert!(ok);
    let bot_id = bot["id"].as_str().unwrap().to_owned();
    let (ok, room) = run(
        &home,
        &["room", "create", "--title", "Ops", "--bot", "Builder"],
    );
    assert!(ok);
    let room_id = room["id"].as_str().unwrap().to_owned();

    // A valid wake is stored with `to` resolved to immutable Bot ids, and
    // activates the service like any wake-able Record. This environment has
    // no `hc` core, so activation fails after the append; the Record stays.
    let wake = r#"{"text":"CI finished","wake":{"to":["@self"],"at":"2026-12-05T09:00:00+08:00"}}"#;
    let out = cmd(&home)
        .args([
            "send", "--room", &room_id, "--as", "Builder", "--json", wake,
        ])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() || stderr.contains("service did not start"),
        "{stderr}"
    );
    let (_, record) = run(&home, &["read", "--room", &room_id, "--tail", "1"]);
    assert_eq!(record["content"]["wake"]["to"], serde_json::json!([bot_id]));

    // `room show` reports the open wake as stored facts; nothing fires yet.
    let (_, show) = run(&home, &["room", "show", "--room", &room_id]);
    let wakes = show["openWakes"].as_array().unwrap();
    assert_eq!(wakes.len(), 1);
    assert_eq!(wakes[0]["seq"], 1);
    assert_eq!(wakes[0]["author"], bot_id);
    assert_eq!(wakes[0]["text"], "CI finished");
    assert_eq!(wakes[0]["life"], "wait");
    assert_eq!(wakes[0]["to"], serde_json::json!([bot_id]));
    assert_eq!(wakes[0]["schedule"]["kind"], "at");
    assert_eq!(wakes[0]["schedule"]["at"], "2026-12-05T09:00:00+08:00");
    assert_eq!(wakes[0]["run"], serde_json::Value::Null);
    assert_eq!(wakes[0]["lastFiring"], serde_json::Value::Null);

    // Every refusal class exits 1 with its `wake: ` message.
    let refusals = [
        (
            r#"{"text":"x","wake":{}}"#.to_owned(),
            "wake: to is required",
        ),
        (
            r#"{"text":"x","wake":{"to":["@owner"],"in":60}}"#.to_owned(),
            "wake: @owner is not a wake recipient",
        ),
        (
            r#"{"text":"x","wake":{"to":["@all"],"in":60}}"#.to_owned(),
            "wake: @all is not a wake recipient",
        ),
        (
            r#"{"text":"x","wake":{"to":["Ghost"],"in":60}}"#.to_owned(),
            "wake: recipient \"Ghost\" is not on the Room roster",
        ),
        (
            format!(r#"{{"text":"x","wake":{{"to":["{bot_id}"],"in":0}}}}"#),
            "wake: in must be at least 1 second",
        ),
        (
            format!(r#"{{"text":"x","wake":{{"to":["{bot_id}"]}}}}"#),
            "nothing to wait for",
        ),
        (
            r#"{"text":"   ","wake":{"to":["@owner"],"in":60}}"#.to_owned(),
            "wake: text must say what the wait is for",
        ),
        (
            r#"{"wake":{"to":["@owner"],"in":60}}"#.to_owned(),
            "wake: text must say what the wait is for",
        ),
        (
            format!(r#"{{"text":"x","wake":{{"to":["{bot_id}","Builder"],"in":60}}}}"#),
            "mentioned more than once",
        ),
        (
            format!(r#"{{"text":"x","wake":{{"to":["{bot_id}"],"every":30}}}}"#),
            "wake: every must be at least 60 seconds",
        ),
        (
            format!(r#"{{"text":"x","wake":{{"to":["{bot_id}"],"in":60,"once":true}}}}"#),
            "wake: once is only valid with every and run",
        ),
        (
            format!(r#"{{"text":"x","wake":{{"to":["{bot_id}"],"run":{{"command":[]}}}}}}"#),
            "wake: run.command must be a non-empty array of non-empty strings",
        ),
        (
            format!(
                r#"{{"text":"x","wake":{{"to":["{bot_id}"],"run":{{"command":["x"],"cwd":"../out"}}}}}}"#
            ),
            "wake: run.cwd must be an absolute path",
        ),
        (
            r#"{"text":"x","wake":5}"#.to_owned(),
            "wake: the clause must be a JSON object",
        ),
        (
            format!(
                r#"{{"text":"x","mentions":["Builder"],"wake":{{"to":["{bot_id}"],"in":60}}}}"#
            ),
            "a wake carries no mentions",
        ),
        // A wake is its own Record, and `reply_to` beside one is only a
        // replacement.
        (
            format!(
                r#"{{"text":"x","wake":{{"to":["{bot_id}"],"in":60}},"room_progress":"delivered"}}"#
            ),
            "a wake is its own Record",
        ),
        (
            format!(
                r#"{{"text":"x","wake":{{"to":["{bot_id}"],"in":60}},"ask":{{"options":["a","b"]}}}}"#
            ),
            "a wake is its own Record",
        ),
        (
            format!(
                r#"{{"text":"x","wake":{{"to":["{bot_id}"],"in":60}},"reply_to":{{"room":"{room_id}","seq":1}}}}"#
            ),
            "only a replacement",
        ),
        // A legal integer is not always a time.
        (
            format!(r#"{{"text":"x","wake":{{"to":["{bot_id}"],"in":9000000000000000000}}}}"#),
            "cannot be placed on the calendar",
        ),
        (
            format!(
                r#"{{"text":"x","wake":{{"to":["{bot_id}"],"at":"2030-01-01T00:00:00+00:00","every":9000000000000000}}}}"#
            ),
            "too long to recur",
        ),
        // The runtime's event types are its alone.
        (
            r#"{"text":"x","type":"wake_event","source_seq":1}"#.to_owned(),
            "written by Tearoom alone",
        ),
        (
            r#"{"text":"x","type":"child_progress"}"#.to_owned(),
            "written by Tearoom alone",
        ),
        // A cancel is explicit, addressed to nobody, and names an open wake.
        (
            r#"{"text":"x","cancel":false,"reply_to":{"room":"r","seq":1}}"#.to_owned(),
            "cancel must be true",
        ),
        (
            r#"{"text":"x","cancel":true}"#.to_owned(),
            "a cancel needs reply_to",
        ),
        (
            format!(r#"{{"text":"x","cancel":true,"reply_to":{{"room":"{room_id}","seq":999}}}}"#),
            "naming an open wake",
        ),
    ];
    for (payload, message) in refusals {
        let out = cmd(&home)
            .args(["send", "--room", &room_id, "--json", &payload])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{payload}: {stderr}");
        assert!(stderr.contains(message), "{payload}: {stderr}");
    }

    // `@self` is refused on an owner-written wake.
    let out = cmd(&home)
        .args([
            "send",
            "--room",
            &room_id,
            "--json",
            r#"{"text":"x","wake":{"to":["@self"],"in":60}}"#,
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("@self is refused"));

    // A plain reply to the wake Record is a comment on it: it closes nothing.
    let reply_ref = format!("{room_id}#1");
    let (ok, _) = run(
        &home,
        &[
            "send",
            "--room",
            &room_id,
            "--as",
            &bot_id,
            "--reply-to",
            &reply_ref,
            "--text",
            "why this command?",
        ],
    );
    assert!(ok);
    let (_, show) = run(&home, &["room", "show", "--room", &room_id]);
    assert_eq!(show["openWakes"].as_array().unwrap().len(), 1);

    // `--cancel` is explicit: it needs the reference, and it wakes nobody.
    let (ok, stderr) = refused(
        &home,
        &["send", "--room", &room_id, "--cancel", "--text", "stop"],
    );
    assert!(stderr.contains("--cancel needs --reply-to"), "{stderr}");
    assert!(!ok);
    let (ok, stderr) = refused(
        &home,
        &[
            "send",
            "--room",
            &room_id,
            "--reply-to",
            &reply_ref,
            "--cancel",
            "--to",
            "@Builder",
            "--text",
            "stop",
        ],
    );
    assert!(stderr.contains("a cancel wakes nobody"), "{stderr}");
    assert!(!ok);

    // The owner ends it by reference, and the Record says so.
    let (ok, record) = run(
        &home,
        &[
            "send",
            "--room",
            &room_id,
            "--reply-to",
            &reply_ref,
            "--cancel",
            "--text",
            "stop",
        ],
    );
    assert!(ok);
    assert_eq!(record["content"]["cancel"], true);
    assert_eq!(record["content"]["reply_to"]["seq"], 1);
    let (_, show) = run(&home, &["room", "show", "--room", &room_id]);
    assert_eq!(show["openWakes"], serde_json::json!([]));
    // What is already closed cannot be canceled again.
    let (_, stderr) = refused(
        &home,
        &[
            "send",
            "--room",
            &room_id,
            "--reply-to",
            &reply_ref,
            "--cancel",
            "--text",
            "stop",
        ],
    );
    assert!(stderr.contains("naming an open wake"), "{stderr}");
}

/// `room show` reports each open wake's runtime facts from the `wake_runs`
/// rows — the running command, the newest finished check — and its firing
/// count from the Records (docs/architecture/wakes.md).
#[test]
fn open_wakes_report_running_last_check_and_occurrences() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("ws");
    let (ok, _) = run(
        &home,
        &["bot", "create", "--name", "Builder", "--command", "pi"],
    );
    assert!(ok);
    let (ok, room) = run(
        &home,
        &["room", "create", "--title", "Ops", "--bot", "Builder"],
    );
    assert!(ok);
    let room_id = room["id"].as_str().unwrap().to_owned();

    // A wait and a recurring check, both stored the ordinary way.
    let wait = r#"{"text":"long build","wake":{"to":["@self"],"run":{"command":["make"]}}}"#;
    let routine = r#"{"text":"CI finished","wake":{"to":["@self"],"every":600}}"#;
    for payload in [wait, routine] {
        let out = cmd(&home)
            .args([
                "send", "--room", &room_id, "--as", "Builder", "--json", payload,
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success()
                || String::from_utf8_lossy(&out.stderr).contains("service did not start"),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // The scheduler's bookkeeping, inserted the way its launch and watch
    // would leave it: the wait's first run is out, the check's first run
    // finished 0 and its second run is out.
    let store = tearoom::store::Store::open(&home).unwrap();
    store.ensure_wake_runs().unwrap();
    let running = |seq: u64, occurrence: u64, name: &str| tearoom::collab::dispatch::WakeRunRow {
        room_id: room_id.clone(),
        wake_seq: seq,
        occurrence,
        name: name.into(),
        started_ms: 1_000,
        finished_ms: None,
        exit_code: None,
        signal: None,
        timed_out: false,
        settled: None,
        refusal: None,
    };
    assert!(store
        .insert_wake_run(&running(1, 1, "tr-wake-wait"))
        .unwrap());
    let mut finished = running(2, 1, "tr-wake-check");
    finished.finished_ms = Some(1_500);
    finished.exit_code = Some(0);
    assert!(store.insert_wake_run(&finished).unwrap());
    assert!(store
        .insert_wake_run(&running(2, 2, "tr-wake-check"))
        .unwrap());
    // One firing of the check has landed.
    store
        .append(
            &room_id,
            tearoom::core::AppendRequest {
                author: "tearoom",
                content: r#"{"type":"wake_event","source_seq":2,"mentions":[],"text":"CI finished","wake_event":{"ending":"fired","occurrence":1}}"#,
                idempotency_key: "wake:room:2:1",
                allow_runtime_author: true,
            },
        )
        .unwrap();

    let (_, show) = run(&home, &["room", "show", "--room", &room_id]);
    let wakes = show["openWakes"].as_array().unwrap();
    assert_eq!(wakes.len(), 2);
    assert_eq!(wakes[0]["seq"], 1);
    assert_eq!(wakes[0]["running"]["occurrence"], 1);
    assert_eq!(wakes[0]["running"]["name"], "tr-wake-wait");
    assert_eq!(wakes[0]["running"]["startedMs"], 1_000);
    assert_eq!(wakes[0]["lastCheck"], serde_json::Value::Null);
    assert_eq!(wakes[0]["occurrences"], 0);
    assert_eq!(wakes[1]["seq"], 2);
    assert_eq!(wakes[1]["running"]["occurrence"], 2);
    assert_eq!(wakes[1]["lastCheck"]["exitCode"], 0);
    assert!(wakes[1]["lastCheck"]["at"]
        .as_str()
        .unwrap()
        .contains("1970"));
    assert_eq!(wakes[1]["occurrences"], 1);
}

/// Ending a wake is an explicit act, open to the owner and to any Bot on the
/// Room's roster and to nobody else; and editing a wake means superseding it:
/// one `send --json` payload may carry the cancel of the old wake and the
/// `wake` clause that opens the new one (docs/architecture/wakes.md).
#[test]
fn a_roster_bot_cancels_explicitly_and_a_wake_is_replaced_in_one_record() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("ws");
    for name in ["Builder", "Peer", "Outsider"] {
        let (ok, _) = run(&home, &["bot", "create", "--name", name, "--command", "pi"]);
        assert!(ok);
    }
    let (ok, room) = run(
        &home,
        &["room", "create", "--title", "Ops", "--bot", "Builder,Peer"],
    );
    assert!(ok);
    let room_id = room["id"].as_str().unwrap().to_owned();
    let reply_ref = format!("{room_id}#1");

    let wake = r#"{"text":"CI finished","wake":{"to":["@self"],"in":3600}}"#;
    let out = cmd(&home)
        .args([
            "send", "--room", &room_id, "--as", "Builder", "--json", wake,
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success()
            || String::from_utf8_lossy(&out.stderr).contains("service did not start"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // A plain reply from a roster Bot that is not the author is a comment.
    let (ok, _) = run(
        &home,
        &[
            "send",
            "--room",
            &room_id,
            "--as",
            "Peer",
            "--reply-to",
            &reply_ref,
            "--text",
            "coordinator comment",
        ],
    );
    assert!(ok);
    let (_, show) = run(&home, &["room", "show", "--room", &room_id]);
    assert_eq!(show["openWakes"].as_array().unwrap().len(), 1);

    // A Bot off the roster may not end it, however explicit it is.
    let (ok, stderr) = refused(
        &home,
        &[
            "send",
            "--room",
            &room_id,
            "--as",
            "Outsider",
            "--reply-to",
            &reply_ref,
            "--cancel",
            "--text",
            "stop",
        ],
    );
    assert!(
        !ok && stderr.contains("only the owner or a Bot on the Room roster"),
        "{stderr}"
    );

    // A roster Bot that is not the author cancels it explicitly.
    let (ok, _) = run(
        &home,
        &[
            "send",
            "--room",
            &room_id,
            "--as",
            "Peer",
            "--reply-to",
            &reply_ref,
            "--cancel",
            "--text",
            "coordinator cancel",
        ],
    );
    assert!(ok);
    let (_, show) = run(&home, &["room", "show", "--room", &room_id]);
    assert_eq!(show["openWakes"], serde_json::json!([]));

    // Superseding: one payload cancels the referenced wake and opens the new.
    let next_wake = r#"{"text":"wait for review","wake":{"to":["@self"],"in":600}}"#;
    let out = cmd(&home)
        .args([
            "send", "--room", &room_id, "--as", "Builder", "--json", next_wake,
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success()
            || String::from_utf8_lossy(&out.stderr).contains("service did not start"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let supersede = format!(
        r#"{{"text":"switching to a schedule","reply_to":{{"room":"{room_id}","seq":4}},"cancel":true,"wake":{{"to":["@self"],"every":600}}}}"#
    );
    let out = cmd(&home)
        .args([
            "send", "--room", &room_id, "--as", "Builder", "--json", &supersede,
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success()
            || String::from_utf8_lossy(&out.stderr).contains("service did not start"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let (_, record) = run(&home, &["read", "--room", &room_id, "--tail", "1"]);
    assert_eq!(record["content"]["reply_to"]["seq"], 4);
    assert_eq!(record["content"]["cancel"], true);
    assert_eq!(record["content"]["wake"]["every"], 600);
    let (_, show) = run(&home, &["room", "show", "--room", &room_id]);
    let wakes = show["openWakes"].as_array().unwrap();
    assert_eq!(wakes.len(), 1);
    assert_eq!(wakes[0]["seq"], 5);
    assert_eq!(wakes[0]["schedule"]["kind"], "every");
    assert_eq!(wakes[0]["dormant"], false);
}

/// An expired routine leaves the CLI's "currently open" view: `room show`
/// stops listing it and the wake cap stops counting it, while its Record
/// stays on the stream and the scheduler stays the one that closes it
/// (docs/architecture/wakes.md).
#[test]
fn an_expired_routine_leaves_openwakes_and_the_cap() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("ws");
    let (ok, _) = run(
        &home,
        &["bot", "create", "--name", "Builder", "--command", "pi"],
    );
    assert!(ok);
    let (ok, room) = run(
        &home,
        &["room", "create", "--title", "Ops", "--bot", "Builder"],
    );
    assert!(ok);
    let room_id = room["id"].as_str().unwrap().to_owned();

    // An anchored routine whose `until` already passed: valid when written
    // (until is after the anchor) and expired the moment it lands. The
    // sixteen are written through the Store — the cap reads the projection
    // over the Records, whoever wrote them.
    let (ok, bot) = run(&home, &["bot", "list"]);
    assert!(ok);
    let bot_id = bot["id"].as_str().unwrap().to_owned();
    let until = (chrono::Utc::now() - chrono::Duration::seconds(5)).to_rfc3339();
    let expired = serde_json::json!({
        "text": "CI finished",
        "wake": {"to": [bot_id], "at": "2020-01-01T00:00:00+00:00", "every": 600, "until": until},
    })
    .to_string();
    let store = tearoom::store::Store::open(&home).unwrap();
    for _ in 0..16 {
        store
            .append(
                &room_id,
                tearoom::core::AppendRequest {
                    author: &bot_id,
                    content: &expired,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
    }
    let (_, show) = run(&home, &["room", "show", "--room", &room_id]);
    assert_eq!(
        show["openWakes"],
        serde_json::json!([]),
        "an expired routine is not listed as open"
    );
    // The cap ignores the expired sixteen: a live wake is still accepted.
    let out = cmd(&home)
        .args([
            "send",
            "--room",
            &room_id,
            "--as",
            "Builder",
            "--json",
            r#"{"text":"deploy gate","wake":{"to":["@self"],"in":3600}}"#,
        ])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(
        out.status.success() || stderr.contains("service did not start"),
        "the cap must not count expired wakes: {stderr}"
    );
    let (_, show) = run(&home, &["room", "show", "--room", &room_id]);
    let wakes = show["openWakes"].as_array().unwrap();
    assert_eq!(wakes.len(), 1);
    assert_eq!(wakes[0]["text"], "deploy gate");

    // The expired sixteen are still open Records, and the scheduler alone
    // closes them: canceling one by reference is accepted, not refused as a
    // target that is no longer open.
    let cancel = serde_json::json!({
        "text": "stop",
        "reply_to": {"room": room_id, "seq": 1},
        "cancel": true,
    })
    .to_string();
    let out = cmd(&home)
        .args(["send", "--room", &room_id, "--json", &cancel])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "an expired wake the scheduler has not closed is a cancel target: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    // The live wake is untouched by it.
    let (_, show) = run(&home, &["room", "show", "--room", &room_id]);
    let wakes = show["openWakes"].as_array().unwrap();
    assert_eq!(wakes.len(), 1);
    assert_eq!(wakes[0]["text"], "deploy gate");
}

/// One `send` cannot both end a wake and record a task stage: `--cancel`
/// with `--progress` is refused instead of silently dropping `--progress`.
#[test]
fn cancel_refuses_progress() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("ws");
    let (ok, _) = run(
        &home,
        &["bot", "create", "--name", "Builder", "--command", "pi"],
    );
    assert!(ok);
    let (ok, room) = run(
        &home,
        &["room", "create", "--title", "Ops", "--bot", "Builder"],
    );
    assert!(ok);
    let room_id = room["id"].as_str().unwrap().to_owned();
    let (ok, stderr) = refused(
        &home,
        &[
            "send",
            "--room",
            &room_id,
            "--reply-to",
            &format!("{room_id}#1"),
            "--cancel",
            "--progress",
            "delivered",
            "--text",
            "stop",
        ],
    );
    assert!(!ok, "{stderr}");
    assert!(
        stderr.contains("--cancel cannot be combined with --progress"),
        "{stderr}"
    );
}

/// `room update --remove-bot` refuses a Bot the Room does not carry — a
/// mistake, not a silent no-op — while a real removal still succeeds.
#[test]
fn removing_a_bot_that_is_not_on_the_roster_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("ws");
    for name in ["Builder", "Peer", "Outsider"] {
        let (ok, _) = run(&home, &["bot", "create", "--name", name, "--command", "pi"]);
        assert!(ok);
    }
    let (ok, room) = run(
        &home,
        &["room", "create", "--title", "Ops", "--bot", "Builder,Peer"],
    );
    assert!(ok);
    let room_id = room["id"].as_str().unwrap().to_owned();

    let (ok, stderr) = refused(
        &home,
        &[
            "room",
            "update",
            "--room",
            &room_id,
            "--remove-bot",
            "Outsider",
        ],
    );
    assert!(!ok);
    assert!(
        stderr.contains("bot \"Outsider\" is not on the Room roster"),
        "{stderr}"
    );
    // A name that resolves to no Bot keeps its own refusal.
    let (ok, stderr) = refused(
        &home,
        &[
            "room",
            "update",
            "--room",
            &room_id,
            "--remove-bot",
            "Ghost",
        ],
    );
    assert!(!ok && stderr.contains("unknown bot"), "{stderr}");
    // A Bot that is on the roster still leaves cleanly.
    let (ok, updated) = run(
        &home,
        &["room", "update", "--room", &room_id, "--remove-bot", "Peer"],
    );
    assert!(ok, "{updated:?}");
    assert_eq!(updated["roster"].as_array().unwrap().len(), 1);
}

/// A roster change that gives a dormant wake its recipient back is reported
/// by activating the service — the same call a wake write uses — so the
/// wake resumes scheduling on its original anchor. This environment has no
/// `hc` core, so the activation fails after the roster change lands; that
/// failure is the report.
#[test]
fn a_roster_change_that_revives_a_dormant_wake_activates_the_service() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("ws");
    for name in ["Builder", "Peer"] {
        let (ok, _) = run(&home, &["bot", "create", "--name", name, "--command", "pi"]);
        assert!(ok);
    }
    let (ok, room) = run(
        &home,
        &["room", "create", "--title", "Ops", "--bot", "Builder,Peer"],
    );
    assert!(ok);
    let room_id = room["id"].as_str().unwrap().to_owned();
    let wake = r#"{"text":"CI finished","wake":{"to":["@self"],"every":600}}"#;
    let out = cmd(&home)
        .args([
            "send", "--room", &room_id, "--as", "Builder", "--json", wake,
        ])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(
        out.status.success() || stderr.contains("service did not start"),
        "{stderr}"
    );

    // Builder leaves: the wake goes dormant, and removing a Bot closes it
    // not, nor reports anything.
    let (ok, _) = run(
        &home,
        &[
            "room",
            "update",
            "--room",
            &room_id,
            "--remove-bot",
            "Builder",
        ],
    );
    assert!(ok);
    // Builder returns: the dormant wake can fire again, so the service is
    // activated and fails to start here — which is how the report reads.
    let out = cmd(&home)
        .args(["room", "update", "--room", &room_id, "--add-bot", "Builder"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(
        !out.status.success() && stderr.contains("service did not start"),
        "the regained recipient should report by activating the service: {stderr}"
    );
    // The roster change itself landed.
    let (_, show) = run(&home, &["room", "show", "--room", &room_id]);
    assert_eq!(show["roster"].as_array().unwrap().len(), 2);
    // A change that regains nobody reports nothing.
    let (ok, _) = run(
        &home,
        &["room", "update", "--room", &room_id, "--title", "Ops II"],
    );
    assert!(ok);
}
