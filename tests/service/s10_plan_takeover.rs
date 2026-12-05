//! S10 keeps the plan and results in durable records across Bot replacement.

use super::*;

#[test]
#[ignore = "starts an isolated service and hc"]
fn a_fresh_bot_takes_over_the_plan_and_finishes_once() {
    let mut sb = ServiceSandbox::new();
    sb.idle_secs = Some("2".into());
    let (project, bot) = sb.project("plan");
    let files = sb.home.join("projects").join(&project).join("files");
    sb.success(&[
        "project",
        "send",
        "--project",
        &project,
        "--text",
        "Create the plan and shards",
    ]);
    sb.wait_for("initial plan and both Worker callbacks", || {
        files.join("planned").exists() && sb.inbox(&project, &bot, true).len() == 3
    });
    sb.wait_for("original Bot released", || !sb.bot_live(&project, &bot));

    sb.success(&[
        "project",
        "send",
        "--project",
        &project,
        "--text",
        "Revised constraint",
    ]);
    sb.wait_for("fresh Bot takes over", || files.join("taken-over").exists());
    assert_ne!(
        fs::read_to_string(files.join("planned")).unwrap(),
        fs::read_to_string(files.join("taken-over")).unwrap()
    );
    let tasks = jsonl(&sb.success(&["task", "list", "--project", &project]));
    assert_eq!(tasks.len(), 2, "{tasks:?}");
    for task in &tasks {
        assert_eq!(task["status"], "delivered");
        assert_eq!(sb.workers(&id(task)).len(), 1);
    }
    let records = jsonl(&sb.success(&["project", "read", "--project", &project]));
    assert_eq!(
        records
            .iter()
            .filter(|r| {
                r["content"] == "Batch complete" || r["content"]["text"] == "Batch complete"
            })
            .count(),
        1
    );
}
