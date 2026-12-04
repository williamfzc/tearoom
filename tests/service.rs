//! Process-level checks for the Format-5 per-user collaboration service.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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
        panic!("timed out waiting for {description}");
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
