//! `TEAROOM_HC_AUTOSTART=0` as docs/reference/cli.md states it: a call that
//! cannot reach `hc` fails instead of starting a core, so a check or harness
//! that sets it leaves no process behind.

use super::ServiceSandbox;

#[test]
#[ignore = "starts an isolated hc core"]
fn hc_with_autostart_off_fails_and_starts_no_core() {
    let sb = ServiceSandbox::new();
    let socket = sb.runtime.join("hc.sock");
    let listed = sb
        .command()
        .env("TEAROOM_HC_AUTOSTART", "0")
        .args(["hc", "ls", "--json"])
        .output()
        .unwrap();
    assert!(
        !listed.status.success() && !socket.exists(),
        "`hc ls` with autostart off exited with {:?}; a core was left behind: {}\n\
         stdout: {}\nstderr: {}",
        listed.status.code(),
        socket.exists(),
        String::from_utf8_lossy(&listed.stdout),
        String::from_utf8_lossy(&listed.stderr)
    );
    // The switch forbids starts, not calls: with a core already running, the
    // same call goes through, and the sandbox's cleanup stops that core.
    sb.success(&["hc", "ls", "--json"]);
    assert!(socket.exists(), "the explicit start found no core");
    let listed = sb
        .command()
        .env("TEAROOM_HC_AUTOSTART", "0")
        .args(["hc", "ls", "--json"])
        .output()
        .unwrap();
    assert!(
        listed.status.success(),
        "`hc ls` with autostart off failed against a running core: {}",
        String::from_utf8_lossy(&listed.stderr)
    );
}

#[test]
#[ignore = "starts an isolated service and inspects service.log"]
fn service_writes_lifecycle_events_to_service_log() {
    let sb = ServiceSandbox::new();
    let _ = sb.bot("lead", "ack");
    sb.success(&["service", "start"]);
    sb.success(&["service", "stop"]);
    let log = std::fs::read_to_string(sb.service_dir.join("service.log")).unwrap();
    assert!(log.contains("[INFO] service started"), "{log}");
    assert!(log.contains("[INFO] registered workspace"), "{log}");
    assert!(log.contains("[INFO] stop requested"), "{log}");
}

#[test]
#[ignore = "starts an isolated service and replaces its pinned workspace"]
fn service_exits_when_pinned_workspace_is_replaced_and_allows_switching_home() {
    let sb = ServiceSandbox::new();
    let _ = sb.bot("lead", "ack");
    sb.success(&["service", "start"]);

    // Prepare a second valid workspace; while the first is still alive, switching fails.
    let other_home = sb._temp.path().join("other-home");
    let created = sb
        .command()
        .env("TEAROOM_HOME", &other_home)
        .args([
            "bot",
            "create",
            "--name",
            "other",
            "--command",
            "/usr/bin/true",
        ])
        .output()
        .unwrap();
    assert!(
        created.status.success(),
        "bot create in other_home failed: {}",
        String::from_utf8_lossy(&created.stderr)
    );
    let refused = sb
        .command()
        .env("TEAROOM_HOME", &other_home)
        .args(["service", "start"])
        .output()
        .unwrap();
    assert!(
        !refused.status.success(),
        "switching TEAROOM_HOME while live workspace exists should be refused"
    );
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(
        stderr.contains("running service is pinned to"),
        "expected pinned-workspace refusal, got: {stderr}"
    );

    // Replace the original workspace on disk (new directory + db inode).
    std::fs::remove_dir_all(&sb.home).unwrap();
    let recreated = sb
        .command()
        .args([
            "bot",
            "create",
            "--name",
            "fresh",
            "--command",
            "/usr/bin/true",
        ])
        .output()
        .unwrap();
    assert!(
        recreated.status.success(),
        "recreate workspace failed: {}",
        String::from_utf8_lossy(&recreated.stderr)
    );

    // The service must auto-exit cleanly instead of looping forever on identity mismatch.
    sb.wait_for("stale service auto-exit", || {
        let status = super::json(&sb.success(&["service", "status"]));
        status["running"] == false && status["workspace"].is_null()
    });
    let log = std::fs::read_to_string(sb.service_dir.join("service.log")).unwrap();
    assert!(
        log.contains("was removed or replaced; stopping service"),
        "expected stale-workspace stop log, got:\n{log}"
    );

    // Switching to other_home now succeeds cleanly.
    let switched = sb
        .command()
        .env("TEAROOM_HOME", &other_home)
        .args(["service", "start"])
        .output()
        .unwrap();
    assert!(
        switched.status.success(),
        "service start in other_home failed after stale workspace exit: {}",
        String::from_utf8_lossy(&switched.stderr)
    );
}
