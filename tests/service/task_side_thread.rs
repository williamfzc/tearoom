//! Process-level journey proving Step 2 Task Side-Thread Context Isolation:
//! (a) Direct Chat stays one continuous session across turns;
//! (b) Task #1 and Task #2 for the same Bot spawn two distinct hc terminals
//!     in `bots/<id>/` with isolated contexts and never pollute Direct Chat;
//! (c) Closing Task #1 immediately tears down Task #1's terminal while Task #2
//!     and Direct Chat stay live;
//! (d) Deleting open Task #2 while its terminal is live reclaims the orphan
//!     terminal on the next tick while Direct Chat stays live.

use super::*;

#[test]
#[ignore = "starts an isolated service and hc"]
fn task_side_threads_isolate_two_tasks_and_direct_chat_and_teardown_on_close() {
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
    let task1_panel = tearoom::collab::task_panel_name(&sb.home, &task1, &bot).unwrap();
    let task2_panel = tearoom::collab::task_panel_name(&sb.home, &task2, &bot).unwrap();
    assert_ne!(direct_panel, task1_panel);
    assert_ne!(direct_panel, task2_panel);
    assert_ne!(task1_panel, task2_panel);

    // (a) Direct Chat runs continuously across two turns in one process.
    let direct_files = sb.files_dir(&direct);
    let direct_marker = direct_files.join(format!("ran-{bot}"));
    sb.send_to(&direct, "@lead", "Hello in Direct Chat");
    sb.wait_for("Direct Chat session handled first turn", || {
        sb.bot_live(&direct, &bot)
            && sb.inbox(&direct, &bot, false).is_empty()
            && direct_marker.exists()
    });
    let m_direct_1: Value =
        serde_json::from_str(&fs::read_to_string(&direct_marker).unwrap()).unwrap();
    let direct_pid = m_direct_1["pid"].as_u64().unwrap();
    sb.wait_for("Direct Chat went idle", || {
        sb.terminals().iter().any(|t| {
            t["name"] == direct_panel.as_str()
                && t["state"] == "live"
                && tearoom::collab::terminal_report(t).state == Some("idle")
        })
    });
    sb.send_to(&direct, "@lead", "Second turn in Direct Chat");
    sb.wait_for("Direct Chat handled second turn in same process", || {
        fs::read_to_string(direct_files.join("batches"))
            .map(|b| b.lines().count() == 2)
            .unwrap_or(false)
            && sb.inbox(&direct, &bot, false).is_empty()
    });
    let m_direct_2: Value =
        serde_json::from_str(&fs::read_to_string(&direct_marker).unwrap()).unwrap();
    assert_eq!(m_direct_2["pid"].as_u64(), Some(direct_pid));

    // (b) Task #1 and Task #2 spawn two distinct hc terminals in bots/<id>/ without touching Direct Chat.
    let t1_files = sb.task_files_dir(&task1);
    let t2_files = sb.task_files_dir(&task2);
    let t1_marker = t1_files.join(format!("ran-{bot}"));
    let t2_marker = t2_files.join(format!("ran-{bot}"));
    sb.wait_for(
        "Task #1 and Task #2 side-threads drained their handoffs",
        || {
            sb.task_bot_live(&task1, &bot)
                && sb.task_bot_live(&task2, &bot)
                && sb.task_inbox(&task1, &bot, false).is_empty()
                && sb.task_inbox(&task2, &bot, false).is_empty()
                && t1_marker.exists()
                && t2_marker.exists()
        },
    );
    let m_t1: Value = serde_json::from_str(&fs::read_to_string(&t1_marker).unwrap()).unwrap();
    let m_t2: Value = serde_json::from_str(&fs::read_to_string(&t2_marker).unwrap()).unwrap();
    let t1_pid = m_t1["pid"].as_u64().unwrap();
    let t2_pid = m_t2["pid"].as_u64().unwrap();
    assert_ne!(t1_pid, direct_pid, "Task #1 must not share Direct Chat PID");
    assert_ne!(t2_pid, direct_pid, "Task #2 must not share Direct Chat PID");
    assert_ne!(
        t1_pid, t2_pid,
        "Task #1 and Task #2 must be distinct processes"
    );
    assert_eq!(m_t1["task"], task1);
    assert_eq!(m_t2["task"], task2);
    let bot_home = fs::canonicalize(sb.home.join("bots").join(&bot)).unwrap();
    assert_eq!(m_t1["cwd"], bot_home.display().to_string());
    assert_eq!(m_t2["cwd"], bot_home.display().to_string());
    // Direct Chat only ever received its two Direct messages.
    assert_eq!(sb.inbox(&direct, &bot, true).len(), 2);

    // (c) Closing Task #1 stops Task #1's terminal while Task #2 and Direct Chat stay live.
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
    sb.wait_for("Task #1 terminal torn down on close", || {
        !sb.task_bot_live(&task1, &bot)
    });
    sb.hold_absent("Task #2 or Direct Chat stopped when Task #1 closed", || {
        !sb.task_bot_live(&task2, &bot) || !sb.bot_live(&direct, &bot)
    });

    // (d) Deleting open Task #2 reclaims its orphan terminal while Direct Chat stays live.
    sb.success(&["task", "delete", "--task", &task2, "--confirm"]);
    sb.wait_for("Task #2 orphan terminal torn down on delete", || {
        !sb.task_bot_live(&task2, &bot)
    });
    sb.hold_absent("Direct Chat stopped when Task #2 was deleted", || {
        !sb.bot_live(&direct, &bot)
    });
}
