//! S9 through the CLI, SQLite, Wake scheduler, and one real hc session.

use super::*;

#[test]
#[ignore = "starts an isolated service and hc"]
fn a_linked_wake_resumes_the_task_and_reopens_a_fresh_bot_session() {
    let mut sb = ServiceSandbox::new();
    sb.idle_secs = Some("2".into());
    let (project, bot) = sb.project("ack");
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
    let current = get_task();
    assert_eq!(current["status"], "in_progress");
    assert!(current["waiting_wake_seq"].is_null());
    let wakes = jsonl(&sb.success(&["project", "read", "--project", &project]));
    assert!(wakes.iter().any(|r| r["content"]["type"] == "wake_event"));
}
