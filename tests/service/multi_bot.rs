//! S2, S4, and S10 across several Bots and Projects: `--to`-only addressing,
//! one isolated session per (Project, Bot), and one Plan per Bot
//! (docs/domain/user-stories.md).

use super::*;
use serde_json::json;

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
fn two_bots_can_reciprocally_wake_once_without_an_echo_storm() {
    let sb = ServiceSandbox::new();
    let a = sb.bot("a", "relay-a");
    let b = sb.bot("b", "relay-b");
    let project = sb.project_with("Reciprocal", &[&a, &b]);
    let files = sb.files_dir(&project);

    let owner_seq = sb.send_to(&project, &format!("@{a}"), "Owner to A");
    sb.wait_for("the reciprocal relay completed both hops", || {
        let batches = |bot: &str| {
            fs::read_to_string(files.join(format!("relay-batches-{bot}")))
                .unwrap_or_default()
                .lines()
                .filter_map(|line| serde_json::from_str::<Vec<u64>>(line).ok())
                .collect::<Vec<_>>()
        };
        batches(&a).len() == 2
            && batches(&b).len() == 1
            && sb.inbox(&project, &a, false).is_empty()
            && sb.inbox(&project, &b, false).is_empty()
    });

    let records = jsonl(&sb.success(&["project", "read", "--project", &project]));
    assert_eq!(
        records.len(),
        3,
        "the relay must produce exactly two replies: {records:?}"
    );
    assert_eq!(records[0]["seq"], owner_seq, "{records:?}");
    assert_eq!(records[0]["author"], "owner", "{records:?}");
    assert_eq!(records[0]["content"]["mentions"], json!([a]), "{records:?}");
    assert_eq!(records[1]["author"], a, "{records:?}");
    assert_eq!(records[1]["content"]["mentions"], json!([b]), "{records:?}");
    assert_eq!(records[2]["author"], b, "{records:?}");
    assert_eq!(records[2]["content"]["mentions"], json!([a]), "{records:?}");

    let a_items = sb.inbox(&project, &a, true);
    let b_items = sb.inbox(&project, &b, true);
    assert_eq!(
        a_items
            .iter()
            .map(|item| item["source_key"].clone())
            .collect::<Vec<_>>(),
        vec![
            json!(format!("msg:{project}:{}", records[0]["seq"])),
            json!(format!("msg:{project}:{}", records[2]["seq"])),
        ],
        "A handled only the owner item and B's reply: {a_items:?}"
    );
    assert_eq!(
        b_items
            .iter()
            .map(|item| item["source_key"].clone())
            .collect::<Vec<_>>(),
        vec![json!(format!("msg:{project}:{}", records[1]["seq"]))],
        "B handled only A's item: {b_items:?}"
    );
    assert!(
        a_items.iter().all(|item| !item["acked_at"].is_null()),
        "{a_items:?}"
    );
    assert!(
        b_items.iter().all(|item| !item["acked_at"].is_null()),
        "{b_items:?}"
    );

    sb.hold_absent("the reciprocal replies caused another wake", || {
        jsonl(&sb.success(&["project", "read", "--project", &project])).len() > 3
    });
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn an_owner_answer_clears_the_ask_and_wakes_only_its_author() {
    let sb = ServiceSandbox::new();
    let author = sb.bot("lead", "ask");
    let peer = sb.bot("peer", "ack");
    let project = sb.project_with("Review", &[&author, &peer]);
    let show = || json(&sb.success(&["project", "show", "--project", &project]));

    sb.send_to(&project, "@lead", "Ask for a decision");
    sb.wait_for("Bot opened a decision for the owner", || {
        show()["openAsks"]
            .as_array()
            .is_some_and(|asks| asks.len() == 1)
            && sb.inbox(&project, &author, false).is_empty()
    });
    let open = show();
    let ask = &open["openAsks"][0];
    assert_eq!(ask["author"], author);
    let ask_seq = ask["seq"].as_u64().unwrap().to_string();
    assert_eq!(sb.inbox(&project, &author, true).len(), 1);
    assert!(sb.inbox(&project, &peer, true).is_empty());

    let answer = json(&sb.success(&[
        "project",
        "send",
        "--project",
        &project,
        "--reply-to",
        &ask_seq,
        "--to",
        "@lead",
        "--text",
        "Yes",
    ]));
    sb.wait_for("the asking Bot acknowledged the answer", || {
        let inbox = sb.inbox(&project, &author, true);
        inbox.len() == 2 && !inbox[1]["acked_at"].is_null()
    });
    assert_eq!(show()["openAsks"], json!([]));
    assert_eq!(
        sb.inbox(&project, &author, true)[1]["source_key"],
        format!("msg:{project}:{}", answer["seq"])
    );
    assert!(sb.inbox(&project, &peer, true).is_empty());
    assert!(!sb.bot_live(&project, &peer));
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
