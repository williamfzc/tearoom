//! Process-level journey proving Model B (Unified Bot Hot-Session Inbox):
//! (a) Direct Chat, Task #1 handoff, and Task #2 handoff all drain through the
//!     Bot's single warm Direct Project `hc` terminal (same PID across turns);
//! (b) Zero `tr-t-*` Task side-thread terminals are ever launched;
//! (c) Closing Task #1 and deleting Task #2 keep the Bot's warm Direct Chat
//!     terminal live without disruption.

use super::*;

#[test]
#[ignore = "starts an isolated service and hc"]
fn task_handoffs_and_direct_chat_share_one_warm_session_without_tr_t_panels() {
    let sb = ServiceSandbox::new();
    let bot_row = json(&sb.success(&[
        "bot",
        "create",
        "--name",
        "lead",
        "--command",
        "/usr/bin/python3",
        "--arg",
        AGENT,
        "--arg",
        "mark",
        "--arg",
        BIN,
    ]));
    let bot = id(&bot_row);
    let direct = bot_row["directProjectId"].as_str().unwrap().to_owned();
    let project = id(&json(
        &sb.success(&["project", "create", "--title", "Board"]),
    ));
    let task1 = id(&json(&sb.success(&[
        "task",
        "create",
        "--project",
        &project,
        "--title",
        "Task One",
        "--assign",
        &bot,
        "--handoff",
    ])));
    let task2 = id(&json(&sb.success(&[
        "task",
        "create",
        "--project",
        &project,
        "--title",
        "Task Two",
        "--assign",
        &bot,
        "--handoff",
    ])));

    let direct_panel = tearoom::collab::panel_name(&sb.home, &direct, &bot).unwrap();
    let direct_files = sb.files_dir(&direct);
    let direct_marker = direct_files.join(format!("ran-{bot}"));

    // Both Task handoffs drain through the single Direct Project warm session.
    sb.wait_for("Direct session drained both Task handoffs", || {
        sb.bot_live(&direct, &bot)
            && sb.inbox(&direct, &bot, false).is_empty()
            && direct_marker.exists()
    });
    let m_first: Value =
        serde_json::from_str(&fs::read_to_string(&direct_marker).unwrap()).unwrap();
    let direct_pid = m_first["pid"].as_u64().unwrap();
    let bot_home = fs::canonicalize(sb.home.join("bots").join(&bot)).unwrap();
    assert_eq!(m_first["cwd"], bot_home.display().to_string());
    assert!(!sb.task_bot_live(&task1, &bot));
    assert!(!sb.task_bot_live(&task2, &bot));
    assert!(sb
        .terminals()
        .iter()
        .all(|t| !t["name"].as_str().unwrap_or("").starts_with("tr-t-")));

    // Wait for Direct Chat to settle idle, then send a Direct Chat message and a Task comment.
    sb.wait_for("Direct Chat went idle", || {
        sb.terminals().iter().any(|t| {
            t["name"] == direct_panel.as_str()
                && t["state"] == "live"
                && tearoom::collab::terminal_report(t).state == Some("idle")
        })
    });
    let batches_before = fs::read_to_string(direct_files.join("batches"))
        .map(|b| b.lines().count())
        .unwrap_or(0);
    sb.send_to(&direct, "@lead", "Hello in Direct Chat");
    sb.success(&[
        "task",
        "note",
        "--task",
        &task1,
        "--text",
        "Follow up on Task One",
    ]);
    sb.wait_for(
        "Direct Chat handled subsequent turns in same process",
        || {
            fs::read_to_string(direct_files.join("batches"))
                .map(|b| b.lines().count() > batches_before)
                .unwrap_or(false)
                && sb.inbox(&direct, &bot, false).is_empty()
        },
    );
    let m_second: Value =
        serde_json::from_str(&fs::read_to_string(&direct_marker).unwrap()).unwrap();
    assert_eq!(m_second["pid"].as_u64(), Some(direct_pid));
    assert_eq!(sb.inbox(&direct, &bot, true).len(), 4);
    assert!(sb.task_inbox(&task1, &bot, true).is_empty());
    assert!(sb.task_inbox(&task2, &bot, true).is_empty());

    // Closing Task #1 and deleting Task #2 leave the Bot's warm Direct Chat terminal live.
    sb.success(&[
        "task",
        "status",
        "--task",
        &task1,
        "--set",
        "delivered",
        "--text",
        "Shipped Task One",
    ]);
    sb.success(&["task", "delete", "--task", &task2, "--confirm"]);
    sb.hold_absent("Direct Chat stopped when Tasks closed/deleted", || {
        !sb.bot_live(&direct, &bot)
    });
}
