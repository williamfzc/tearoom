//! Story S10 — a new panel takes the plan over
//! (docs/domain/user-stories.md): briefed once, a coordinator starts a batch
//! of child tasks and ends its turn; a fresh process is woken by each result,
//! does not integrate on the first, and integrates once when the batch is
//! complete. The mock Agent stands in for a real one in both readings of the
//! Bot guide that the 2026-12-05 walk met.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::mock::{bot, json, jsonl, records, text_of};
use super::{bot_panels_live, ServiceSandbox};

const BRIEF: &str = "Write the release notes.";
const PLAN: &str = "## Plan\n";

struct Batch {
    project: String,
    lead: String,
    /// One per job: the job's wake ends once the test has created its marker.
    markers: [PathBuf; 2],
}

/// Briefs a coordinator that reads the Bot guide the given way: two jobs,
/// one per worker Bot, each told to park on a marker.
fn brief(sb: &ServiceSandbox, style: &str) -> Batch {
    let lead = bot(sb, "lead", "coordinator", style);
    let alpha = bot(sb, "alpha", "worker", "guide");
    let beta = bot(sb, "beta", "worker", "guide");
    let project = json(&sb.success(&[
        "room",
        "create",
        "--title",
        "Release notes",
        "--bot",
        &lead,
        "--coordinator",
        &lead,
    ]));
    let project = project["id"].as_str().unwrap().to_owned();
    let markers = [
        sb._temp.path().join("alpha-done"),
        sb._temp.path().join("beta-done"),
    ];
    sb.success(&[
        "send",
        "--room",
        &project,
        "--to",
        "@lead",
        "--text",
        &format!(
            "{BRIEF}\n\
             job @{alpha}: file=alpha.md | text=alpha's finding | wait={}\n\
             job @{beta}: file=beta.md | text=beta's finding | wait={}",
            markers[0].display(),
            markers[1].display()
        ),
    ]);
    Batch {
        project,
        lead,
        markers,
    }
}

/// The project's child tasks, by number.
fn children(sb: &ServiceSandbox, project: &str) -> Vec<Value> {
    let mut children = jsonl(&sb.success(&["room", "list", "--parent", project]));
    children.sort_by_key(|child| child["number"].as_u64());
    children
}

/// The project's plan Records; the last is the current plan.
fn plans(project_records: &[Value]) -> Vec<&Value> {
    project_records
        .iter()
        .filter(|record| text_of(record).starts_with(PLAN))
        .collect()
}

/// The results the coordinator was woken with, oldest first.
fn results(sb: &ServiceSandbox, project: &str) -> Vec<Value> {
    records(sb, project)
        .into_iter()
        .filter(|record| record["content"]["type"] == "child_progress")
        .collect()
}

fn summaries(sb: &ServiceSandbox, project: &str, lead: &str) -> Vec<Value> {
    records(sb, project)
        .into_iter()
        .filter(|record| record["author"] == lead && text_of(record).starts_with("Summary:"))
        .collect()
}

fn notes(sb: &ServiceSandbox, project: &str) -> PathBuf {
    sb.home
        .join("rooms")
        .join(project)
        .join("files")
        .join("notes.md")
}

/// The stages of the project's child tasks, by number.
fn stages(sb: &ServiceSandbox, project: &str) -> Vec<String> {
    children(sb, project)
        .iter()
        .map(|child| child["progress"].as_str().unwrap_or("").to_owned())
        .collect()
}

/// Whether the Bot's delivery of the first Record whose text `is_text`
/// accepts has completed: the Bot has acted on it.
fn delivered(
    sb: &ServiceSandbox,
    room: &str,
    is_text: impl Fn(&str) -> bool,
    bot_id: &str,
) -> bool {
    let Some(seq) = records(sb, room)
        .into_iter()
        .find(|record| is_text(text_of(record)))
        .map(|record| record["seq"].clone())
    else {
        return false;
    };
    json(&sb.success(&["service", "deliveries", "--room", room]))
        .as_array()
        .is_some_and(|rows| {
            rows.iter().any(|row| {
                row["seq"] == seq && row["bot_id"] == bot_id && row["state"] == "completed"
            })
        })
}

#[test]
#[ignore = "starts an isolated user service and hc server"]
fn s10_a_new_panel_takes_the_plan_over_and_integrates_the_batch_once() {
    let mut sb = ServiceSandbox::new();
    sb.idle_secs = Some("2".into());
    let batch = brief(&sb, "guide");

    // The plan names every task of the batch and the condition to go on, and
    // every task is parked on its own command.
    sb.wait_for("the batch dispatched", || {
        children(&sb, &batch.project).len() == 2
            && stages(&sb, &batch.project) == ["waiting", "waiting"]
            && plans(&records(&sb, &batch.project)).len() == 1
    });
    let project_records = records(&sb, &batch.project);
    let plan = text_of(plans(&project_records)[0]);
    for child in children(&sb, &batch.project) {
        let named = format!("#{}", child["number"]);
        assert!(
            plan.contains(&named),
            "the plan does not name {named}: {plan}"
        );
    }
    assert!(
        plan.contains("One result alone does not satisfy"),
        "the plan names no condition to continue: {plan}"
    );
    // The coordinator walked away: no panel is live while the commands run.
    sb.wait_for("every panel released", || !bot_panels_live(&sb));

    // The first result back wakes a fresh process, which does not integrate.
    fs::write(&batch.markers[0], "").unwrap();
    sb.wait_for("the first result in the project", || {
        results(&sb, &batch.project).len() == 1
    });
    assert_eq!(stages(&sb, &batch.project), ["delivered", "waiting"]);
    assert!(
        !notes(&sb, &batch.project).exists(),
        "the batch was integrated on its first result"
    );
    sb.wait_for("the coordinator names what it is waiting for", || {
        records(&sb, &batch.project)
            .iter()
            .any(|record| record["author"] == batch.lead && text_of(record).contains("1 of 2 back"))
    });
    sb.wait_for("every panel released again", || !bot_panels_live(&sb));

    // The result that completes the batch wakes a fresh process, which
    // integrates once, with a summary the owner can check by reference.
    fs::write(&batch.markers[1], "").unwrap();
    sb.wait_for("the summary", || {
        summaries(&sb, &batch.project, &batch.lead).len() == 1
    });
    let written = fs::read_to_string(notes(&sb, &batch.project)).unwrap();
    assert!(
        written.contains("alpha's finding") && written.contains("beta's finding"),
        "{written}"
    );
    let results = results(&sb, &batch.project);
    assert_eq!(results.len(), 2);
    assert_eq!(
        summaries(&sb, &batch.project, &batch.lead)[0]["content"]["reply_to"]["seq"],
        results[1]["seq"],
        "the summary does not answer the result that completed the batch"
    );

    // Woken once more, it repeats nothing.
    let before = fs::read_to_string(notes(&sb, &batch.project)).unwrap();
    sb.success(&[
        "send",
        "--room",
        &batch.project,
        "--to",
        "@lead",
        "--text",
        "Status?",
    ]);
    sb.wait_for("the extra wake delivered", || {
        delivered(&sb, &batch.project, |text| text == "Status?", &batch.lead)
    });
    assert_eq!(
        summaries(&sb, &batch.project, &batch.lead).len(),
        1,
        "a second summary was posted"
    );
    assert_eq!(
        fs::read_to_string(notes(&sb, &batch.project)).unwrap(),
        before,
        "the notes were written again"
    );
    assert_eq!(
        children(&sb, &batch.project).len(),
        2,
        "a job was dispatched twice"
    );

    // Nothing is left unconfirmed.
    sb.wait_for("every delivery completed", || {
        json(&sb.success(&["service", "deliveries"]))
            .as_array()
            .is_some_and(|rows| rows.iter().all(|row| row["state"] == "completed"))
    });
}

/// A coordinator that reads its guide as written still starts its batch: the
/// guide says a note wakes nobody and a task starts with an addressed send.
/// On 2026-12-05 its example started a task with a note, and nothing could
/// resume the plan.
#[test]
#[ignore = "starts an isolated user service and hc server"]
fn s10_a_coordinator_that_follows_the_guide_as_written_still_starts_its_batch() {
    let mut sb = ServiceSandbox::new();
    sb.idle_secs = Some("2".into());
    let batch = brief(&sb, "literal");

    // It took the brief and ended its turn: two child tasks and a plan
    // naming both.
    sb.wait_for("the brief delivered", || {
        delivered(
            &sb,
            &batch.project,
            |text| text.starts_with(BRIEF),
            &batch.lead,
        )
    });
    let created = children(&sb, &batch.project);
    assert_eq!(created.len(), 2, "the coordinator created {created:?}");
    let project_records = records(&sb, &batch.project);
    let plan = text_of(plans(&project_records)[0]);
    for child in &created {
        let named = format!("#{}", child["number"]);
        assert!(
            plan.contains(&named),
            "the plan does not name {named}: {plan}"
        );
    }

    // The batch is started without another word from the owner.
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline && stages(&sb, &batch.project) != ["waiting", "waiting"] {
        std::thread::sleep(Duration::from_millis(250));
    }
    let stages = stages(&sb, &batch.project);
    assert_eq!(
        stages,
        ["waiting", "waiting"],
        "the tasks stand at {stages:?} 15 s after the coordinator said it dispatched them"
    );
}
