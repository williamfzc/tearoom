//! Hold an actual hc launch reply across a service crash and verify recovery.

use super::*;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc;

#[test]
#[ignore = "starts an isolated service and blocks a real hc RPC reply"]
fn worker_launch_intent_survives_a_service_killed_before_hc_reply() {
    let sb = ServiceSandbox::new();
    let (project, _) = sb.project("ack");
    let task = sb.task(&project, "Recover a launch intent");
    sb.success(&["hc", "ls", "--json"]);

    let relay_path = sb.runtime.join("relay.sock");
    let listener = UnixListener::bind(&relay_path).unwrap();
    listener.set_nonblocking(true).unwrap();
    let hc_path = sb.runtime.join("hc.sock");
    let (launched_tx, launched_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let relay = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            assert!(
                Instant::now() < deadline,
                "Worker launch did not pass through relay"
            );
            let mut remote = match listener.accept() {
                Ok((remote, _)) => remote,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                }
                Err(e) => panic!("relay accept: {e}"),
            };
            remote.set_nonblocking(false).unwrap();
            remote
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = String::new();
            BufReader::new(&mut remote).read_line(&mut request).unwrap();
            if request.is_empty() {
                continue;
            }
            let request_json: Value = serde_json::from_str(&request).unwrap();
            let mut core = UnixStream::connect(&hc_path).unwrap();
            core.set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            core.write_all(request.as_bytes()).unwrap();
            let mut reply = String::new();
            let mut core = BufReader::new(core);
            core.read_line(&mut reply).unwrap();
            if request_json["method"] == "terminal.run"
                && request_json["params"]["labels"]["tearoom.worker"].is_string()
            {
                let reply_json: Value = serde_json::from_str(&reply).unwrap();
                assert!(reply_json["result"]["address"].is_string(), "{reply_json}");
                launched_tx
                    .send(reply_json["result"]["address"].clone())
                    .unwrap();
                release_rx.recv_timeout(Duration::from_secs(8)).unwrap();
                break;
            }
            remote.write_all(reply.as_bytes()).unwrap();
            if request_json["method"] == "events.subscribe" {
                std::thread::spawn(move || {
                    let _ = std::io::copy(&mut core, &mut remote);
                });
            }
        }
    });

    let with_relay = |args: &[&str]| {
        let output = sb
            .command()
            .env("HC_SOCKET", &relay_path)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output
    };
    let worker_out = sb
        .command()
        .env("TEAROOM_HC_AUTOSTART", "0")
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
            "Run this operation once",
            "--idempotency-key",
            "launch-once",
        ])
        .output()
        .unwrap();
    assert!(
        worker_out.status.success(),
        "{}",
        String::from_utf8_lossy(&worker_out.stderr)
    );
    let worker = id(&json(&worker_out));
    with_relay(&["service", "start"]);
    let state: Value = serde_json::from_str(
        &fs::read_to_string(sb.service_dir.join("service-state.json")).unwrap(),
    )
    .unwrap();
    let pid = state["pid"]
        .as_u64()
        .unwrap_or_else(|| panic!("no pid in {state:?}"))
        .to_string();
    let original_address = launched_rx.recv_timeout(Duration::from_secs(15)).unwrap();
    assert_eq!(sb.workers(&task)[0]["state"], "launching");
    assert!(Command::new("/bin/kill")
        .args(["-KILL", &pid])
        .status()
        .unwrap()
        .success());
    release_tx.send(()).unwrap();
    relay.join().unwrap();
    sb.wait_for("original service exited", || {
        json(&sb.success(&["service", "status"]))["running"] == false
    });

    sb.success(&["service", "start"]);
    sb.wait_for("worker settled and terminal cleaned up", || {
        let workers = sb.workers(&task);
        workers
            .first()
            .is_some_and(|worker| worker["state"] == "done" && worker["cleaned_up"] == true)
    });
    let starts = sb.home.join("tasks").join(&task).join("files/started");
    assert_eq!(fs::read_to_string(starts).unwrap(), format!("{worker}\n"));
    let settled = &sb.workers(&task)[0];
    assert_eq!(settled["hc_address"], original_address);
    let records = jsonl(&sb.success(&["task", "read", "--task", &task]));
    let only = |kind: &str| {
        let mut matching = records.iter().filter(|r| r["content"]["type"] == kind);
        let record = matching
            .next()
            .unwrap_or_else(|| panic!("missing {kind}: {records:?}"));
        assert!(matching.next().is_none(), "duplicate {kind}: {records:?}");
        record
    };
    only("worker_spawn");
    let report = only("worker_report");
    assert_eq!(report["content"]["worker_id"], worker);
    assert_eq!(report["content"]["text"], "verified artifact");
    let done = only("worker_done");
    assert_eq!(done["content"]["result_seq"], report["seq"]);
    assert_eq!(done["content"]["text"], "verified artifact");
}

#[test]
#[ignore = "starts an isolated service and kills hc mid-flight"]
fn hc_crash_auto_recovers_service_reconciles_worker_and_delivers_mail() {
    let sb = ServiceSandbox::new();
    let (project, bot) = sb.project("mark");
    let task = sb.task(&project, "Survive hc crash");
    sb.success(&[
        "worker",
        "spawn",
        "--task",
        &task,
        "--command",
        "/usr/bin/python3",
        "--arg",
        AGENT,
        "--arg",
        "worker-recovery-first",
        "--arg",
        BIN,
        "--prompt",
        "Hold until released",
        "--idempotency-key",
        "hc-crash-w1",
    ]);
    sb.send_to(&project, "@lead", "Warm up session");
    sb.wait_for("bot session live and worker running", || {
        sb.bot_live(&project, &bot)
            && sb.inbox(&project, &bot, false).is_empty()
            && sb
                .workers(&task)
                .first()
                .is_some_and(|w| w["state"] == "running")
            && sb
                .home
                .join("tasks")
                .join(&task)
                .join("files/started")
                .exists()
    });
    let before_status = json(&sb.success(&["service", "status"]));
    let before_pid = before_status["pid"].as_u64().unwrap();
    let before_hc_pid = before_status["hc"]["status"]["pid"].as_u64().unwrap();
    let mut kill_pids = vec![before_hc_pid.to_string()];
    if let Some(holders) = before_status["hc"]["status"]["holders"].as_array() {
        for holder in holders {
            if let Some(hp) = holder["pid"].as_u64() {
                kill_pids.push(hp.to_string());
            }
        }
    }
    assert_eq!(before_status["hc_recovery"]["state"], "healthy");

    // Crash hc core and its PTY holder(s) with SIGKILL while the detached
    // service, Bot panel, and Worker are live.
    assert!(Command::new("/bin/kill")
        .arg("-KILL")
        .args(&kill_pids)
        .status()
        .unwrap()
        .success());

    // Queue a new message while hc is down (with TEAROOM_HC_AUTOSTART=0 so CLI
    // cannot restart hc itself — only the service's recovery loop can).
    let to = format!("@{bot}");
    let sent = sb
        .command()
        .env("TEAROOM_HC_AUTOSTART", "0")
        .args([
            "project",
            "send",
            "--project",
            &project,
            "--text",
            "Deliver after hc crash",
            "--to",
            &to,
        ])
        .output()
        .unwrap();
    assert!(
        sent.status.success(),
        "project send failed: {}",
        String::from_utf8_lossy(&sent.stderr)
    );

    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let status = json(&sb.success(&["service", "status"]));
        let workers = sb.workers(&task);
        let unread = sb.inbox(&project, &bot, false);
        if status["running"] == true
            && status["hc"]["reachable"] == true
            && status["hc_recovery"]["state"] == "healthy"
            && workers
                .first()
                .is_some_and(|w| w["state"] == "lost" && w["cleaned_up"] == true)
            && unread.is_empty()
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for hc recovery:\nstatus={status}\nworkers={workers:?}\nunread={unread:?}\nall_terms={}\nlog={}",
            sb.success(&["hc", "ls", "--all", "--json"]).stdout.escape_ascii(),
            fs::read_to_string(sb.service_dir.join("service.log")).unwrap_or_default()
        );
        std::thread::sleep(Duration::from_millis(100));
    }

    let after_status = json(&sb.success(&["service", "status"]));
    assert_eq!(after_status["pid"].as_u64(), Some(before_pid));
    assert_ne!(
        after_status["hc"]["status"]["pid"].as_u64(),
        Some(before_hc_pid)
    );
    let boxes = jsonl(&sb.success(&["service", "inbox", "--project", &project]));
    let row = boxes
        .iter()
        .find(|r| r["bot_id"] == bot)
        .expect("bot mailbox row");
    assert_eq!(row["attention"], "", "{row}");
    assert_eq!(row["launch_fails"], 0, "{row}");
    assert_eq!(row["knock_retries"], 0, "{row}");

    sb.success(&["service", "stop"]);
    let stopped_status = json(&sb.success(&["service", "status"]));
    assert_eq!(stopped_status["running"], false);
    assert_eq!(stopped_status["desired_state"], "stopped");
}
