//! Story S9 — wait without holding a panel, then resume
//! (docs/domain/user-stories.md): a worker hands a command to a wake, its
//! panel is released, and a process woken by the firing finishes the task
//! from the Room. The mock Agent stands in for a real one in both readings
//! of the Bot guide that the 2026-12-05 walk met.

use std::fs;

use serde_json::Value;

use super::mock::{bot, json, records, text_of};
use super::{bot_panels_live, wake_terminals, ServiceSandbox};

struct Parked {
    lobby: String,
    task: String,
    worker: String,
    firing: Value,
}

/// A worker briefed in a child task Room parks its job on a wake, its panel
/// is released, and the command ends; returns the Rooms and the firing.
fn parked_then_fired(sb: &ServiceSandbox, style: &str) -> Parked {
    let worker = bot(sb, "Waker", "worker", style);
    let lobby = json(&sb.success(&["room", "create", "--title", "Lobby", "--bot", &worker]));
    let lobby = lobby["id"].as_str().unwrap().to_owned();
    let task = json(&sb.success(&[
        "room", "create", "--title", "Parked", "--parent", &lobby, "--bot", &worker,
    ]));
    let task = task["id"].as_str().unwrap().to_owned();
    let marker = sb._temp.path().join("build-done");
    sb.success(&[
        "send",
        "--room",
        &task,
        "--to",
        "@Waker",
        "--text",
        &format!(
            "file=outcome.txt | text=the build report | wait={} | exit=7",
            marker.display()
        ),
    ]);

    // Hand over a command: one write leaves the wake, the task says what it
    // waits on, and the panel is released while the command runs on.
    sb.wait_for("the task parked on its wake", || {
        let show = json(&sb.success(&["room", "show", "--room", &task]));
        show["progress"] == "waiting"
            && show["waiting_on"].is_string()
            && show["openWakes"]
                .as_array()
                .is_some_and(|wakes| wakes.len() == 1)
    });
    sb.wait_for("the panel released while the command runs", || {
        !bot_panels_live(sb)
    });
    let running = wake_terminals(sb, false, &task);
    assert!(
        !running.is_empty(),
        "no terminal runs the handed-over command: {running:?}"
    );

    // The command ends: the Room holds one system Record saying how.
    fs::write(&marker, "").unwrap();
    sb.wait_for("the firing with exit code 7", || {
        firing(sb, &task).is_some_and(|record| record["content"]["wake_event"]["exit_code"] == 7)
    });
    let firing = firing(sb, &task).unwrap();
    Parked {
        lobby,
        task,
        worker,
        firing,
    }
}

/// The Room's system Record of the wake's end.
fn firing(sb: &ServiceSandbox, task: &str) -> Option<Value> {
    records(sb, task)
        .into_iter()
        .find(|record| record["content"]["type"] == "wake_event")
}

fn progress(sb: &ServiceSandbox, room: &str) -> Value {
    json(&sb.success(&["room", "show", "--room", room]))["progress"].clone()
}

fn outcome(sb: &ServiceSandbox, task: &str) -> std::path::PathBuf {
    sb.home
        .join("rooms")
        .join(task)
        .join("files")
        .join("outcome.txt")
}

#[test]
#[ignore = "starts an isolated user service and hc server"]
fn s9_a_process_woken_by_the_firing_finishes_from_the_room() {
    let mut sb = ServiceSandbox::new();
    sb.idle_secs = Some("2".into());
    let parked = parked_then_fired(&sb, "guide");

    // Wake with the result: exactly one system Record, addressed to the
    // worker, stating the exit code.
    assert_eq!(parked.firing["author"], "tearoom");
    assert_eq!(parked.firing["content"]["wake_event"]["exit_code"], 7);
    let mentions = parked.firing["content"]["mentions"].as_array().unwrap();
    assert!(
        mentions.contains(&Value::String(parked.worker.clone())),
        "the firing is not addressed to the worker: {mentions:?}"
    );

    // The woken process continues from Room history to the task's end.
    sb.wait_for("the task delivered", || {
        progress(&sb, &parked.task) == "delivered"
    });
    let written = fs::read_to_string(outcome(&sb, &parked.task)).unwrap();
    assert!(written.contains("the build report"), "{written}");
    // Nothing is left unconfirmed or running.
    sb.wait_for("every delivery completed", || {
        json(&sb.success(&["service", "deliveries"]))
            .as_array()
            .is_some_and(|rows| rows.iter().all(|row| row["state"] == "completed"))
    });
    let left = wake_terminals(&sb, false, &parked.task);
    assert!(
        left.is_empty(),
        "wake terminals outlived the firing: {left:?}"
    );
    let told = records(&sb, &parked.lobby)
        .iter()
        .filter(|record| record["content"]["type"] == "child_progress")
        .count();
    assert_eq!(told, 1, "the parent was told of the delivery {told} times");
}

/// A worker that does only what the envelope tells it still resumes: a
/// firing's envelope orders the Room read before anything else. On 2026-12-05
/// it did not, and 2 of 3 woken processes only answered.
#[test]
#[ignore = "starts an isolated user service and hc server"]
fn s9_a_process_that_follows_the_envelope_alone_finishes_from_the_room() {
    let mut sb = ServiceSandbox::new();
    sb.idle_secs = Some("2".into());
    let parked = parked_then_fired(&sb, "literal");

    // The firing was delivered and acted on.
    sb.wait_for("the firing delivered", || {
        json(&sb.success(&["service", "deliveries", "--room", &parked.task]))
            .as_array()
            .is_some_and(|rows| {
                rows.iter().any(|row| {
                    row["seq"] == parked.firing["seq"]
                        && row["bot_id"] == parked.worker
                        && row["state"] == "completed"
                })
            })
    });
    let after: Vec<String> = records(&sb, &parked.task)
        .iter()
        .filter(|record| record["seq"].as_u64() > parked.firing["seq"].as_u64())
        .map(|record| {
            format!(
                "#{} {}: {}",
                record["seq"],
                record["author"].as_str().unwrap_or(""),
                text_of(record)
            )
        })
        .collect();
    let told = records(&sb, &parked.lobby)
        .iter()
        .filter(|record| record["content"]["type"] == "child_progress")
        .count();
    assert_eq!(
        progress(&sb, &parked.task),
        "delivered",
        "the worker was woken by the firing and the task never ended.\n\
         outcome.txt written: {}\nparent told: {told} times\nRecords after the firing:\n{}",
        outcome(&sb, &parked.task).exists(),
        after.join("\n")
    );
}
