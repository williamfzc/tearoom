//! Process-level checks for the Format-5 per-user collaboration service: the
//! sandbox, the service's own behaviour, and — under `service/` — the story
//! journeys run with the mock Agent.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[path = "service/hc_autostart.rs"]
mod hc_autostart;
#[path = "service/mock.rs"]
mod mock;
#[path = "service/s10_plan_takeover.rs"]
mod s10_plan_takeover;
#[path = "service/s9_wait_and_resume.rs"]
mod s9_wait_and_resume;

static NEXT: AtomicU64 = AtomicU64::new(0);

struct ServiceSandbox {
    _temp: tempfile::TempDir,
    binary: &'static str,
    home: PathBuf,
    runtime: PathBuf,
    session: String,
    service_dir: PathBuf,
    /// `TEAROOM_IDLE_SECS` for this sandbox; `None` keeps the shipped default.
    idle_secs: Option<String>,
}

impl ServiceSandbox {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let key = format!(
            "{}-{suffix}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let runtime = PathBuf::from(format!("/tmp/tearoom-svc-{key}"));
        fs::DirBuilder::new().mode(0o700).create(&runtime).unwrap();
        Self {
            home: temp.path().join("tearoom-home"),
            service_dir: temp.path().join("service"),
            _temp: temp,
            binary: env!("CARGO_BIN_EXE_tearoom"),
            runtime,
            session: format!("tearoom-svc-{key}"),
            idle_secs: None,
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(self.binary);
        command
            .env("TEAROOM_HOME", &self.home)
            .env("HC_SESSION", &self.session)
            .env("HC_SOCKET", self.runtime.join("hc.sock"))
            .env("TEAROOM_SERVICE_DIR", &self.service_dir)
            .env("XDG_RUNTIME_DIR", &self.runtime)
            .env("XDG_CONFIG_HOME", self._temp.path().join("config"))
            .env("XDG_STATE_HOME", self._temp.path().join("state"))
            .env("HOME", self._temp.path().join("home"))
            .env("PATH", "/usr/bin:/bin");
        if let Some(idle) = &self.idle_secs {
            command.env("TEAROOM_IDLE_SECS", idle);
        }
        command
    }

    fn output(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }

    fn success(&self, args: &[&str]) -> Output {
        let out = self.output(args);
        assert!(
            out.status.success(),
            "tearoom {} failed:\n{}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
        out
    }

    fn wait_for(&self, description: &str, mut ready: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            if ready() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        // The service's own view, so a timeout says where it stalled.
        let status = self.output(&["service", "status"]);
        panic!(
            "timed out waiting for {description}; service status: {}\nstdout: {}",
            String::from_utf8_lossy(&status.stderr),
            String::from_utf8_lossy(&status.stdout),
        );
    }
}

impl Drop for ServiceSandbox {
    fn drop(&mut self) {
        let _ = self.output(&["service", "stop"]);
        let _ = self.output(&["hc", "server", "stop", "--json"]);
        let _ = fs::remove_dir_all(&self.runtime);
    }
}

fn replying_agent_script(path: &Path, marker: &Path, reply: &str) {
    fs::write(
        path,
        format!(
            r#"#!/bin/sh
printf '\033]7501;state=idle\007'
while IFS= read -r line; do
    printf '%s\n' "$line" >> '{marker}'
    case "$line" in
        'Reply in Room: '*) ;;
        *) continue ;;
    esac
    eval "$(printf '%s' "${{line#Reply in Room: }}" | sed "s/\"...\"/\"{reply}\"/")" < /dev/null
    printf '\033]7501;state=idle\007'
done
"#,
            marker = marker.display(),
            reply = reply,
        ),
    )
    .unwrap();
}

#[test]
#[ignore = "starts an isolated user service and hc server"]
fn dispatches_addressed_message_and_propagates_child_delivery() {
    let sb = ServiceSandbox::new();
    let script = sb._temp.path().join("agent.sh");
    let marker = sb._temp.path().join("prompt.txt");
    replying_agent_script(&script, &marker, "built and checked");

    let bot_out = sb.success(&[
        "bot",
        "create",
        "--name",
        "Worker",
        "--command",
        "sh",
        "--arg",
        script.to_str().unwrap(),
    ]);
    let bot: serde_json::Value = serde_json::from_slice(&bot_out.stdout).unwrap();
    let bot_id = bot["id"].as_str().unwrap().to_owned();

    let parent: serde_json::Value = serde_json::from_slice(
        &sb.success(&[
            "room",
            "create",
            "--title",
            "Project",
            "--bot",
            &bot_id,
            "--coordinator",
            &bot_id,
        ])
        .stdout,
    )
    .unwrap();
    let parent_id = parent["id"].as_str().unwrap().to_owned();

    let child: serde_json::Value = serde_json::from_slice(
        &sb.success(&[
            "room", "create", "--title", "Task", "--parent", &parent_id, "--bot", &bot_id,
        ])
        .stdout,
    )
    .unwrap();
    let child_id = child["id"].as_str().unwrap().to_owned();

    sb.success(&[
        "send", "--room", &child_id, "--to", "@Worker", "--text", "Build it",
    ]);

    sb.wait_for("worker reply in child room", || {
        let read = sb.success(&["read", "--room", &child_id]);
        String::from_utf8_lossy(&read.stdout).contains("built and checked")
    });

    sb.success(&[
        "send",
        "--room",
        &child_id,
        "--as",
        &bot_id,
        "--progress",
        "delivered",
        "--text",
        "Done",
    ]);

    sb.wait_for("propagated child_progress in parent room", || {
        let read = sb.success(&["read", "--room", &parent_id]);
        String::from_utf8_lossy(&read.stdout).contains("child_progress")
    });
}

/// Names of the live terminals in the sandbox's hc session.
fn live_terminals(sb: &ServiceSandbox) -> Vec<String> {
    let listed = sb.success(&["hc", "ls", "--json"]);
    let listed: serde_json::Value = serde_json::from_slice(&listed.stdout).unwrap();
    listed["terminals"]
        .as_array()
        .map(|terminals| {
            terminals
                .iter()
                .filter(|t| t["state"] == "live")
                .filter_map(|t| t["name"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn service_running(sb: &ServiceSandbox) -> bool {
    let status = sb.success(&["service", "status"]);
    let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    status["running"] == true
}

fn replies(sb: &ServiceSandbox, room: &str, reply: &str) -> usize {
    let read = sb.success(&["read", "--room", room]);
    String::from_utf8_lossy(&read.stdout)
        .lines()
        .filter(|line| line.contains(reply))
        .count()
}

#[test]
#[ignore = "starts an isolated user service and hc server"]
fn releases_idle_panels_and_exits_when_the_workspace_is_idle() {
    let mut sb = ServiceSandbox::new();
    sb.idle_secs = Some("2".into());
    let script = sb._temp.path().join("idle-agent.sh");
    let marker = sb._temp.path().join("prompt.txt");
    let reply = "answered from Room history";
    replying_agent_script(&script, &marker, reply);

    let bot: serde_json::Value = serde_json::from_slice(
        &sb.success(&[
            "bot",
            "create",
            "--name",
            "Idle",
            "--command",
            "sh",
            "--arg",
            script.to_str().unwrap(),
        ])
        .stdout,
    )
    .unwrap();
    let bot_id = bot["id"].as_str().unwrap().to_owned();
    // A management Room never closes, so only the idle limit can give its panel back.
    let room: serde_json::Value = serde_json::from_slice(
        &sb.success(&["room", "create", "--title", "Lobby", "--bot", &bot_id])
            .stdout,
    )
    .unwrap();
    let room_id = room["id"].as_str().unwrap().to_owned();

    sb.success(&[
        "send", "--room", &room_id, "--to", "@Idle", "--text", "First",
    ]);
    sb.wait_for("reply in the management room", || {
        replies(&sb, &room_id, reply) == 1
    });
    assert!(live_terminals(&sb)
        .iter()
        .any(|name| name.starts_with("tr-")));

    // Idle for the whole limit: the panel goes back, then the service exits by itself.
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline && !(live_terminals(&sb).is_empty() && !service_running(&sb)) {
        std::thread::sleep(Duration::from_millis(250));
    }
    let left = live_terminals(&sb);
    assert!(
        left.is_empty(),
        "terminals outlived the idle workspace: {left:?}"
    );
    assert!(
        !service_running(&sb),
        "the service outlived its idle workspace"
    );
    let agent = Command::new("pgrep")
        .args(["-f", script.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        !agent.status.success(),
        "the Agent process outlived its released panel"
    );

    // The next addressed message brings the service back and wakes a fresh process.
    sb.success(&[
        "send", "--room", &room_id, "--to", "@Idle", "--text", "Second",
    ]);
    sb.wait_for("second reply from a fresh process", || {
        replies(&sb, &room_id, reply) == 2
    });
    assert!(service_running(&sb));
}

/// Names of the Room's wake-labelled terminals, listed by the label itself;
/// finished ones included when `all` is set.
fn wake_terminals(sb: &ServiceSandbox, all: bool, room: &str) -> Vec<String> {
    let label = format!("tearoom.wake.room={room}");
    let mut args = vec!["hc", "ls", "--label", label.as_str()];
    if all {
        args.push("--all");
    }
    args.push("--json");
    let listed = sb.success(&args);
    let listed: serde_json::Value = serde_json::from_slice(&listed.stdout).unwrap();
    listed["terminals"]
        .as_array()
        .map(|terminals| {
            terminals
                .iter()
                .filter_map(|t| t["name"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// Whether a Bot panel (never a wake command) is still live.
fn bot_panels_live(sb: &ServiceSandbox) -> bool {
    live_terminals(sb)
        .iter()
        .any(|name| name.starts_with("tr-") && !name.starts_with("tr-wake-"))
}

/// The wake journey (docs/architecture/wakes.md): the Bot parks on a command
/// wait, its panel is released while the command runs (the wake terminal
/// carries no `tearoom.room` label), the service does not idle-exit while
/// the wake is open, the firing wakes the Bot with the exit code, the Bot
/// records `delivered`, and only then does the service exit on idle, leaving
/// no wake terminal and no process behind.
#[test]
#[ignore = "starts an isolated user service and hc server"]
fn a_wake_holds_the_service_fires_once_and_leaves_nothing_behind() {
    let mut sb = ServiceSandbox::new();
    sb.idle_secs = Some("2".into());
    let script = sb._temp.path().join("wake-agent.sh");
    let sent = sb._temp.path().join("wake-sent");
    let exe = env!("CARGO_BIN_EXE_tearoom");

    let bot: serde_json::Value = serde_json::from_slice(
        &sb.success(&[
            "bot",
            "create",
            "--name",
            "Waker",
            "--command",
            "sh",
            "--arg",
            "placeholder",
        ])
        .stdout,
    )
    .unwrap();
    let bot_id = bot["id"].as_str().unwrap().to_owned();
    let parent: serde_json::Value = serde_json::from_slice(
        &sb.success(&["room", "create", "--title", "Lobby", "--bot", &bot_id])
            .stdout,
    )
    .unwrap();
    let parent_id = parent["id"].as_str().unwrap().to_owned();
    // A child task Room: the Bot records `delivered` there when woken, and
    // only the idle limit (never a Delivered close) gives panels back before
    // the wake fires.
    let room: serde_json::Value = serde_json::from_slice(
        &sb.success(&[
            "room", "create", "--title", "Parked", "--parent", &parent_id, "--bot", &bot_id,
        ])
        .stdout,
    )
    .unwrap();
    let room_id = room["id"].as_str().unwrap().to_owned();

    // The scripted Bot writes the wake on its first prompt and records
    // `delivered` when the firing wakes it.
    fs::write(
        &script,
        format!(
            r#"#!/bin/sh
printf '\033]7501;state=idle\007'
while IFS= read -r line; do
    case "$line" in
        'Reply in Room: '*) ;;
        *) continue ;;
    esac
    if [ ! -f '{sent}' ]; then
        touch '{sent}'
        {exe} send --room '{room}' --json '{{"text":"build then report","wake":{{"to":["@self"],"run":{{"command":["sh","-c","sleep 14; exit 3"]}}}}}}' < /dev/null
    else
        {exe} send --room '{room}' --progress delivered --text 'woken and delivered' < /dev/null
    fi
    printf '\033]7501;state=idle\007'
done
"#,
            sent = sent.display(),
            exe = exe,
            room = room_id,
        ),
    )
    .unwrap();
    sb.success(&[
        "bot",
        "update",
        "--bot",
        "Waker",
        "--command",
        "sh",
        "--arg",
        script.to_str().unwrap(),
    ]);

    sb.success(&[
        "send", "--room", &room_id, "--to", "@Waker", "--text", "Start",
    ]);
    sb.wait_for("the wake record", || {
        let read = sb.success(&["read", "--room", &room_id]);
        String::from_utf8_lossy(&read.stdout).contains("\"wake\"")
    });

    // The scheduler launches the command in a wake-labelled terminal.
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline && wake_terminals(&sb, false, &room_id).is_empty() {
        std::thread::sleep(Duration::from_millis(250));
    }
    if wake_terminals(&sb, false, &room_id).is_empty() {
        let read = sb.success(&["read", "--room", &room_id]);
        let listed = sb.success(&["hc", "ls", "--all", "--json"]);
        panic!(
            "no wake terminal; room records:\n{}\nterminals:\n{}",
            String::from_utf8_lossy(&read.stdout),
            String::from_utf8_lossy(&listed.stdout),
        );
    }

    // The panel is released on idle while the command keeps running: wake
    // terminals carry no `tearoom.room` label.
    sb.wait_for("the released panel", || !bot_panels_live(&sb));
    assert!(!wake_terminals(&sb, false, &room_id).is_empty());
    // The idle limit has passed with the wake open: the service must hold.
    std::thread::sleep(Duration::from_secs(2));
    assert!(
        service_running(&sb),
        "the service exited while a wake was open"
    );
    assert!(!bot_panels_live(&sb));

    // The command ends; the firing wakes the Bot with the exit code.
    sb.wait_for("the firing with exit code 3", || {
        let read = sb.success(&["read", "--room", &room_id]);
        String::from_utf8_lossy(&read.stdout).contains("exited 3")
    });
    // The first delivery may sit `unknown` when hc did not confirm the turn
    // it started; the Bot visibly acted on it (it wrote the wake), so the
    // operator resolves it, unblocking the firing's delivery behind it.
    let _ = sb.output(&[
        "service",
        "resolve",
        "--room",
        &room_id,
        "--seq",
        "1",
        "--bot",
        &bot_id,
        "--outcome",
        "delivered",
    ]);
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline && replies(&sb, &room_id, "woken and delivered") == 0 {
        std::thread::sleep(Duration::from_millis(250));
    }
    if replies(&sb, &room_id, "woken and delivered") == 0 {
        let read = sb.success(&["read", "--room", &room_id]);
        let deliveries = sb.output(&["service", "deliveries", "--room", &room_id]);
        let listed = sb.success(&["hc", "ls", "--all", "--json"]);
        panic!(
            "no delivered record; deliveries:\n{}{}\nroom tail:\n{}\nterminals:\n{}",
            String::from_utf8_lossy(&deliveries.stdout),
            String::from_utf8_lossy(&deliveries.stderr),
            String::from_utf8_lossy(&read.stdout),
            String::from_utf8_lossy(&listed.stdout),
        );
    }

    // Nothing is open any more: the workspace goes idle and the service exits.
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline && service_running(&sb) {
        std::thread::sleep(Duration::from_millis(250));
    }
    assert!(
        !service_running(&sb),
        "the service did not exit once the wake closed"
    );
    assert!(
        wake_terminals(&sb, true, &room_id).is_empty(),
        "wake terminals outlived the service: {:?}",
        wake_terminals(&sb, true, &room_id)
    );
    for needle in [script.to_str().unwrap(), "sleep 14"] {
        let agent = Command::new("pgrep").args(["-f", needle]).output().unwrap();
        assert!(
            !agent.status.success(),
            "a wake process outlived the service: {needle}"
        );
    }

    // The closing reply of the wake journey is a recorded `delivered`, so a
    // fresh start of the workspace shows the task's end, not a parked wait.
    let show = sb.success(&["room", "show", "--room", &room_id]);
    let show: serde_json::Value = serde_json::from_slice(&show.stdout).unwrap();
    assert_eq!(show["openWakes"], serde_json::json!([]));
}

/// A Bot whose executable does not exist makes every fresh panel exit at
/// once. The delivery must end `unknown`, naming the exit, after a bounded
/// number of launches — never looping, and leaving no process behind.
#[test]
#[ignore = "starts an isolated user service and hc server"]
fn a_missing_bot_command_ends_unknown_and_leaves_nothing_behind() {
    let sb = ServiceSandbox::new();
    let missing = sb._temp.path().join("missing-agent");
    let bot: serde_json::Value = serde_json::from_slice(
        &sb.success(&[
            "bot",
            "create",
            "--name",
            "Ghost",
            "--command",
            missing.to_str().unwrap(),
        ])
        .stdout,
    )
    .unwrap();
    let bot_id = bot["id"].as_str().unwrap().to_owned();
    let room: serde_json::Value = serde_json::from_slice(
        &sb.success(&["room", "create", "--title", "Ghosted", "--bot", &bot_id])
            .stdout,
    )
    .unwrap();
    let room_id = room["id"].as_str().unwrap().to_owned();

    sb.success(&[
        "send", "--room", &room_id, "--to", "@Ghost", "--text", "Start",
    ]);
    sb.wait_for(
        "the delivery to end unknown naming the missing command",
        || {
            let out = sb.output(&["service", "deliveries", "--room", &room_id]);
            let text = String::from_utf8_lossy(&out.stdout);
            text.contains("\"unknown\"")
                && text.contains("exited at once")
                && text.contains(missing.to_str().unwrap())
        },
    );
    assert!(
        !bot_panels_live(&sb),
        "a panel of the dead command stayed live: {:?}",
        live_terminals(&sb)
    );
    let agent = Command::new("pgrep")
        .args(["-f", missing.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        !agent.status.success(),
        "a process for the missing command outlived its launches"
    );
}

/// The same limit for a command that dies a few seconds after each launch, in
/// the gap between two service passes: it too must end `unknown` after three
/// launches, or a Bot that crashes on start is started forever.
#[test]
#[ignore = "starts an isolated user service and hc server"]
fn a_command_that_dies_between_passes_ends_unknown_after_three_launches() {
    let sb = ServiceSandbox::new();
    let bot: serde_json::Value = serde_json::from_slice(
        &sb.success(&[
            "bot",
            "create",
            "--name",
            "Slow",
            "--command",
            "sh",
            "--arg",
            "-c",
            "--arg",
            "sleep 3; exit 1",
        ])
        .stdout,
    )
    .unwrap();
    let bot_id = bot["id"].as_str().unwrap().to_owned();
    let room: serde_json::Value = serde_json::from_slice(
        &sb.success(&["room", "create", "--title", "Untended", "--bot", &bot_id])
            .stdout,
    )
    .unwrap();
    let room_id = room["id"].as_str().unwrap().to_owned();

    sb.success(&[
        "send", "--room", &room_id, "--to", "@Slow", "--text", "Start",
    ]);
    let ledger = || mock::json(&sb.success(&["service", "deliveries", "--room", &room_id]));
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline
        && !ledger()
            .as_array()
            .is_some_and(|rows| rows.iter().all(|row| row["state"] == "unknown"))
    {
        std::thread::sleep(Duration::from_millis(250));
    }
    let ledger = ledger();
    assert_eq!(
        (ledger[0]["state"].clone(), ledger[0]["attempts"].clone()),
        (serde_json::json!("unknown"), serde_json::json!(3)),
        "after 30 s the ledger is {ledger}"
    );
}
