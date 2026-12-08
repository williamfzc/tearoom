//! Bot-side failure and recovery journeys (S1, S5, S6) and one external CLI
//! recipe join (S7): launch and knock attention, `service reset-knock`
//! recovery, `project restart`, delivery of a Record saved while the service
//! was dark, and a scrubbed shell working through the Project recipe alone.

use super::*;
use serde_json::json;
use std::path::Path;

/// The `service inbox` row of one Bot's mailbox.
fn mailbox(sb: &ServiceSandbox, project: &str, bot: &str) -> Value {
    jsonl(&sb.success(&["service", "inbox", "--project", project]))
        .into_iter()
        .find(|row| row["bot_id"].as_str() == Some(bot))
        .unwrap_or_else(|| panic!("no mailbox row for {bot}"))
}

/// The Project's `needs_you` reasons as `project show` prints them.
fn needs_you(sb: &ServiceSandbox, project: &str) -> Vec<Value> {
    json(&sb.success(&["project", "show", "--project", project]))["needs_you"]
        .as_array()
        .cloned()
        .unwrap()
}

/// Lines in a file that mock peers append one process id (or line) per event.
fn recorded(dir: &Path, name: &str) -> Vec<String> {
    fs::read_to_string(dir.join(name))
        .map(|log| log.lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

/// Send one addressed message to a `dying` Bot and hold until the launch
/// retry budget has burned into attention; returns the attention text.
fn reach_launch_attention(sb: &ServiceSandbox, project: &str, bot: &str) -> String {
    let files = sb.files_dir(project);
    sb.send_to(project, "@lead", "Please wake up");
    sb.wait_for("the dying launch command reached attention", || {
        recorded(&files, "launches").len() >= 3
            && !mailbox(sb, project, bot)["attention"]
                .as_str()
                .unwrap_or_default()
                .is_empty()
    });
    mailbox(sb, project, bot)["attention"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn a_bot_whose_launch_command_keeps_dying_reaches_attention_with_the_exit_reason() {
    let sb = ServiceSandbox::new();
    let (project, bot) = sb.project("dying");
    let files = sb.files_dir(&project);

    let attention = reach_launch_attention(&sb, &project, &bot);
    assert_eq!(
        attention, "Bot has 1 unread Project items and could not be woken (last process exit 9)",
        "the attention must carry the last exit reason"
    );
    let launches = recorded(&files, "launches");
    assert_eq!(launches.len(), 3, "{launches:?}");
    let row = mailbox(&sb, &project, &bot);
    assert_eq!(row["launch_fails"], 3, "{row}");
    assert_eq!(row["unread"], 1, "{row}");
    assert_eq!(
        needs_you(&sb, &project),
        vec![json!({"reason": "attention", "bot": bot, "text": attention})],
    );
    assert_eq!(
        sb.inbox(&project, &bot, false).len(),
        1,
        "the item stays unread"
    );
    assert!(
        !sb.bot_live(&project, &bot),
        "no live terminal for the panel"
    );
    sb.hold_absent("attention stops further launch attempts", || {
        recorded(&files, "launches").len() > 3
    });
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn a_bot_that_never_acknowledges_reaches_attention_after_the_knock_retries() {
    let sb = ServiceSandbox::new();
    let (project, bot) = sb.project("deaf");
    let files = sb.files_dir(&project);

    sb.send_to(&project, "@lead", "Knock until answered");
    sb.wait_for("the knock budget was exhausted into attention", || {
        !recorded(&files, "knocks").is_empty()
            && !mailbox(&sb, &project, &bot)["attention"]
                .as_str()
                .unwrap_or_default()
                .is_empty()
    });
    let attention = mailbox(&sb, &project, &bot)["attention"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        attention, "Bot has 1 unread Project items and could not be woken",
        "the knock path names no process exit"
    );
    assert_eq!(
        mailbox(&sb, &project, &bot)["knock_retries"],
        3,
        "the budget is exactly three retry ticks"
    );
    assert!(
        !recorded(&files, "knocks").is_empty(),
        "the doorbell reached the Bot at least once"
    );
    assert_eq!(
        sb.inbox(&project, &bot, false).len(),
        1,
        "the item stays unread"
    );
    let knocks = recorded(&files, "knocks");
    sb.hold_absent("no further knock once attention is set", || {
        recorded(&files, "knocks").len() > knocks.len()
    });
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn service_reset_knock_clears_attention_and_the_updated_command_recovers() {
    let sb = ServiceSandbox::new();
    let (project, bot) = sb.project("dying");
    let files = sb.files_dir(&project);
    let attention = reach_launch_attention(&sb, &project, &bot);
    assert!(attention.contains("could not be woken"), "{attention}");

    // S1: a changed launch command applies to newly started sessions only;
    // the pump reads the Bot's command again when it launches.
    sb.success(&[
        "bot",
        "update",
        "--bot",
        &bot,
        "--command",
        "/usr/bin/python3",
        "--arg",
        AGENT,
        "--arg",
        "mark",
        "--arg",
        BIN,
    ]);
    let shown = json(&sb.success(&["bot", "show", "--bot", &bot]));
    assert_eq!(
        shown["command"],
        json!(["/usr/bin/python3", AGENT, "mark", BIN]),
        "{shown}"
    );

    let reset = json(&sb.success(&[
        "service",
        "reset-knock",
        "--project",
        &project,
        "--bot",
        &bot,
    ]));
    assert_eq!(
        reset,
        json!({"project": project, "bot": bot, "reset": true}),
        "{reset}"
    );

    sb.wait_for("the updated command served the owed delivery", || {
        files.join(format!("ran-{bot}")).exists() && sb.inbox(&project, &bot, false).is_empty()
    });
    assert_eq!(
        mailbox(&sb, &project, &bot)["attention"],
        "",
        "attention cleared"
    );
    let reasons = needs_you(&sb, &project);
    assert!(reasons.is_empty(), "{reasons:?}");
    let all = sb.inbox(&project, &bot, true);
    assert_eq!(all.len(), 1, "{all:?}");
    assert!(!all[0]["acked_at"].is_null(), "{all:?}");
    let marker: Value =
        serde_json::from_str(&fs::read_to_string(files.join(format!("ran-{bot}"))).unwrap())
            .unwrap();
    let dying = recorded(&files, "launches");
    assert_eq!(dying.len(), 3, "{dying:?}");
    let pid = marker["pid"].as_u64().unwrap().to_string();
    assert!(
        !dying.contains(&pid),
        "the recovered session must be a new process running the new command"
    );

    sb.send_to(&project, "@lead", "One more, please");
    sb.wait_for("the updated session took the next turn", || {
        recorded(&files, "batches").len() == 2 && sb.inbox(&project, &bot, false).is_empty()
    });
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn service_reset_knock_starts_a_stopped_service_that_still_owes_a_delivery() {
    let sb = ServiceSandbox::new();
    let (project, bot) = sb.project("dying");
    let files = sb.files_dir(&project);
    reach_launch_attention(&sb, &project, &bot);

    let stop = json(&sb.success(&["service", "stop"]));
    assert_eq!(stop["stopped"], true, "{stop}");
    let status = json(&sb.success(&["service", "status"]));
    assert_eq!(status["running"], false, "{status}");

    sb.success(&[
        "bot",
        "update",
        "--bot",
        &bot,
        "--command",
        "/usr/bin/python3",
        "--arg",
        AGENT,
        "--arg",
        "mark",
        "--arg",
        BIN,
    ]);
    let reset = json(&sb.success(&[
        "service",
        "reset-knock",
        "--project",
        &project,
        "--bot",
        &bot,
    ]));
    assert_eq!(reset["reset"], true, "{reset}");

    sb.wait_for("the re-armed service delivered the owed item", || {
        files.join(format!("ran-{bot}")).exists() && sb.inbox(&project, &bot, false).is_empty()
    });
    let all = sb.inbox(&project, &bot, true);
    assert_eq!(all.len(), 1, "{all:?}");
    assert!(!all[0]["acked_at"].is_null(), "{all:?}");
    assert_eq!(recorded(&files, "batches").len(), 1, "one doorbell turn");
    let marker: Value =
        serde_json::from_str(&fs::read_to_string(files.join(format!("ran-{bot}"))).unwrap())
            .unwrap();
    let pid = marker["pid"].as_u64().unwrap().to_string();
    assert!(
        !recorded(&files, "launches").contains(&pid),
        "the delivering session must run the updated command"
    );
    sb.hold_absent("no duplicate delivery", || {
        recorded(&files, "batches").len() > 1 || sb.inbox(&project, &bot, true).len() > 1
    });
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn project_restart_is_refused_while_working_and_the_next_message_gets_a_fresh_process() {
    let mut sb = ServiceSandbox::new();
    sb.idle_secs = Some("2".into());
    let (project, bot) = sb.project("hold");
    let files = sb.files_dir(&project);
    let held_pid = || fs::read_to_string(files.join("held-pid")).ok();

    sb.send_to(&project, "@lead", "Hold this turn open");
    sb.wait_for("the Bot holds the turn open", || held_pid().is_some());
    let first_pid = held_pid().unwrap();

    let refused = sb.output(&["project", "restart", "--project", &project, "--bot", &bot]);
    assert!(
        !refused.status.success(),
        "restart must refuse a working session: {}",
        String::from_utf8_lossy(&refused.stdout)
    );
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(error.contains("Bot session is working"), "{error}");
    assert_eq!(
        held_pid().as_deref(),
        Some(first_pid.as_str()),
        "the same process stayed attached"
    );
    assert!(sb.bot_live(&project, &bot), "the panel is still live");

    fs::write(files.join("release"), "").unwrap();
    sb.wait_for("the held turn finished and acknowledged", || {
        sb.inbox(&project, &bot, false).is_empty()
    });
    // S6: a planned idle release is normal lifecycle, never attention or lost.
    sb.wait_for("the idle session was released", || {
        !sb.bot_live(&project, &bot)
    });
    let reasons = needs_you(&sb, &project);
    assert!(reasons.is_empty(), "{reasons:?}");
    let all = sb.inbox(&project, &bot, true);
    assert_eq!(all.len(), 1, "{all:?}");
    assert!(!all[0]["acked_at"].is_null(), "{all:?}");

    let restarted = sb.success(&["project", "restart", "--project", &project, "--bot", &bot]);
    let out = String::from_utf8_lossy(&restarted.stdout);
    assert!(out.contains("restarted"), "{out}");

    sb.send_to(&project, "@lead", "Serve me from a fresh process");
    sb.wait_for("a new process took the next turn", || {
        held_pid().is_some() && held_pid().as_deref() != Some(first_pid.as_str())
    });
    fs::write(files.join("release"), "").unwrap();
    sb.wait_for("the fresh process acknowledged", || {
        sb.inbox(&project, &bot, false).is_empty()
    });
    let all = sb.inbox(&project, &bot, true);
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(
        all.iter().all(|item| !item["acked_at"].is_null()),
        "{all:?}"
    );
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn new_session_acks_old_mail_and_replaces_a_working_bot_after_confirmation() {
    let sb = ServiceSandbox::new();
    let (project, bot) = sb.project("hold");
    let files = sb.files_dir(&project);
    let held_pid = || fs::read_to_string(files.join("held-pid")).ok();

    sb.send_to(&project, "@lead", "Hold this turn open");
    sb.wait_for("the Bot holds the turn open", || held_pid().is_some());
    let first_pid = held_pid().unwrap();

    let reset = json(&sb.success(&[
        "project",
        "new-session",
        "--project",
        &project,
        "--bot",
        &bot,
        "--confirm",
    ]));
    assert_eq!(reset["acknowledged"], 1, "{reset}");
    sb.wait_for("the confirmed new session stopped the old PTY", || {
        !sb.bot_live(&project, &bot)
    });
    let old_mail = sb.inbox(&project, &bot, true);
    assert_eq!(old_mail.len(), 1, "{old_mail:?}");
    assert!(!old_mail[0]["acked_at"].is_null());
    let records = jsonl(&sb.success(&["project", "read", "--project", &project]));
    assert_eq!(
        records.last().unwrap()["content"]["type"],
        "session_reset",
        "{records:?}"
    );

    sb.send_to(&project, "@lead", "Start from the new boundary");
    sb.wait_for("the next message launched a replacement process", || {
        held_pid().as_deref().is_some_and(|pid| pid != first_pid)
    });
    fs::write(files.join("release"), "").unwrap();
    sb.wait_for("the replacement acknowledged the new message", || {
        sb.inbox(&project, &bot, false).is_empty()
    });
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn a_done_bot_accepts_the_next_record_on_the_same_session() {
    let sb = ServiceSandbox::new();
    let (project, bot) = sb.project("done");
    let files = sb.files_dir(&project);

    sb.send_to(&project, "@lead", "First turn");
    sb.wait_for("first turn acknowledged and terminal reports done", || {
        sb.inbox(&project, &bot, true)
            .first()
            .is_some_and(|item| !item["acked_at"].is_null())
            && sb
                .terminals()
                .iter()
                .any(|terminal| tearoom::collab::terminal_report(terminal).state == Some("done"))
    });
    let seq = sb.send_to(&project, "@lead", "Second turn");
    sb.wait_for(
        "second turn delivered to the done session and acknowledged",
        || {
            let all = sb.inbox(&project, &bot, true);
            all.len() == 2
                && all[1]["source_key"] == format!("msg:{project}:{seq}")
                && !all[1]["acked_at"].is_null()
        },
    );
    assert_eq!(
        mailbox(&sb, &project, &bot)["attention"],
        "",
        "a resting done terminal must not raise attention"
    );
    let batches = recorded(&files, "batches");
    assert_eq!(batches.len(), 2, "{batches:?}");
    assert_eq!(batches[1], "[2]");
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn a_message_saved_while_nothing_could_run_is_delivered_exactly_once_when_the_service_starts() {
    let sb = ServiceSandbox::new();
    let (project, bot) = sb.project("mark");
    let files = sb.files_dir(&project);
    let panel = tearoom::collab::panel_name(&sb.home, &project, &bot).unwrap();

    // Per docs/reference/cli.md, `TEAROOM_HC_AUTOSTART=0` makes the wake fail
    // while the Record itself stays saved.
    let to = format!("@{bot}");
    let saved = sb
        .command()
        .env("TEAROOM_HC_AUTOSTART", "0")
        .args([
            "project",
            "send",
            "--project",
            project.as_str(),
            "--text",
            "Saved while the service was dark",
            "--to",
            to.as_str(),
        ])
        .output()
        .unwrap();
    assert!(
        !saved.status.success(),
        "the wake must fail under autostart 0"
    );
    let error = String::from_utf8_lossy(&saved.stderr);
    assert!(
        error.contains("is saved but the local service did not start"),
        "{error}"
    );

    let status = json(&sb.success(&["service", "status"]));
    assert_eq!(status["running"], false, "{status}");
    let records = jsonl(&sb.success(&["project", "read", "--project", &project]));
    assert!(
        records
            .iter()
            .any(|r| r["content"]["text"] == "Saved while the service was dark"),
        "{records:?}"
    );
    assert_eq!(
        sb.inbox(&project, &bot, false).len(),
        1,
        "the saved Record owes one unread delivery"
    );
    assert!(!sb.bot_live(&project, &bot), "no live terminal while dark");

    sb.success(&["service", "start"]);
    sb.wait_for(
        "the dark-period message was delivered and acknowledged",
        || files.join(format!("ran-{bot}")).exists() && sb.inbox(&project, &bot, false).is_empty(),
    );
    assert_eq!(
        recorded(&files, "batches"),
        vec!["[1]".to_owned()],
        "exactly one doorbell turn"
    );
    let live = sb
        .terminals()
        .iter()
        .filter(|t| t["state"] == "live" && t["name"] == panel.as_str())
        .count();
    assert_eq!(live, 1, "exactly one session serves the delivery");
    let all = sb.inbox(&project, &bot, true);
    assert_eq!(all.len(), 1, "{all:?}");
    assert!(!all[0]["acked_at"].is_null(), "{all:?}");
    sb.hold_absent("no duplicate session or delivery", || {
        recorded(&files, "batches").len() > 1
    });
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn a_scrubbed_shell_joins_the_workspace_using_only_the_project_recipe() {
    let sb = ServiceSandbox::new();
    let (project, bot) = sb.project("mark");
    let files = sb.files_dir(&project);
    let project_context = json(&sb.success(&[
        "project",
        "send",
        "--project",
        &project,
        "--quiet",
        "--text",
        "Context for the external assistant",
    ]));
    sb.success(&["service", "start"]);

    let recipe = json(&sb.success(&["project", "show", "--project", &project]))["joinRecipe"]
        .as_str()
        .unwrap()
        .to_owned();
    let exports: Vec<&str> = recipe
        .lines()
        .filter(|line| line.starts_with("export "))
        .collect();
    for name in [
        "TEAROOM_HOME",
        "TEAROOM_SERVICE_DIR",
        "HC_SOCKET",
        "HC_SESSION",
    ] {
        assert!(
            exports
                .iter()
                .any(|line| line.starts_with(&format!("export {name}="))),
            "{name} must be exported: {recipe}"
        );
    }
    let reference = recipe
        .lines()
        .find_map(|line| {
            line.split_once("--project ")
                .map(|(_, rest)| rest.trim().to_owned())
        })
        .unwrap_or_else(|| panic!("the recipe carries no project reference: {recipe}"));
    let reads: Vec<&str> = recipe
        .lines()
        .filter(|line| {
            line.starts_with("tearoom project show")
                || line.starts_with("tearoom project read")
                || line.starts_with("tearoom bot list")
        })
        .collect();
    assert_eq!(reads.len(), 3, "the recipe's read commands: {recipe}");

    // The scrubbed shell's only workspace identity is the recipe's exports;
    // the target directory on PATH stands for an installed `tearoom` binary.
    let external = sb._temp.path().join("external");
    let home = sb._temp.path().join("external-home");
    fs::create_dir_all(&external).unwrap();
    fs::create_dir_all(&home).unwrap();
    let mut lines: Vec<String> = vec!["set -e".into()];
    lines.extend(exports.iter().map(|line| line.to_string()));
    for (index, line) in reads.iter().enumerate() {
        lines.push(format!("{line} > captured-{index}.jsonl"));
    }
    lines.push(format!(
        "tearoom task create --project {reference} --title 'Task from outside' > task.json"
    ));
    lines
        .push("tearoom task update --task '#1' --title 'Renamed by the external assistant'".into());
    lines.push("tearoom task note --task '#1' --text 'Context stored in the Task'".into());
    lines.push(format!(
        "tearoom worker spawn --task '#1' --command /usr/bin/python3 --arg '{AGENT}' \
         --arg worker-read --arg '{BIN}' --prompt 'Read the Task context and report it' \
         --idempotency-key from-recipe > worker.json"
    ));
    lines.push(format!(
        "tearoom project send --project {reference} --to @{bot} \
         --text 'Hello from an external assistant'"
    ));
    let done = Command::new("/bin/sh")
        .arg("-c")
        .arg(lines.join("\n") + "\n")
        .current_dir(&external)
        .env_clear()
        .env(
            "PATH",
            format!(
                "{}:/usr/bin:/bin",
                Path::new(BIN).parent().unwrap().display()
            ),
        )
        .env("HOME", &home)
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "the scrubbed script failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&done.stdout),
        String::from_utf8_lossy(&done.stderr)
    );

    sb.wait_for("the external Worker settled with its report", || {
        let tasks = jsonl(&sb.success(&["task", "list", "--project", &project]));
        tasks.len() == 1
            && sb
                .workers(&id(&tasks[0]))
                .first()
                .is_some_and(|worker| worker["state"] == "done")
    });
    let tasks = jsonl(&sb.success(&["task", "list", "--project", &project]));
    let task = id(&tasks[0]);
    let shown = json(&sb.success(&["task", "show", "--task", &task]));
    assert_eq!(
        shown["title"], "Renamed by the external assistant",
        "{shown}"
    );
    assert_eq!(shown["status"], "in_progress", "{shown}");
    let workers = sb.workers(&task);
    assert_eq!(workers.len(), 1, "{workers:?}");
    let task_records = jsonl(&sb.success(&["task", "read", "--task", &task]));
    let report = task_records
        .iter()
        .find(|record| record["seq"] == workers[0]["result_seq"])
        .unwrap_or_else(|| panic!("missing Worker report: {workers:?} {task_records:?}"));
    assert_eq!(report["author"], workers[0]["id"]);
    assert_eq!(report["content"]["text"], "Context stored in the Task");
    assert!(
        sb.home
            .join("tasks")
            .join(&task)
            .join("files")
            .join("started")
            .exists(),
        "the Worker process ran"
    );

    sb.wait_for("the Bot acknowledged the external message", || {
        sb.inbox(&project, &bot, false).is_empty()
    });
    let all = sb.inbox(&project, &bot, true);
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0]["kind"], "message", "{all:?}");
    assert!(!all[0]["acked_at"].is_null(), "{all:?}");
    assert!(
        files.join(format!("ran-{bot}")).exists(),
        "the Bot session ran"
    );
    assert_eq!(recorded(&files, "batches").len(), 1, "one doorbell turn");

    let show: Value =
        serde_json::from_str(&fs::read_to_string(external.join("captured-0.jsonl")).unwrap())
            .unwrap();
    assert_eq!(
        show["id"],
        project.as_str(),
        "the recipe reached the workspace"
    );
    let read: Value =
        serde_json::from_str(&fs::read_to_string(external.join("captured-1.jsonl")).unwrap())
            .unwrap();
    assert_eq!(
        read, project_context,
        "the scrubbed shell read the seeded Record"
    );
    let bots = fs::read_to_string(external.join("captured-2.jsonl")).unwrap();
    assert!(
        bots.contains(&bot) && bots.contains("\"lead\""),
        "bot list from the scrubbed shell: {bots}"
    );
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn a_copied_recipe_keeps_derived_service_and_hc_addresses() {
    let sb = ServiceSandbox::new();
    let (project, _) = sb.project("mark");

    // Exercise the normal per-user defaults: the service and hc socket are
    // both derived from XDG_STATE_HOME/XDG_RUNTIME_DIR, not explicit env.
    let mut start = sb.command();
    start
        .env_remove("TEAROOM_SERVICE_DIR")
        .env_remove("HC_SOCKET")
        .env("HC_SESSION", "d");
    let output = start.args(["service", "start"]).output().unwrap();
    assert!(
        output.status.success(),
        "derived service failed to start:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let mut show = sb.command();
    show.env_remove("TEAROOM_SERVICE_DIR")
        .env_remove("HC_SOCKET")
        .env("HC_SESSION", "d");
    let recipe = json(
        &show
            .args(["project", "show", "--project", &project])
            .output()
            .unwrap(),
    )["joinRecipe"]
        .as_str()
        .unwrap()
        .to_owned();
    let exports: Vec<&str> = recipe
        .lines()
        .filter(|line| line.starts_with("export "))
        .collect();
    assert!(
        exports
            .iter()
            .any(|line| line.contains("export TEAROOM_SERVICE_DIR=")
                && line.contains("/state/tearoom")),
        "the recipe must carry the derived service directory: {recipe}"
    );
    assert!(
        exports
            .iter()
            .any(|line| line.contains("export HC_SOCKET=") && line.contains("/herdr-core/d.sock")),
        "the recipe must carry the derived hc socket: {recipe}"
    );

    let external = sb._temp.path().join("derived-external");
    let home = sb._temp.path().join("derived-external-home");
    fs::create_dir_all(&external).unwrap();
    fs::create_dir_all(&home).unwrap();
    let script = format!(
        "set -e\n{}\ntearoom service status > status.json\ntearoom project show --project '#1' > project.json\n",
        exports.join("\n")
    );
    let done = Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .current_dir(&external)
        .env_clear()
        .env(
            "PATH",
            format!(
                "{}:/usr/bin:/bin",
                Path::new(BIN).parent().unwrap().display()
            ),
        )
        .env("HOME", &home)
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "the copied recipe failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&done.stdout),
        String::from_utf8_lossy(&done.stderr)
    );
    let status: Value =
        serde_json::from_str(&fs::read_to_string(external.join("status.json")).unwrap()).unwrap();
    assert_eq!(
        status["running"], true,
        "copied recipe service status: {status}"
    );
    let shown: Value =
        serde_json::from_str(&fs::read_to_string(external.join("project.json")).unwrap()).unwrap();
    assert_eq!(shown["id"], project, "copied recipe reached the workspace");

    // The fixture Drop guard owns the explicit-address service. Clean up the
    // derived-address service and hc core started by this case as well.
    let mut stop = sb.command();
    stop.env_remove("TEAROOM_SERVICE_DIR")
        .env_remove("HC_SOCKET")
        .env("HC_SESSION", "d");
    let _ = stop.args(["service", "stop"]).output();
    let mut stop_hc = sb.command();
    stop_hc
        .env_remove("TEAROOM_SERVICE_DIR")
        .env_remove("HC_SOCKET")
        .env("HC_SESSION", "d");
    let _ = stop_hc.args(["hc", "server", "stop", "--json"]).output();
}
