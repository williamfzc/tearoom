//! Exercise one-shot Worker behavior through the binary and embedded hc.

use super::*;

fn spawn(sb: &ServiceSandbox, task: &str, project: &str, bot: &str, mode: &str) -> Value {
    let out = sb
        .command()
        .env("TEAROOM_ACTOR", bot)
        .env("TEAROOM_PROJECT", project)
        .args([
            "worker",
            "spawn",
            "--task",
            task,
            "--command",
            "/usr/bin/python3",
            "--arg",
            AGENT,
            "--arg",
            mode,
            "--arg",
            BIN,
            "--prompt",
            "run the bounded task",
            "--idempotency-key",
            mode,
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    json(&out)
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn task_handoff_wakes_the_assigned_bot_and_its_worker_returns_to_it() {
    let sb = ServiceSandbox::new();
    let bot = sb.bot("lead", "ack");
    let project = sb.project_with("Build", &[&bot]);
    let direct = json(&sb.success(&["bot", "show", "--bot", &bot]))["directProjectId"]
        .as_str()
        .unwrap()
        .to_owned();
    let task = sb.task(&project, "Assigned work");

    sb.success(&[
        "task",
        "update",
        "--task",
        &task,
        "--assign",
        &bot,
        "--handoff",
    ]);

    sb.wait_for("assigned Bot handled the Task handoff", || {
        let items = sb.inbox(&direct, &bot, true);
        items.len() == 1 && !items[0]["acked_at"].is_null()
    });
    let items = sb.inbox(&direct, &bot, true);
    assert_eq!(items[0]["source_key"], format!("task_assignment:{task}:2"));
    assert_eq!(items[0]["ref_id"], format!("task:{task}:2"));
    assert!(sb.task_inbox(&task, &bot, true).is_empty());

    let event = jsonl(&sb.success(&["task", "read", "--task", &task]))
        .into_iter()
        .find(|record| record["content"]["type"] == "task_updated")
        .unwrap();
    assert_eq!(event["content"]["woke"], serde_json::json!([bot]));

    let out = sb
        .command()
        .env("TEAROOM_ACTOR", &bot)
        .env("TEAROOM_TASK", &task)
        .env("TEAROOM_PROJECT", &project)
        .args([
            "worker",
            "spawn",
            "--task",
            &task,
            "--command",
            "/usr/bin/python3",
            "--arg",
            AGENT,
            "--arg",
            "worker-exit",
            "--arg",
            BIN,
            "--prompt",
            "run the bounded task",
            "--idempotency-key",
            "worker-exit",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let worker = json(&out);
    sb.wait_for("the Bot acknowledged its Worker result", || {
        sb.workers(&task)[0]["state"] == "done"
            && sb.inbox(&direct, &bot, true).iter().any(|item| {
                item["source_key"] == format!("worker:{}", id(&worker))
                    && !item["acked_at"].is_null()
            })
    });
    assert!(sb.task_inbox(&task, &bot, true).is_empty());
    assert!(sb.inbox(&project, &bot, true).is_empty());
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn worker_does_not_settle_when_blocked_turn_returns_to_idle() {
    let sb = ServiceSandbox::new();
    let bot = sb.bot("lead", "ack");
    let peer = sb.bot("peer", "ack");
    let project = sb.project_with("Build", &[&bot, &peer]);
    let task = sb.task(&project, "Worker blocked before finishing");
    let worker = spawn(&sb, &task, &project, &bot, "worker-block");
    let files = sb.home.join("tasks").join(&task).join("files");

    sb.wait_for("worker returned to idle after being blocked", || {
        files.join("started").exists()
            && sb.terminals().iter().any(|terminal| {
                terminal["name"] == worker["panel"]
                    && tearoom::collab::terminal_report(terminal).state == Some("idle")
            })
    });
    assert_eq!(sb.workers(&task)[0]["state"], "running");
    assert!(sb.inbox(&project, &bot, true).is_empty());

    fs::write(files.join("unblock"), "").unwrap();
    sb.wait_for("worker result and callback", || {
        sb.workers(&task)[0]["state"] == "done" && !sb.inbox(&project, &bot, true).is_empty()
    });
    let settled = &sb.workers(&task)[0];
    assert!(settled["result_seq"].is_u64(), "{settled}");
    sb.wait_for("the calling Bot acknowledged the Worker callback", || {
        sb.inbox(&project, &bot, false).is_empty()
    });
    let inbox = sb.inbox(&project, &bot, true);
    assert_eq!(inbox.len(), 1, "{inbox:?}");
    assert_eq!(inbox[0]["kind"], "worker_done", "{inbox:?}");
    assert!(!inbox[0]["acked_at"].is_null(), "{inbox:?}");
    assert_eq!(inbox[0]["source_key"], format!("worker:{}", id(&worker)));
    assert!(sb.inbox(&project, &peer, true).is_empty());
    assert!(!sb.bot_live(&project, &peer));
    sb.wait_for("worker terminal reclaimed", || {
        !sb.terminals()
            .iter()
            .any(|t| t["state"] == "live" && t["name"] == worker["panel"])
    });
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn inbox_recovers_when_bot_is_killed_after_read_before_ack() {
    let sb = ServiceSandbox::new();
    let (project, bot) = sb.project("crash-read");
    sb.success(&[
        "project",
        "send",
        "--project",
        &project,
        "--text",
        "Continue the work",
    ]);
    let files = sb.home.join("projects").join(&project).join("files");

    sb.wait_for("the same inbox item is eventually acknowledged", || {
        files.join("read-before-crash").exists() && sb.inbox(&project, &bot, false).is_empty()
    });
    let all = sb.inbox(&project, &bot, true);
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(
        all[0]["inbox_seq"].to_string(),
        fs::read_to_string(files.join("read-before-crash")).unwrap()
    );
    assert!(!all[0]["acked_at"].is_null(), "{all:?}");
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn worker_without_report_keeps_only_diagnostics() {
    let sb = ServiceSandbox::new();
    let (project, bot) = sb.project("ack");
    let task = sb.task(&project, "Unreported work");
    spawn(&sb, &task, &project, &bot, "worker-empty");
    sb.wait_for("worker settles empty", || {
        sb.workers(&task)[0]["state"] == "empty"
    });
    let worker = json(&sb.success(&["worker", "show", "--worker", &id(&sb.workers(&task)[0])]));
    assert!(worker["result_seq"].is_null(), "{worker}");
    assert!(
        worker["diagnostic_tail"]
            .to_string()
            .contains("diagnostic from unreported worker"),
        "{worker}"
    );
    let items = sb.inbox(&project, &bot, true);
    assert_eq!(items.len(), 1, "{items:?}");
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn one_ready_bot_turn_drains_two_waiting_messages() {
    let sb = ServiceSandbox::new();
    let (project, bot) = sb.project("hold-ready");
    let files = sb.home.join("projects").join(&project).join("files");
    for message in ["First", "Second"] {
        sb.success(&["project", "send", "--project", &project, "--text", message]);
    }
    assert_eq!(sb.inbox(&project, &bot, false).len(), 2);
    fs::write(files.join("ready"), "").unwrap();
    sb.wait_for("aggregated inbox acknowledgment", || {
        sb.inbox(&project, &bot, false).is_empty()
    });
    let log = fs::read_to_string(files.join("batches")).unwrap();
    assert_eq!(log.lines().collect::<Vec<_>>(), ["[1, 2]"]);
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn worker_exit_keeps_nonzero_evidence() {
    let sb = ServiceSandbox::new();
    let (project, bot) = sb.project("ack");
    let task = sb.task(&project, "Worker process exits with an error");
    let worker = spawn(&sb, &task, &project, &bot, "worker-fail");
    sb.wait_for("worker exit evidence", || {
        sb.workers(&task)[0]["exit_code"] == 17
    });
    let records = jsonl(&sb.success(&["task", "read", "--task", &task]));
    let event = records
        .iter()
        .find(|r| r["content"]["type"] == "worker_done")
        .unwrap();
    assert_eq!(event["content"]["exit_code"], 17, "{event}");
    assert_eq!(event["content"]["worker_id"], worker["id"], "{event}");
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn parallel_tasks_keep_failures_replies_and_results_separate() {
    let sb = ServiceSandbox::new();
    let lead = sb.bot("lead", "ack");
    let peer = sb.bot("peer", "ack");
    let project = sb.project_with("Parallel batch", &[&lead, &peer]);
    let direct = json(&sb.success(&["bot", "show", "--bot", &lead]))["directProjectId"]
        .as_str()
        .unwrap()
        .to_owned();
    let active = ["First", "Second", "Third"].map(|title| {
        let task = sb.task(&project, title);
        let worker = spawn(&sb, &task, &project, &lead, "worker-block");
        let files = sb.home.join("tasks").join(&task).join("files");
        (task, worker, files)
    });
    let failed = sb.task(&project, "Fourth");
    let failure = spawn(&sb, &failed, &project, &lead, "worker-fail");
    sb.wait_for("three Workers active and the fourth failed", || {
        active.iter().all(|(task, _, files)| {
            files.join("started").exists() && sb.workers(task)[0]["state"] == "running"
        }) && sb.workers(&failed)[0]["state"] == "failed"
    });

    let task = &active[0].0;
    let ask = json(&sb.success(&[
        "task",
        "note",
        "--task",
        task,
        "--as",
        &lead,
        "--to",
        "owner",
        "--text",
        "Should the first task ship?",
        "--ask-option",
        "Yes",
    ]));
    let ask_seq = ask["seq"].as_u64().unwrap().to_string();
    let show_task = |id: &str| json(&sb.success(&["task", "show", "--task", id]));
    assert_eq!(show_task(task)["openAsks"][0]["seq"], ask["seq"]);
    assert_eq!(show_task(&active[1].0)["openAsks"], serde_json::json!([]));
    sb.success(&[
        "task",
        "note",
        "--task",
        task,
        "--to",
        &lead,
        "--reply-to",
        &ask_seq,
        "--text",
        "Yes",
    ]);
    sb.wait_for("the Task answer reached the asking Bot", || {
        sb.inbox(&direct, &lead, true).iter().any(|item| {
            item["ref_id"]
                .as_str()
                .is_some_and(|r| r.starts_with(&format!("task:{task}:")))
                && !item["acked_at"].is_null()
        })
    });
    assert!(sb.task_inbox(task, &lead, true).is_empty());
    assert_eq!(show_task(task)["openAsks"], serde_json::json!([]));
    assert!(sb.inbox(&project, &peer, true).is_empty());

    for (_, _, files) in &active {
        fs::write(files.join("unblock"), "").unwrap();
    }
    sb.wait_for(
        "all remaining Workers reported and the callbacks were read",
        || {
            let inbox = sb.inbox(&project, &lead, true);
            inbox.len() == 4 && inbox.iter().all(|item| !item["acked_at"].is_null())
        },
    );
    for (task, worker, _) in &active {
        let row = &sb.workers(task)[0];
        assert_eq!(row["state"], "done");
        let records = jsonl(&sb.success(&["task", "read", "--task", task]));
        assert!(records.iter().any(|record| {
            record["seq"] == row["result_seq"] && record["author"] == worker["id"]
        }));
    }
    assert_eq!(sb.workers(&failed)[0]["id"], failure["id"]);
    assert!(sb.workers(&failed)[0]["result_seq"].is_null());
    assert!(sb.inbox(&project, &peer, true).is_empty());
}
