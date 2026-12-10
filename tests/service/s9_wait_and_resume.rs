//! S9 through the CLI, SQLite, Wake scheduler, and one real hc session.

use super::*;

#[test]
#[ignore = "starts an isolated service and hc"]
fn a_linked_wake_resumes_the_task_and_reopens_a_fresh_bot_session() {
    let mut sb = ServiceSandbox::new();
    sb.idle_secs = Some("2".into());
    let bot = sb.bot("lead", "ack");
    let peer = sb.bot("peer", "ack");
    let project = sb.project_with("Build", &[&bot, &peer]);
    let task = sb.task(&project, "Wait for command");
    sb.success(&[
        "task",
        "status",
        "--task",
        &task,
        "--set",
        "in_progress",
        "--text",
        "Started",
    ]);
    sb.success(&[
        "project",
        "send",
        "--project",
        &project,
        "--text",
        "Set up the wait",
        "--to",
        "@lead",
    ]);
    sb.wait_for("Bot acknowledges first message", || {
        sb.bot_live(&project, &bot) && sb.inbox(&project, &bot, false).is_empty()
    });
    let wake = serde_json::json!({"text":"wait for command","wake":{
        "to":["@lead"], "task":task, "run":{"command":["/bin/sh","-c","sleep 7; echo finished"]}
    }})
    .to_string();
    let record = json(&sb.success(&["project", "send", "--project", &project, "--json", &wake]));
    let get_task = || json(&sb.success(&["task", "show", "--task", &task]));
    assert_eq!(get_task()["status"], "waiting");
    assert_eq!(get_task()["waiting_wake_seq"], record["seq"]);
    sb.wait_for("idle Bot releases before the command finishes", || {
        !sb.bot_live(&project, &bot)
    });
    sb.wait_for("wake firing and fresh Bot acknowledgment", || {
        let inbox = sb.inbox(&project, &bot, true);
        inbox.len() == 2 && inbox[1]["kind"] == "wake" && !inbox[1]["acked_at"].is_null()
    });
    let firing = &sb.inbox(&project, &bot, true)[1];
    assert_eq!(
        firing["source_key"],
        format!("wake:{project}:{}:1", record["seq"])
    );
    assert!(sb.inbox(&project, &peer, true).is_empty());
    assert!(!sb.bot_live(&project, &peer));
    let current = get_task();
    assert_eq!(current["status"], "in_progress");
    assert!(current["waiting_wake_seq"].is_null());
    let wakes = jsonl(&sb.success(&["project", "read", "--project", &project]));
    assert!(wakes.iter().any(|r| r["content"]["type"] == "wake_event"));
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn closing_a_waiting_task_cancels_its_linked_wake_before_delivery() {
    let sb = ServiceSandbox::new();
    let bot = sb.bot("lead", "ack");
    let project = sb.project_with("Cancel wait", &[&bot]);
    let task = sb.task(&project, "Cancel linked wait");
    sb.success(&[
        "task",
        "status",
        "--task",
        &task,
        "--set",
        "in_progress",
        "--text",
        "Started",
    ]);
    sb.success(&[
        "wake",
        "create",
        "--project",
        &project,
        "--task",
        &task,
        "--in",
        "2",
        "--text",
        "Should stay canceled",
        "--to",
        "@lead",
    ]);
    assert_eq!(
        jsonl(&sb.success(&["wake", "list", "--project", &project])).len(),
        1
    );
    sb.success(&[
        "task",
        "status",
        "--task",
        &task,
        "--set",
        "canceled",
        "--text",
        "No longer needed",
    ]);
    assert!(
        jsonl(&sb.success(&["wake", "list", "--project", &project])).is_empty(),
        "closing the Task must close its linked Wake immediately"
    );
    sb.hold_absent("canceled linked Wake must not fire or wake @lead", || {
        !sb.inbox(&project, &bot, true).is_empty()
            || jsonl(&sb.success(&["project", "read", "--project", &project]))
                .iter()
                .any(|r| r["content"]["type"] == "wake_event")
    });
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn a_bot_schedule_on_direct_project_fires_and_wakes_the_bot() {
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
        "ack",
        "--arg",
        BIN,
    ]));
    let bot = id(&bot_row);
    let direct = bot_row["directProjectId"].as_str().unwrap().to_owned();
    let wake = json(&sb.success(&[
        "wake",
        "create",
        "--project",
        &direct,
        "--in",
        "2",
        "--text",
        "Direct schedule reminder",
        "--to",
        "@lead",
    ]));

    sb.wait_for("direct Bot Schedule fired and acknowledged", || {
        let inbox = sb.inbox(&direct, &bot, true);
        inbox.len() == 1 && inbox[0]["kind"] == "wake" && !inbox[0]["acked_at"].is_null()
    });
    let firing = &sb.inbox(&direct, &bot, true)[0];
    assert_eq!(
        firing["source_key"],
        format!("wake:{direct}:{}:1", wake["seq"])
    );
    let records = jsonl(&sb.success(&["project", "read", "--project", &direct]));
    assert!(records.iter().any(|r| {
        r["content"]["type"] == "wake_event" && r["content"]["source_seq"] == wake["seq"]
    }));
}
