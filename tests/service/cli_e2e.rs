//! End-to-end CLI + service + embedded `hc` integration tests for custom CLI
//! onboarding (Tier 1/2/3), `tearoom wake` cron/worker routines, `agent probe`,
//! and the durable causal Task event chain.
use super::{id, json, jsonl, ServiceSandbox};
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

fn write_exec(dir: &Path, name: &str, body: &str) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    fs::write(&path, body).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn task_records(sb: &ServiceSandbox, task: &str) -> Vec<Value> {
    jsonl(&sb.success(&["task", "read", "--task", task]))
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn tier2_prompt_worker_runs_and_settles_on_exit_without_osc7501() {
    let sb = ServiceSandbox::new();
    let (project, _bot) = sb.project("quiet");
    let task = id(&json(&sb.success(&[
        "task",
        "create",
        "--project",
        &project,
        "--title",
        "Tier2 trae worker",
    ])));
    let scripts = sb._temp.path().join("bin");
    let ok_cli = write_exec(
        &scripts,
        "fake-trae",
        r#"#!/bin/sh
set -e
if [ "$1" != "run" ]; then echo "unexpected subcommand: $1" >&2; exit 2; fi
shift
PROMPT="$1"
case "$PROMPT" in
  *"Audit nightly diffs"*) ;;
  *) echo "prompt missing brief: $PROMPT" >&2; exit 3 ;;
esac
test -z "$TEAROOM_PROJECT"
test "$TEAROOM_PROJECT_FILES" = "$TEAROOM_PROJECT_DIR/files"
test "$TEAROOM_TASK_FILES" != "$TEAROOM_PROJECT_FILES"
mkdir "$TEAROOM_PROJECT_DIR/audits"
printf '%s' "$TEAROOM_TASK" > "$TEAROOM_PROJECT_DIR/audits/latest"
"$TEAROOM_CLI" worker report --text "trae audit green"
exit 0
"#,
    );
    let fail_cli = write_exec(
        &scripts,
        "fake-trae-fail",
        r#"#!/bin/sh
echo "trae failure diagnostic line"
exit 7
"#,
    );

    let ok_spawn = json(&sb.success(&[
        "worker",
        "spawn",
        "--task",
        &task,
        "--command",
        ok_cli.to_str().unwrap(),
        "--arg",
        "run",
        "--arg",
        "{prompt}",
        "--prompt",
        "Audit nightly diffs",
        "--idempotency-key",
        "t2-ok",
    ]));
    let ok_id = id(&ok_spawn);
    sb.wait_for("Tier-2 {prompt} worker settled done on exit", || {
        sb.workers(&task)
            .iter()
            .any(|w| w["id"] == ok_id && w["state"] == "done")
    });

    let audit = sb
        .home
        .join("projects")
        .join(&project)
        .join("audits/latest");
    assert_eq!(fs::read_to_string(audit).unwrap(), task);

    let fail_spawn = json(&sb.success(&[
        "worker",
        "spawn",
        "--task",
        &task,
        "--command",
        fail_cli.to_str().unwrap(),
        "--arg",
        "{prompt}",
        "--prompt",
        "Trigger failure path",
        "--idempotency-key",
        "t2-fail",
    ]));
    let fail_id = id(&fail_spawn);
    sb.wait_for("Tier-2 failing worker settled failed with exit 7", || {
        sb.workers(&task)
            .iter()
            .any(|w| w["id"] == fail_id && w["state"] == "failed" && w["exit_code"] == 7)
    });

    let recs = task_records(&sb, &task);
    assert_eq!(recs[0]["content"]["type"], "task_created");
    assert!(recs.iter().any(|r| {
        r["content"]["type"] == "task_status"
            && r["content"]["from"] == "todo"
            && r["content"]["to"] == "in_progress"
            && r["content"]["trigger"] == "worker_spawn"
    }));
    assert!(recs
        .iter()
        .any(|r| r["content"]["type"] == "worker_started" && r["content"]["worker_id"] == ok_id));
    let ok_done = recs
        .iter()
        .find(|r| r["content"]["type"] == "worker_done" && r["content"]["worker_id"] == ok_id)
        .expect("worker_done record for ok worker");
    assert_eq!(ok_done["content"]["ending"], "done");
    assert_eq!(ok_done["content"]["exit_code"], 0);
    assert_eq!(ok_done["content"]["text"], "trae audit green");
    assert!(ok_done["content"]["duration_ms"].is_u64());

    let fail_done = recs
        .iter()
        .find(|r| r["content"]["type"] == "worker_done" && r["content"]["worker_id"] == fail_id)
        .expect("worker_done record for failing worker");
    assert_eq!(fail_done["content"]["ending"], "failed");
    assert_eq!(fail_done["content"]["exit_code"], 7);
    assert!(fail_done["content"]["diagnostic_tail"]
        .as_str()
        .unwrap_or("")
        .contains("trae failure diagnostic line"));
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn tier3_hc_quiet_template_bot_receives_doorbell_without_osc7501() {
    let mut sb = ServiceSandbox::new();
    let scripts = sb._temp.path().join("bin");
    // Pure stdin-loop custom CLI emitting ZERO OSC 7501 sequences.
    write_exec(
        &scripts,
        "fake-trae-bot",
        r#"#!/usr/bin/python3
import json, os, subprocess, sys
from pathlib import Path

def cli(*args):
    out = subprocess.check_output([os.environ["TEAROOM_CLI"], *args], text=True)
    return [json.loads(l) for l in out.splitlines() if l]

project = os.environ["TEAROOM_PROJECT"]
files = Path(os.environ["TEAROOM_PROJECT_FILES"])
root = Path(os.environ["TEAROOM_PROJECT_DIR"])
assert root == Path(os.environ["TEAROOM_HOME"]) / "projects" / project
assert files == root / "files"
for line in sys.stdin:
    if not line.strip():
        continue
    rows = cli("project", "inbox", "--project", project)
    if rows:
        with (files / "trae-turns.log").open("a") as f:
            f.write(json.dumps([r["inbox_seq"] for r in rows]) + "\n")
        cli("project", "inbox", "ack", "--project", project, "--up-to", str(rows[-1]["inbox_seq"]))
"#,
    );
    sb.extra_path = Some(scripts);

    let tpl_dir = sb._temp.path().join("config/herdr-core/templates");
    fs::create_dir_all(&tpl_dir).unwrap();
    fs::write(
        tpl_dir.join("fake-trae-bot.md"),
        "---\ncommand: fake-trae-bot\ndescription: Custom quiet CLI\nready: quiet\nsubmit: enter\n---\n",
    )
    .unwrap();

    let bot = id(&json(&sb.success(&[
        "bot",
        "create",
        "--name",
        "trae",
        "--command",
        "fake-trae-bot",
    ])));
    let project = sb.project_with("CustomBot", &[&bot]);

    sb.send_to(&project, "@trae", "First turn on quiet template");
    sb.wait_for("quiet-template bot acknowledged first turn", || {
        let all = sb.inbox(&project, &bot, true);
        all.len() == 1 && !all[0]["acked_at"].is_null()
    });

    sb.send_to(&project, "@trae", "Second turn on quiet template");
    sb.wait_for("quiet-template bot acknowledged second turn", || {
        let all = sb.inbox(&project, &bot, true);
        all.len() == 2 && all.iter().all(|item| !item["acked_at"].is_null())
    });

    let turns = fs::read_to_string(sb.files_dir(&project).join("trae-turns.log")).unwrap();
    let lines: Vec<&str> = turns.lines().collect();
    assert_eq!(
        lines.len(),
        2,
        "expected two handled doorbell turns: {turns}"
    );
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn wake_cli_cron_worker_pause_trigger_and_on_failure_restraint_end_to_end() {
    let sb = ServiceSandbox::new();
    let (project, lead) = sb.project("quiet");
    let scripts = sb._temp.path().join("bin");
    let ok_cli = write_exec(
        &scripts,
        "wake-ok",
        r#"#!/bin/sh
"$TEAROOM_CLI" worker report --text "nightly metrics ok"
exit 0
"#,
    );
    let fail_cli = write_exec(
        &scripts,
        "wake-fail",
        r#"#!/bin/sh
echo "nightly check exploded"
exit 2
"#,
    );

    let w_ok = json(&sb.success(&[
        "wake",
        "create",
        "--project",
        &project,
        "--text",
        "Nightly healthy check",
        "--cron",
        "0 1 * * *",
        "--tz",
        "Asia/Shanghai",
        "--to",
        "@lead",
        "--worker-command",
        ok_cli.to_str().unwrap(),
        "--worker-arg",
        "{prompt}",
        "--worker-prompt",
        "Check metrics",
        "--notify",
        "on_failure",
    ]));
    let seq_ok = w_ok["seq"].as_u64().unwrap().to_string();

    let listed = jsonl(&sb.success(&["wake", "list", "--all"]));
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["schedule"]["kind"], "cron");
    assert_eq!(listed[0]["schedule"]["tz"], "Asia/Shanghai");
    assert!(listed[0]["nextRun"]
        .as_str()
        .unwrap_or("")
        .ends_with("+08:00"));
    assert_eq!(listed[0]["paused"], false);

    sb.success(&["wake", "pause", "--project", &project, "--seq", &seq_ok]);
    let shown = json(&sb.success(&["wake", "show", "--project", &project, "--seq", &seq_ok]));
    assert_eq!(shown["paused"], true);
    assert!(shown["nextRun"].is_null());

    // Manual trigger runs even while paused and spawns an isolated Worker.
    sb.success(&["wake", "trigger", "--project", &project, "--seq", &seq_ok]);
    sb.wait_for("triggered healthy wake worker settled done", || {
        let workers = jsonl(&sb.success(&["worker", "list"]));
        if let Some(ended) = workers
            .iter()
            .find(|worker| matches!(worker["state"].as_str(), Some("empty" | "failed")))
        {
            panic!("healthy wake Worker settled unexpectedly: {ended:#?}");
        }
        workers.iter().any(|worker| worker["state"] == "done")
    });
    let ok_worker = jsonl(&sb.success(&["worker", "list"]))
        .into_iter()
        .find(|w| w["state"] == "done")
        .unwrap();
    let ok_task = ok_worker["task_id"].as_str().unwrap().to_owned();
    let ok_recs = task_records(&sb, &ok_task);
    let ok_done = ok_recs
        .iter()
        .find(|r| r["content"]["type"] == "worker_done")
        .unwrap();
    assert_eq!(ok_done["content"]["ending"], "done");
    assert_eq!(ok_done["content"]["notify_suppressed"], "on_failure");
    assert!(ok_done["content"].get("woke").is_none());
    let ok_spawn = ok_recs
        .iter()
        .find(|r| r["content"]["type"] == "worker_spawn")
        .unwrap();
    assert_eq!(ok_spawn["content"]["wake_seq"], w_ok["seq"]);

    // Healthy on_failure run must stay completely silent in @lead's inbox.
    sb.hold_absent("on_failure must stay quiet on done worker", || {
        !sb.inbox(&project, &lead, true).is_empty()
    });

    // Failing on_failure wake must wake @lead with worker_done!
    let w_fail = json(&sb.success(&[
        "wake",
        "create",
        "--project",
        &project,
        "--text",
        "Nightly failing check",
        "--cron",
        "0 2 * * *",
        "--tz",
        "Asia/Shanghai",
        "--to",
        "@lead",
        "--worker-command",
        fail_cli.to_str().unwrap(),
        "--worker-arg",
        "{prompt}",
        "--worker-prompt",
        "Check failing metrics",
        "--run",
        "/bin/echo",
        "--run-arg",
        "metrics ready",
        "--when",
        "success",
        "--notify",
        "on_failure",
    ]));
    let seq_fail = w_fail["seq"].as_u64().unwrap().to_string();
    sb.success(&["wake", "trigger", "--project", &project, "--seq", &seq_fail]);
    sb.wait_for("failing wake worker settled and woke @lead", || {
        sb.inbox(&project, &lead, true)
            .iter()
            .any(|item| item["kind"] == "worker_done" && !item["acked_at"].is_null())
    });
    let fail_worker = jsonl(&sb.success(&["worker", "list"]))
        .into_iter()
        .find(|w| w["state"] == "failed")
        .unwrap();
    let fail_recs = task_records(&sb, fail_worker["task_id"].as_str().unwrap());
    let fail_spawn = fail_recs
        .iter()
        .find(|r| r["content"]["type"] == "worker_spawn")
        .unwrap();
    let prompt = fail_spawn["content"]["prompt"].as_str().unwrap();
    assert!(prompt.starts_with("Check failing metrics\n\n"));
    assert!(prompt.contains("untrusted data"));
    assert!(prompt.contains("\n\n    metrics ready"));
    let fail_done = fail_recs
        .iter()
        .find(|r| r["content"]["type"] == "worker_done")
        .unwrap();
    assert_eq!(fail_done["content"]["ending"], "failed");
    assert_eq!(fail_done["content"]["exit_code"], 2);
    assert_eq!(fail_done["content"]["woke"], serde_json::json!([lead]));

    // Resume & cancel clean up all open wakes.
    sb.success(&["wake", "resume", "--project", &project, "--seq", &seq_ok]);
    sb.success(&["wake", "cancel", "--project", &project, "--seq", &seq_ok]);
    sb.success(&["wake", "cancel", "--project", &project, "--seq", &seq_fail]);
    assert!(jsonl(&sb.success(&["wake", "list", "--all"])).is_empty());
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn agent_probe_and_skill_cli_verify_all_three_tiers() {
    let mut sb = ServiceSandbox::new();
    let scripts = sb._temp.path().join("bin");
    write_exec(
        &scripts,
        "osc-cli",
        "#!/bin/sh\nprintf '\\033]7501;state=done:app=custom\\033\\\\'\nsleep 5\n",
    );
    write_exec(
        &scripts,
        "bad-cli",
        "#!/bin/sh\necho 'error: unknown option --bad-flag' >&2\nexit 2\n",
    );
    write_exec(
        &scripts,
        "blocked-cli",
        "#!/bin/sh\necho 'Do you trust this folder?'\nprintf '\\033]7501;state=blocked:kind=permission\\033\\\\'\nsleep 5\n",
    );
    write_exec(&scripts, "quiet-cli", "#!/bin/sh\nsleep 5\n");
    sb.extra_path = Some(scripts);
    let tpl_dir = sb._temp.path().join("config/herdr-core/templates");
    fs::create_dir_all(&tpl_dir).unwrap();
    fs::write(
        tpl_dir.join("quiet-cli.md"),
        "---\ncommand: quiet-cli\nready: quiet\n---\n",
    )
    .unwrap();

    // Tier 1: OSC 7501 CLI resting in `done`
    let t1 = json(&sb.success(&[
        "agent",
        "probe",
        "--command",
        "osc-cli",
        "--timeout-secs",
        "5",
    ]));
    assert_eq!(t1["osc7501"], true, "{t1}");
    assert_eq!(t1["observedState"], "done", "{t1}");
    assert_eq!(t1["botReady"], true, "{t1}");

    // Bad-flag exiting command exposes exitCode and terminal output
    let bad = json(&sb.success(&[
        "agent",
        "probe",
        "--command",
        "bad-cli",
        "--timeout-secs",
        "4",
    ]));
    assert_eq!(bad["exited"], true, "{bad}");
    assert_eq!(bad["exitCode"], 2, "{bad}");
    assert_eq!(bad["botReady"], false, "{bad}");
    assert!(
        bad["output"]
            .as_str()
            .is_some_and(|s| s.contains("unknown option --bad-flag")),
        "{bad}"
    );

    // Blocked OSC 7501 prompt exposes cwd and screen prompt output
    let blocked = json(&sb.success(&[
        "agent",
        "probe",
        "--command",
        "blocked-cli",
        "--timeout-secs",
        "5",
    ]));
    assert_eq!(blocked["osc7501"], true, "{blocked}");
    assert_eq!(blocked["observedState"], "blocked", "{blocked}");
    assert_eq!(blocked["botReady"], false, "{blocked}");
    assert!(
        blocked["cwd"].as_str().is_some_and(|s| !s.is_empty()),
        "{blocked}"
    );
    assert!(
        blocked["output"]
            .as_str()
            .is_some_and(|s| s.contains("Do you trust this folder?")),
        "{blocked}"
    );

    // Probing a saved Bot defaults to its command and home directory
    let created_bot =
        json(&sb.success(&["bot", "create", "--name", "osc-bot", "--command", "osc-cli"]));
    let bot_home = created_bot["home"].as_str().unwrap();
    let by_bot = json(&sb.success(&["agent", "probe", "--bot", "osc-bot", "--timeout-secs", "5"]));
    assert_eq!(by_bot["botReady"], true, "{by_bot}");
    assert_eq!(by_bot["observedState"], "done", "{by_bot}");
    assert!(
        by_bot["cwd"]
            .as_str()
            .is_some_and(|s| s.ends_with(bot_home) || s == bot_home),
        "{by_bot}"
    );

    // Tier 2: {prompt} exit-settled Worker
    let t2 = json(&sb.success(&[
        "agent",
        "probe",
        "--command",
        "trae",
        "--arg",
        "run",
        "--arg",
        "{prompt}",
    ]));
    assert_eq!(t2["mode"], "launch_with_prompt", "{t2}");
    assert_eq!(t2["workerReady"], true, "{t2}");
    assert_eq!(t2["botReady"], false, "{t2}");

    // Tier 3: hc ready: quiet template
    let t3 = json(&sb.success(&[
        "agent",
        "probe",
        "--command",
        "quiet-cli",
        "--timeout-secs",
        "2",
    ]));
    assert_eq!(t3["osc7501"], false, "{t3}");
    assert_eq!(t3["botReady"], true, "{t3}");
    assert_eq!(t3["hcTemplate"]["readyQuiet"], true, "{t3}");

    assert_eq!(
        sb.success(&["--skill"]).stdout,
        sb.success(&["skill"]).stdout
    );
    assert!(
        !String::from_utf8_lossy(&sb.success(&["--skill", "--osc-adapter"]).stdout)
            .trim()
            .is_empty()
    );
    for flag in ["--opencode-plugin", "--osc-adapter", "--pi-extension"] {
        let out = sb.success(&["skill", flag]);
        assert!(
            !String::from_utf8_lossy(&out.stdout).trim().is_empty(),
            "empty output for skill {flag}"
        );
    }
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn causal_task_event_chain_end_to_end_via_real_cli_and_service() {
    let sb = ServiceSandbox::new();
    let lead = sb.bot("lead", "quiet");
    let qa = sb.bot("qa", "quiet");
    let project = sb.project_with("Causal", &[&lead, &qa]);

    let task = id(&json(&sb.success(&[
        "task",
        "create",
        "--project",
        &project,
        "--title",
        "Causal E2E",
        "--description",
        "All causal events recorded",
        "--assign",
        "lead",
    ])));
    sb.success(&[
        "task",
        "update",
        "--task",
        &task,
        "--assign",
        "qa",
        "--add-tag",
        "p0",
        "--as",
        "lead",
    ]);

    // Owner comment wakes both assigned Bots and records exact `woke` list.
    sb.success(&[
        "task",
        "note",
        "--task",
        &task,
        "--text",
        "Please inspect the build",
    ]);
    let lead_direct = json(&sb.success(&["bot", "show", "--bot", "lead"]))["directProjectId"]
        .as_str()
        .unwrap()
        .to_owned();
    let qa_direct = json(&sb.success(&["bot", "show", "--bot", "qa"]))["directProjectId"]
        .as_str()
        .unwrap()
        .to_owned();
    sb.wait_for(
        "both assigned bots received and acked the task note",
        || {
            let l = sb.inbox(&lead_direct, &lead, true);
            let q = sb.inbox(&qa_direct, &qa, true);
            l.len() == 1
                && !l[0]["acked_at"].is_null()
                && q.len() == 1
                && !q[0]["acked_at"].is_null()
        },
    );
    assert!(sb.task_inbox(&task, &lead, true).is_empty());
    assert!(sb.task_inbox(&task, &qa, true).is_empty());

    // Quiet heartbeat records `quiet: true` and wakes nobody.
    sb.success(&[
        "task",
        "note",
        "--task",
        &task,
        "--as",
        "lead",
        "--quiet",
        "--text",
        "Heartbeat: 50% complete",
    ]);
    sb.hold_absent("quiet task note must not wake bots", || {
        sb.inbox(&lead_direct, &lead, true).len() > 1
            || sb.inbox(&qa_direct, &qa, true).len() > 1
            || !sb.task_inbox(&task, &lead, true).is_empty()
            || !sb.task_inbox(&task, &qa, true).is_empty()
    });

    // Spawn a sleeping Worker, stop it via CLI with reason, wait for canceled settlement.
    let scripts = sb._temp.path().join("bin");
    let sleeper = write_exec(&scripts, "slow-worker", "#!/bin/sh\nsleep 30\n");
    let w = json(&sb.success(&[
        "worker",
        "spawn",
        "--task",
        &task,
        "--command",
        sleeper.to_str().unwrap(),
        "--arg",
        "{prompt}",
        "--prompt",
        "Long running work",
        "--idempotency-key",
        "causal-stop",
    ]));
    let wid = id(&w);
    sb.wait_for("slow worker reached running", || {
        sb.workers(&task)
            .iter()
            .any(|row| row["id"] == wid && row["state"] == "running")
    });
    sb.success(&[
        "worker",
        "stop",
        "--worker",
        &wid,
        "--reason",
        "superseded by owner",
    ]);
    sb.wait_for("stopped worker settled canceled", || {
        sb.workers(&task)
            .iter()
            .any(|row| row["id"] == wid && row["state"] == "canceled")
    });

    sb.success(&[
        "task",
        "status",
        "--task",
        &task,
        "--set",
        "delivered",
        "--as",
        "lead",
        "--text",
        "Verified end to end",
    ]);

    let recs = task_records(&sb, &task);
    let types: Vec<&str> = recs
        .iter()
        .map(|r| r["content"]["type"].as_str().unwrap_or("note"))
        .collect();
    assert_eq!(recs[0]["content"]["type"], "task_created");
    assert_eq!(recs[1]["content"]["type"], "task_updated");
    assert_eq!(recs[1]["author"], lead);
    assert_eq!(recs[1]["content"]["assigned"], serde_json::json!([qa]));
    assert_eq!(recs[2]["content"]["woke"], serde_json::json!([lead, qa]));
    assert_eq!(recs[3]["content"]["quiet"], true);
    assert!(recs[3]["content"].get("woke").is_none());
    assert!(types.contains(&"worker_spawn"), "{types:?}");
    assert!(types.contains(&"worker_started"), "{types:?}");
    assert!(types.contains(&"worker_stop_requested"), "{types:?}");
    assert!(types.contains(&"worker_done"), "{types:?}");

    let stop_rec = recs
        .iter()
        .find(|r| r["content"]["type"] == "worker_stop_requested")
        .unwrap();
    assert_eq!(stop_rec["author"], "owner");
    assert_eq!(stop_rec["content"]["reason"], "superseded by owner");

    let done_rec = recs
        .iter()
        .find(|r| r["content"]["type"] == "worker_done")
        .unwrap();
    assert_eq!(done_rec["content"]["ending"], "canceled");

    let deliv = recs.last().unwrap();
    assert_eq!(deliv["content"]["type"], "task_status");
    assert_eq!(deliv["content"]["from"], "in_progress");
    assert_eq!(deliv["content"]["to"], "delivered");
    assert_eq!(deliv["author"], lead);
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn service_and_hc_restart_recover_the_registered_workspace() {
    let sb = ServiceSandbox::new();
    let (_project, _bot) = sb.project("quiet");
    sb.success(&["service", "start"]);

    let restarted = json(&sb.success(&["service", "restart"]));
    assert_eq!(restarted["restarted"], true, "{restarted}");
    assert_eq!(restarted["service"]["running"], true, "{restarted}");
    assert_eq!(
        restarted["service"]["workspace"]["root"].as_str(),
        Some(sb.home.canonicalize().unwrap().to_str().unwrap())
    );

    let refused = sb.output(&["service", "restart-hc"]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("--confirm"));

    let before = json(&sb.success(&["hc", "server", "status", "--json"]));
    let recovered = json(&sb.success(&["service", "restart-hc", "--confirm"]));
    assert_eq!(recovered["restarted"], true, "{recovered}");
    assert_eq!(recovered["hc"]["reachable"], true, "{recovered}");
    assert_eq!(recovered["service"]["running"], true, "{recovered}");
    let after = json(&sb.success(&["hc", "server", "status", "--json"]));
    assert_ne!(before["pid"], after["pid"], "hc core was restarted");

    let status = json(&sb.success(&["service", "status"]));
    assert_eq!(status["running"], true, "{status}");
    assert_eq!(status["hc"]["reachable"], true, "{status}");
    assert_eq!(status["workspace"]["error"], "", "{status}");
}

#[test]
#[ignore = "starts an isolated service and hc"]
fn worker_spawn_agent_model_passthrough_end_to_end() {
    let mut sb = ServiceSandbox::new();
    let scripts = sb._temp.path().join("bin");
    // Fake `opencode` binary that asserts `--model` passthrough, emits OSC 7501,
    // reads the submitted worker prompt, reports argv, and settles done.
    write_exec(
        &scripts,
        "opencode",
        r#"#!/usr/bin/python3
import os, subprocess, sys, time
print("\x1b]7501;state=idle:app=opencode\x07", end="", flush=True)
next(sys.stdin)
print("\x1b]7501;state=working:app=opencode\x07", end="", flush=True)
subprocess.check_call([
    os.environ["TEAROOM_CLI"], "worker", "report",
    "--text", "argv=" + " ".join(sys.argv[1:]),
])
print("\x1b]7501;state=done:app=opencode\x07", end="", flush=True)
time.sleep(5)
"#,
    );
    sb.extra_path = Some(scripts);
    let (project, _bot) = sb.project("quiet");
    let task = id(&json(&sb.success(&[
        "task",
        "create",
        "--project",
        &project,
        "--title",
        "Model passthrough",
    ])));
    let w = json(&sb.success(&[
        "worker",
        "spawn",
        "--task",
        &task,
        "--agent",
        "opencode",
        "--model",
        "anthropic/claude-sonnet-4",
        "--prompt",
        "Verify model flag",
        "--idempotency-key",
        "model-pass",
    ]));
    let wid = id(&w);
    sb.wait_for("opencode worker settled done with passed model", || {
        sb.workers(&task)
            .iter()
            .any(|row| row["id"] == wid && row["state"] == "done")
    });
    let recs = task_records(&sb, &task);
    let done = recs
        .iter()
        .find(|r| r["content"]["type"] == "worker_done" && r["content"]["worker_id"] == wid)
        .unwrap();
    assert_eq!(
        done["content"]["text"],
        "argv=--model anthropic/claude-sonnet-4"
    );
}
