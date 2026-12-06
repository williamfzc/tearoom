//! S2, S4, and S10 across several Bots and Projects: `--to`-only addressing,
//! one isolated session per (Project, Bot), and one Plan per Bot
//! (docs/domain/user-stories.md).

use super::*;

#[test]
#[ignore = "starts an isolated service and hc"]
fn an_addressed_message_wakes_only_that_bots_session_in_a_two_bot_project() {
    let sb = ServiceSandbox::new();
    let pm = sb.bot("pm", "mark");
    let arch = sb.bot("arch", "mark");
    let project = sb.project_with("Build", &[&pm, &arch]);
    let files = sb.files_dir(&project);

    let seq = sb.send_to(&project, "@pm", "Start the build");
    sb.wait_for(
        "the addressed Bot drained its inbox and left its marker",
        || {
            sb.bot_live(&project, &pm)
                && sb.inbox(&project, &pm, false).is_empty()
                && files.join(format!("ran-{pm}")).exists()
        },
    );
    let marker: Value =
        serde_json::from_str(&fs::read_to_string(files.join(format!("ran-{pm}"))).unwrap())
            .unwrap();
    assert_eq!(marker["actor"], pm.as_str(), "{marker}");
    assert_eq!(marker["project"], project.as_str(), "{marker}");
    assert_eq!(marker["files"], files.display().to_string(), "{marker}");
    let items = sb.inbox(&project, &pm, true);
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(
        items[0]["source_key"],
        format!("msg:{project}:{seq}"),
        "{items:?}"
    );
    assert!(!items[0]["acked_at"].is_null(), "{items:?}");

    sb.hold_absent("the unaddressed member never woke", || {
        !sb.inbox(&project, &arch, true).is_empty() || sb.bot_live(&project, &arch)
    });
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn a_message_that_merely_names_a_bot_wakes_nobody_in_a_multi_bot_project() {
    let sb = ServiceSandbox::new();
    let pm = sb.bot("pm", "mark");
    let arch = sb.bot("arch", "mark");
    let project = sb.project_with("Build", &[&pm, &arch]);
    // The pump is already running, so "no panel appears" is an observed
    // scheduling outcome, not the absence of a scheduler. Names are never
    // parsed out of message text: mentions come only from `--to`
    // (src/cli/project_write.rs), so a plain-text name creates no inbox item
    // and wakes nobody.
    sb.success(&["service", "start"]);
    let text = "pm and arch please review the fixture";
    let record = json(&sb.success(&["project", "send", "--project", &project, "--text", text]));

    let records = jsonl(&sb.success(&["project", "read", "--project", &project]));
    let saved = records
        .iter()
        .find(|r| r["seq"] == record["seq"])
        .unwrap_or_else(|| panic!("Record missing after send: {records:?}"));
    assert_eq!(saved["author"], "owner", "{saved}");
    assert_eq!(saved["content"], serde_json::json!(text), "{saved}");

    sb.hold_absent("a plain-text name woke a Bot", || {
        !sb.inbox(&project, &pm, true).is_empty()
            || !sb.inbox(&project, &arch, true).is_empty()
            || sb.bot_live(&project, &pm)
            || sb.bot_live(&project, &arch)
    });
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn one_bot_on_two_projects_holds_two_distinct_sessions() {
    let sb = ServiceSandbox::new();
    let bot = sb.bot("lead", "mark");
    let alpha = sb.project_with("Alpha", &[&bot]);
    let beta = sb.project_with("Beta", &[&bot]);
    let alpha_files = sb.files_dir(&alpha);
    let alpha_panel = tearoom::collab::panel_name(&sb.home, &alpha, &bot).unwrap();
    let beta_panel = tearoom::collab::panel_name(&sb.home, &beta, &bot).unwrap();
    assert_ne!(
        alpha_panel, beta_panel,
        "sessions are named per (Project, Bot)"
    );

    let marker_path = alpha_files.join(format!("ran-{bot}"));
    sb.send_to(&alpha, "@lead", "Start Alpha");
    sb.wait_for("only Alpha's session ran", || {
        sb.bot_live(&alpha, &bot)
            && sb.inbox(&alpha, &bot, false).is_empty()
            && marker_path.exists()
    });
    let marker: Value = serde_json::from_str(&fs::read_to_string(&marker_path).unwrap()).unwrap();
    assert_eq!(marker["project"], alpha.as_str(), "{marker}");
    assert_eq!(
        marker["files"],
        alpha_files.display().to_string(),
        "{marker}"
    );
    let first_pid = marker["pid"].as_u64().unwrap();
    sb.hold_absent("Beta's session never started", || {
        !sb.inbox(&beta, &bot, true).is_empty() || sb.bot_live(&beta, &bot)
    });

    // A second message to the same idle (Project, Bot) reuses that one
    // session: the same process takes the next turn and no duplicate panel
    // is launched for the panel name.
    sb.wait_for("Alpha's session went idle after its turn", || {
        sb.terminals().iter().any(|terminal| {
            terminal["name"] == alpha_panel.as_str()
                && terminal["state"] == "live"
                && tearoom::collab::terminal_report(terminal).state == Some("idle")
        })
    });
    sb.send_to(&alpha, "@lead", "Continue Alpha");
    sb.wait_for("the same session took the second turn", || {
        fs::read_to_string(alpha_files.join("batches"))
            .map(|batches| batches.lines().count() == 2)
            .unwrap_or(false)
            && sb.inbox(&alpha, &bot, false).is_empty()
    });
    let marker: Value = serde_json::from_str(&fs::read_to_string(&marker_path).unwrap()).unwrap();
    assert_eq!(
        marker["pid"].as_u64(),
        Some(first_pid),
        "a second session was launched instead of reusing the idle one"
    );
    let live = sb
        .terminals()
        .iter()
        .filter(|terminal| terminal["name"] == alpha_panel.as_str() && terminal["state"] == "live")
        .count();
    assert_eq!(live, 1, "duplicate live terminal for {alpha_panel}");
    let beta_files = sb.files_dir(&beta);
    let beta_marker = beta_files.join(format!("ran-{bot}"));
    sb.send_to(&beta, "@lead", "Start Beta");
    sb.wait_for("Beta drained its own inbox in a separate session", || {
        sb.bot_live(&beta, &bot) && sb.inbox(&beta, &bot, false).is_empty() && beta_marker.exists()
    });
    let marker: Value = serde_json::from_str(&fs::read_to_string(beta_marker).unwrap()).unwrap();
    assert_eq!(marker["actor"], bot.as_str());
    assert_eq!(marker["project"], beta.as_str());
    assert_eq!(marker["files"], beta_files.display().to_string());
    assert_ne!(marker["pid"].as_u64().unwrap(), first_pid);
    assert!(sb.bot_live(&alpha, &bot), "Beta replaced Alpha's session");
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn each_bot_keeps_its_own_plan_in_a_two_bot_project() {
    let sb = ServiceSandbox::new();
    let pm = sb.bot("pm", "own-plan");
    let arch = sb.bot("arch", "own-plan");
    let project = sb.project_with("Build", &[&pm, &arch]);
    let files = sb.files_dir(&project);

    // A Plan counts as one's own only when its author is the reading Bot or
    // the owner (S10), so the peer woken below finds no Plan of its own.
    fn plan_records(records: &[Value]) -> Vec<Value> {
        records
            .iter()
            .filter(|r| {
                r["content"]
                    .as_str()
                    .is_some_and(|text| text.starts_with("## Plan\n"))
            })
            .cloned()
            .collect()
    }

    sb.send_to(&project, "@pm", "Plan the migration");
    sb.wait_for("the author Bot saved its Plan", || {
        files.join(format!("planned-{pm}")).exists() && sb.inbox(&project, &pm, false).is_empty()
    });
    let before = plan_records(&jsonl(&sb.success(&[
        "project",
        "read",
        "--project",
        &project,
    ])));
    assert_eq!(before.len(), 1, "{before:?}");
    assert_eq!(before[0]["author"], pm.as_str(), "{before:?}");

    sb.send_to(&project, "@arch", "Plan your shard");
    sb.wait_for("the peer started a Plan of its own", || {
        files.join(format!("planned-{arch}")).exists()
            && sb.inbox(&project, &arch, false).is_empty()
    });
    let after = plan_records(&jsonl(&sb.success(&[
        "project",
        "read",
        "--project",
        &project,
    ])));
    assert_eq!(after.len(), 2, "{after:?}");
    assert_eq!(after[0], before[0], "the first Bot's Plan Record changed");
    assert_eq!(after[1]["author"], arch.as_str(), "{after:?}");
    // The negative claim is scoped to the first Bot's own Plan Records: the
    // peer's own Plan appearing is the expected outcome, not a takeover.
    sb.hold_absent("the first Bot's Plan was taken over", || {
        let pm_plans: Vec<Value> = plan_records(&jsonl(&sb.success(&[
            "project",
            "read",
            "--project",
            &project,
        ])))
        .into_iter()
        .filter(|r| r["author"] == pm.as_str())
        .collect();
        let changed = pm_plans != before;
        if changed {
            eprintln!("pm's plans changed: before {before:?}, now {pm_plans:?}");
        }
        changed
    });
}
