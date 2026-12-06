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
