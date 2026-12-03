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
            .env("PATH", "/usr/bin:/bin")
            .env("TEAROOM_HERDR_BIN", self._temp.path().join("missing-herdr"));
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
