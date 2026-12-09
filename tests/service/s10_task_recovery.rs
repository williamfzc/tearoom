//! S10 recovers a waiting Task and its Worker batch across Bot replacement.

use super::*;

#[test]
#[ignore = "starts an isolated service and hc"]
fn a_fresh_bot_recovers_a_waiting_task_and_finishes_once() {
    let mut sb = ServiceSandbox::new();
    sb.idle_secs = Some("2".into());
    let (project, bot) = sb.project("task-recovery");
    let files = sb.files_dir(&project);

    sb.send_to(&project, "@lead", "Create the Task and start the batch");
    sb.wait_for("waiting Task and referenced Worker batch", || {
        files.join("batch-ready").exists()
            && jsonl(&sb.success(&["task", "list", "--project", &project]))
                .first()
                .is_some_and(|task| task["status"] == "waiting")
            && sb
                .workers(&id(&jsonl(&sb.success(&[
                    "task",
                    "list",
                    "--project",
                    &project,
                ]))[0]))
                .len()
                == 2
            && sb.inbox(&project, &bot, false).is_empty()
    });
    let batch: Value =
        serde_json::from_str(&fs::read_to_string(files.join("batch-ready")).unwrap()).unwrap();
    assert_eq!(batch["actor"], bot);
    assert_eq!(batch["workers"].as_array().unwrap().len(), 2);
    let task = batch["task"].as_str().unwrap().to_owned();
    let initial_pid = batch["pid"].as_u64().unwrap();
    let task_files = sb.home.join("tasks").join(&task).join("files");

    fs::write(task_files.join("release-first"), "").unwrap();
    sb.wait_for("early Worker progress while the Task stays waiting", || {
        files.join("early-result").exists()
            && json(&sb.success(&["task", "show", "--task", &task]))["status"] == "waiting"
    });
    let early_pid = fs::read_to_string(files.join("early-result"))
        .unwrap()
        .parse::<u64>()
        .unwrap();
    assert_eq!(early_pid, initial_pid);
    assert_eq!(sb.workers(&task).len(), 2);
    assert!(sb
        .workers(&task)
        .iter()
        .any(|worker| worker["state"] == "done"));
    assert!(sb
        .workers(&task)
        .iter()
        .any(|worker| worker["state"] == "running"));

    sb.wait_for(
        "the original Bot released while the Task is waiting",
        || !sb.bot_live(&project, &bot),
    );
    sb.send_to(
        &project,
        "@lead",
        "Revised constraint: include the checksum in the final delivery",
    );
    sb.wait_for("fresh Bot observed the newer owner constraint", || {
        files.join("constraint-seen").exists() && sb.inbox(&project, &bot, false).is_empty()
    });
    let constraint_pid = fs::read_to_string(files.join("constraint-seen"))
        .unwrap()
        .parse::<u64>()
        .unwrap();
    assert_ne!(constraint_pid, initial_pid);
    assert_eq!(
        json(&sb.success(&["task", "show", "--task", &task]))["status"],
        "waiting"
    );
    assert!(!files.join("integrated").exists());
    sb.wait_for(
        "the replacement Bot released before the final result",
        || !sb.bot_live(&project, &bot),
    );

    fs::write(task_files.join("release-last"), "").unwrap();
    sb.wait_for("one final integration and delivery", || {
        files.join("integrated").exists()
    });
    let integrated_pid = fs::read_to_string(files.join("integrated"))
        .unwrap()
        .parse::<u64>()
        .unwrap();
    assert_ne!(integrated_pid, initial_pid);
    assert_eq!(
        json(&sb.success(&["task", "show", "--task", &task]))["status"],
        "delivered"
    );
    assert_eq!(sb.workers(&task).len(), 2);
    assert!(sb
        .workers(&task)
        .iter()
        .all(|worker| worker["state"] == "done"));

    let project_records = jsonl(&sb.success(&["project", "read", "--project", &project]));
    assert_eq!(
        project_records
            .iter()
            .filter(|record| text(record) == "Batch complete: checksum included")
            .count(),
        1,
        "the final delivery must be written once: {project_records:?}"
    );
    assert!(project_records
        .iter()
        .all(|record| !text(record).starts_with("## Plan")));
    assert!(project_records.iter().any(|record| {
        text(record) == "Revised constraint: include the checksum in the final delivery"
    }));

    let task_records = jsonl(&sb.success(&["task", "read", "--task", &task]));
    assert!(task_records.iter().any(|record| {
        record["content"]["type"] == "task_status"
            && record["content"]["to"] == "waiting"
            && record["content"]["text"]
                .as_str()
                .is_some_and(|text| text.contains("Waiting for Workers"))
    }));
    assert_eq!(
        task_records
            .iter()
            .filter(|record| {
                record["content"]["type"] == "task_status" && record["content"]["to"] == "delivered"
            })
            .count(),
        1
    );
    assert!(task_records
        .iter()
        .any(|record| text(record).contains("First Worker result")));
    assert!(task_records.iter().any(|record| {
        record["content"]["text"]
            .as_str()
            .is_some_and(|text| text.contains("include the checksum in the final delivery"))
    }));
    assert!(task_records
        .iter()
        .all(|record| !text(record).starts_with("## Plan")));
    // The mock writes the integrated marker before it acks the inbox batch, so
    // the marker gate above can win the race; wait for the ack to land.
    sb.wait_for("every final inbox row is acked", || {
        let inbox = sb.inbox(&project, &bot, true);
        !inbox.is_empty() && inbox.iter().all(|item| !item["acked_at"].is_null())
    });
    let inbox = sb.inbox(&project, &bot, true);
    assert!(
        inbox.iter().all(|item| !item["acked_at"].is_null()),
        "{inbox:?}"
    );
}

fn text(record: &Value) -> &str {
    record["content"]
        .as_str()
        .or_else(|| record["content"]["text"].as_str())
        .unwrap_or("")
}
