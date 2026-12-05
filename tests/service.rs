//! Format-6 process journeys against the embedded hc and isolated service.
#![cfg(unix)]

use serde_json::Value;
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[path = "service/crash.rs"]
mod crash;
#[path = "service/hc_autostart.rs"]
mod hc_autostart;
#[path = "service/s10_plan_takeover.rs"]
mod s10_plan_takeover;
#[path = "service/s9_wait_and_resume.rs"]
mod s9_wait_and_resume;
#[path = "service/worker.rs"]
mod worker;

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

const AGENT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/mock/mock_agent.py");
const BIN: &str = env!("CARGO_BIN_EXE_tearoom");

fn json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|err| {
        panic!(
            "expected JSON: {err}; stdout: {}; stderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn jsonl(out: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

impl ServiceSandbox {
    fn project(&self, mode: &str) -> (String, String) {
        let bot = json(&self.success(&[
            "bot",
            "create",
            "--name",
            "lead",
            "--command",
            "/usr/bin/python3",
            "--arg",
            AGENT,
            "--arg",
            mode,
            "--arg",
            BIN,
        ]));
        let project =
            json(&self.success(&["project", "create", "--title", "Build", "--bot", "lead"]));
        (id(&project), id(&bot))
    }

    fn task(&self, project: &str, title: &str) -> String {
        id(&json(&self.success(&[
            "task",
            "create",
            "--project",
            project,
            "--title",
            title,
        ])))
    }

    fn terminals(&self) -> Vec<Value> {
        json(&self.success(&["hc", "ls", "--json"]))["terminals"]
            .as_array()
            .unwrap()
            .clone()
    }

    fn inbox(&self, project: &str, bot: &str, all: bool) -> Vec<Value> {
        let mut args = vec!["project", "inbox", "--project", project, "--bot", bot];
        if all {
            args.push("--all");
        }
        jsonl(&self.success(&args))
    }

    fn workers(&self, task: &str) -> Vec<Value> {
        jsonl(&self.success(&["worker", "list", "--task", task]))
    }

    fn bot_live(&self, project: &str, bot: &str) -> bool {
        let panel = tearoom::collab::panel_name(&self.home, project, bot).unwrap();
        self.terminals()
            .iter()
            .any(|terminal| terminal["state"] == "live" && terminal["name"] == panel)
    }
}

fn id(row: &Value) -> String {
    row["id"]
        .as_str()
        .unwrap_or_else(|| panic!("missing id: {row}"))
        .to_owned()
}
