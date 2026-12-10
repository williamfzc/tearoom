//! Format-6 process journeys against the embedded hc and isolated service.
#![cfg(unix)]

use serde_json::Value;
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[path = "service/bot_recovery.rs"]
mod bot_recovery;
#[path = "service/cli_e2e.rs"]
mod cli_e2e;
#[path = "service/crash.rs"]
mod crash;
#[path = "service/hc_autostart.rs"]
mod hc_autostart;
#[path = "service/multi_bot.rs"]
mod multi_bot;
#[path = "service/s10_task_recovery.rs"]
mod s10_task_recovery;
#[path = "service/s9_wait_and_resume.rs"]
mod s9_wait_and_resume;
#[path = "service/task_side_thread.rs"]
mod task_side_thread;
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
    /// Optional directory prepended to `PATH` for custom-CLI integration tests.
    extra_path: Option<PathBuf>,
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
            extra_path: None,
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(self.binary);
        let path = match &self.extra_path {
            Some(dir) => format!("{}:/usr/bin:/bin", dir.display()),
            None => "/usr/bin:/bin".to_owned(),
        };
        command
            .env("TEAROOM_HOME", &self.home)
            .env("HC_SESSION", &self.session)
            .env("HC_SOCKET", self.runtime.join("hc.sock"))
            .env("TEAROOM_SERVICE_DIR", &self.service_dir)
            .env("XDG_RUNTIME_DIR", &self.runtime)
            .env("XDG_CONFIG_HOME", self._temp.path().join("config"))
            .env("XDG_STATE_HOME", self._temp.path().join("state"))
            .env("HOME", self._temp.path().join("home"))
            .env("PATH", path)
            // A run launched by a Tearoom Agent still starts this fixture as owner.
            .env_remove("TEAROOM_ACTOR")
            .env_remove("TEAROOM_PROJECT")
            .env_remove("TEAROOM_WORKER")
            .env_remove("TEAROOM_TASK")
            .env_remove("TEAROOM_HC_AUTOSTART")
            .env_remove("HC_TERMINAL_ID");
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

    /// The mirror of `wait_for` for a "never" claim: holds the observation
    /// across two seconds of polling, so absence is an interval, not an
    /// instant. `probe` returning true is the failure.
    fn hold_absent(&self, description: &str, mut probe: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until {
            assert!(!probe(), "{description}");
            std::thread::sleep(Duration::from_millis(100));
        }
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
    fn bot(&self, name: &str, mode: &str) -> String {
        id(&json(&self.success(&[
            "bot",
            "create",
            "--name",
            name,
            "--command",
            "/usr/bin/python3",
            "--arg",
            AGENT,
            "--arg",
            mode,
            "--arg",
            BIN,
        ])))
    }

    fn project_with(&self, title: &str, bots: &[&str]) -> String {
        let project = id(&json(&self.success(&[
            "project",
            "create",
            "--title",
            title,
            "--bot",
            &bots.join(","),
        ])));
        self.success(&[
            "worker", "policy", "set", "--as", "owner", "--json",
            r#"{"defaultAgent":"pi","allowCustomCommand":true,"agents":{"pi":{"allowed":true,"model":null},"opencode":{"allowed":true,"model":null}}}"#,
        ]);
        project
    }

    fn project(&self, mode: &str) -> (String, String) {
        let bot = self.bot("lead", mode);
        let project = self.project_with("Build", &[&bot]);
        (project, bot)
    }

    /// An owner message addressed to one roster Bot; returns the Record seq.
    fn send_to(&self, project: &str, to: &str, text: &str) -> u64 {
        json(&self.success(&[
            "project",
            "send",
            "--project",
            project,
            "--text",
            text,
            "--to",
            to,
        ]))["seq"]
            .as_u64()
            .unwrap()
    }

    /// The Project's shared files directory exactly as panel env names it:
    /// the service canonicalizes the workspace root, so comparisons across
    /// processes must start from the canonical root too.
    fn files_dir(&self, project: &str) -> PathBuf {
        fs::canonicalize(&self.home)
            .unwrap()
            .join("projects")
            .join(project)
            .join("files")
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

    fn task_files_dir(&self, task: &str) -> PathBuf {
        fs::canonicalize(&self.home)
            .unwrap()
            .join("tasks")
            .join(task)
            .join("files")
    }

    fn task_inbox(&self, task: &str, bot: &str, all: bool) -> Vec<Value> {
        let mut args = vec!["task", "inbox", "--task", task, "--bot", bot];
        if all {
            args.push("--all");
        }
        jsonl(&self.success(&args))
    }

    fn task_bot_live(&self, task: &str, bot: &str) -> bool {
        let panel = tearoom::collab::task_panel_name(&self.home, task, bot).unwrap();
        self.terminals()
            .iter()
            .any(|terminal| terminal["state"] == "live" && terminal["name"] == panel)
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
