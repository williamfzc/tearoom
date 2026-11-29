//! Process-level checks for the per-user collaboration service.
#![cfg(unix)]

use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct ServiceSandbox {
    _temp: tempfile::TempDir,
    binary: &'static str,
    runtime: PathBuf,
    session: String,
    service_dir: PathBuf,
    other_sessions: Vec<(String, PathBuf)>,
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
        let runtime = PathBuf::from(format!("/tmp/tearoom-service-{key}"));
        fs::DirBuilder::new().mode(0o700).create(&runtime).unwrap();
        let service_dir = temp.path().join("service");
        Self {
            _temp: temp,
            binary: env!("CARGO_BIN_EXE_tearoom"),
            runtime,
            session: format!("tearoom-service-{key}"),
            service_dir,
            other_sessions: Vec::new(),
        }
    }

    fn command(&self, cwd: &Path) -> Command {
        self.command_with(cwd, &self.session, &self.runtime.join("hc.sock"))
    }

    fn command_with(&self, cwd: &Path, session: &str, socket: &Path) -> Command {
        let runtime = socket.parent().unwrap_or(&self.runtime);
        let mut command = Command::new(self.binary);
        command
            .current_dir(cwd)
            .env("HC_SESSION", session)
            .env("HC_SOCKET", socket)
            .env("TEAROOM_SERVICE_DIR", &self.service_dir)
            .env("XDG_RUNTIME_DIR", runtime)
            .env("XDG_CONFIG_HOME", self._temp.path().join("config"))
            .env("XDG_STATE_HOME", self._temp.path().join("state"))
            .env("HOME", self._temp.path().join("home"))
            .env("PATH", "/usr/bin:/bin")
            .env("TEAROOM_HERDR_BIN", self._temp.path().join("missing-herdr"));
        command
    }

    fn output(&self, cwd: &Path, args: &[&str]) -> Output {
        self.command(cwd).args(args).output().unwrap()
    }

    fn success(&self, cwd: &Path, args: &[&str]) -> Output {
        let output = self.output(cwd, args);
        assert!(
            output.status.success(),
            "tearoom {} failed:\n{}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        output
    }

    fn status(&self, cwd: &Path) -> serde_json::Value {
        let output = self.success(cwd, &["service", "status"]);
        serde_json::from_slice(&output.stdout).unwrap()
    }

    fn worker_delivery_state(&self, cwd: &Path, seq: u64) -> serde_json::Value {
        let output = self.success(cwd, &["collab", "deliveries"]);
        let intents: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
        intents
            .into_iter()
            .find(|intent| intent["room"] == "project" && intent["seq"] == seq)
            .map(|intent| intent["deliveries"][0]["state"].clone())
            .unwrap_or_default()
    }

    fn setup_workspace(&self, path: &Path, script: &Path) {
        fs::create_dir_all(path).unwrap();
        self.success(
            path,
            &[
                "role",
                "init",
                "--name",
                "worker",
                "--agent-type",
                "probe",
                "--command",
                "sh",
                "--arg",
                script.to_str().unwrap(),
            ],
        );
        self.success(
            path,
            &["room", "init", "--name", "project", "--role", "worker"],
        );
    }

    fn send(&self, path: &Path, text: &str) {
        self.success(
            path,
            &[
                "send", "--room", "project", "--as", "human", "--to", "@worker", "--text", text,
            ],
        );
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

    /// Intake one To do into the task list; neither this nor `staff` starts the service.
    fn intake(&self, cwd: &Path, title: &str, note: &str) -> String {
        let output = self.success(cwd, &["task", "add", "--title", title, "--note", note]);
        let created: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        created["id"].as_str().unwrap().to_owned()
    }

    /// Put one scripted builder on a task's roster.
    fn staff(&self, cwd: &Path, room: &str, script: &Path) {
        self.success(
            cwd,
            &[
                "--task-list",
                "role",
                "init",
                "--name",
                "builder",
                "--agent-type",
                "probe",
                "--command",
                "sh",
                "--arg",
                script.to_str().unwrap(),
            ],
        );
        self.success(
            cwd,
            &[
                "--task-list",
                "room",
                "roles",
                "--room",
                room,
                "--add",
                "builder",
            ],
        );
    }

    /// A person addresses the task's builder; the command runs from any directory.
    fn address(&self, cwd: &Path, room: &str, text: &str) -> Output {
        self.output(
            cwd,
            &[
                "--task-list",
                "send",
                "--room",
                room,
                "--as",
                "human",
                "--to",
                "@builder",
                "--text",
                text,
            ],
        )
    }

    fn task_store(&self) -> PathBuf {
        self._temp.path().join("state/tearoom/tasks/.tearoom")
    }

    fn catalog_panel(&self, cwd: &Path, room: &str) -> serde_json::Value {
        let panel = tearoom::collab::panel_name(&self.task_store(), room, "builder").unwrap();
        let output = self.success(cwd, &["hc", "get", &panel, "--json"]);
        serde_json::from_slice(&output.stdout).unwrap()
    }

    /// The builder's delivery of a task Room's first addressed record.
    fn builder_delivery(&self, cwd: &Path, room: &str) -> serde_json::Value {
        let output = self.success(cwd, &["--task-list", "collab", "deliveries"]);
        let intents: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
        intents
            .iter()
            .find(|intent| intent["room"] == room)
            .map_or(serde_json::Value::Null, |intent| {
                intent["deliveries"][0].clone()
            })
    }

    fn history(&self, cwd: &Path, room: &str) -> String {
        String::from_utf8(
            self.success(cwd, &["--task-list", "read", "--room", room])
                .stdout,
        )
        .unwrap()
    }

    fn live_terminals(&self) -> Vec<String> {
        let root = self._temp.path();
        let output = self.success(root, &["hc", "ls", "--json"]);
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        value["terminals"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|terminal| terminal["state"] == "live")
            .filter_map(|terminal| terminal["name"].as_str().map(str::to_owned))
            .collect()
    }
}

impl Drop for ServiceSandbox {
    fn drop(&mut self) {
        let root = self._temp.path().to_path_buf();
        let _ = self.output(&root, &["service", "stop"]);
        let _ = self.output(&root, &["hc", "server", "stop", "--json"]);
        for (session, runtime) in &self.other_sessions {
            let mut command = Command::new(self.binary);
            let _ = command
                .args(["hc", "server", "stop", "--json"])
                .env("HC_SESSION", session)
                .env("HC_SOCKET", runtime.join("hc.sock"))
                .env("TEAROOM_SERVICE_DIR", &self.service_dir)
                .env("XDG_RUNTIME_DIR", runtime)
                .env("XDG_CONFIG_HOME", self._temp.path().join("config"))
                .env("XDG_STATE_HOME", self._temp.path().join("state"))
                .env("HOME", self._temp.path().join("home"))
                .env("PATH", "/usr/bin:/bin")
                .output();
        }
        let _ = fs::remove_dir_all(&self.runtime);
    }
}

fn agent_script(path: &Path, marker: &Path) {
    fs::write(
        path,
        format!(
            "#!/bin/sh\nprintf '\\033]7501;state=idle\\007'\nwhile IFS= read -r line; do printf '%s\\n' \"$line\" >> '{}'; printf '\\033]7501;state=idle\\007'; done\n",
            marker.display()
        ),
    )
    .unwrap();
}

/// A scripted builder that logs each line of its wake and answers through
/// the Reply command the wake carries, so its reply lands in the same Room.
fn replying_agent_script(path: &Path, marker: &Path, reply: &str) {
    fs::write(
        path,
        format!(
            r#"#!/bin/sh
printf '\033]7501;state=idle\007'
while IFS= read -r line; do
    printf '%s\n' "$line" >> '{marker}'
    case "$line" in
        'Reply: '*) ;;
        *) continue ;;
    esac
    eval "$(printf '%s' "${{line#Reply: }}" | sed "s/'your reply'/'{reply}'/")" < /dev/null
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
fn task_catalog_dispatches_from_bound_directory_and_replies_to_same_room() {
    let sandbox = ServiceSandbox::new();
    let outside = sandbox._temp.path();
    let script = outside.join("agent.sh");
    let marker = outside.join("prompt.txt");
    agent_script(&script, &marker);
    let id = sandbox.intake(outside, "Verify the task flow", "External intake");
    assert_eq!(sandbox.status(outside)["running"], false);
    assert!(!outside.join(".tearoom").exists());
    sandbox.staff(outside, &id, &script);
    assert_eq!(sandbox.status(outside)["running"], false);
    let work = outside.join("checkout");
    fs::create_dir(&work).unwrap();
    let work = fs::canonicalize(work).unwrap();
    sandbox.success(
        outside,
        &[
            "task",
            "bind",
            "--room",
            &id,
            "--directory",
            work.to_str().unwrap(),
        ],
    );
    sandbox.address(outside, &id, "Check cwd");
    sandbox.wait_for("the catalog prompt in a real hc terminal", || {
        fs::read_to_string(&marker).is_ok_and(|text| text.contains("Check cwd"))
    });
    let prompt = fs::read_to_string(&marker).unwrap();
    assert!(prompt.contains("TEAROOM_TASK_HOME="));
    assert!(prompt.contains("--task-list read --room"));
    let panel = sandbox.catalog_panel(outside, &id);
    assert_eq!(panel["state"], "live");
    assert_eq!(panel["cwd"].as_str(), work.to_str());
    sandbox.success(
        &work,
        &[
            "--task-list",
            "send",
            "--room",
            &id,
            "--as",
            "builder",
            "--text",
            "Directory verified",
        ],
    );
    let history = sandbox.history(outside, &id);
    assert!(history.contains("External intake"));
    assert!(history.contains("Directory verified"));
}

#[test]
#[ignore = "starts an isolated user service and hc server"]
fn rebinding_a_missing_task_directory_resumes_the_pending_assignment() {
    let sandbox = ServiceSandbox::new();
    let outside = sandbox._temp.path();
    let script = outside.join("agent.sh");
    let marker = outside.join("prompt.txt");
    replying_agent_script(&script, &marker, "Repaired after rebinding");
    let id = sandbox.intake(outside, "Repair the checkout", "External intake");
    sandbox.staff(outside, &id, &script);
    let gone = outside.join("checkout");
    fs::create_dir(&gone).unwrap();
    let gone = fs::canonicalize(&gone).unwrap();
    sandbox.success(
        outside,
        &[
            "task",
            "bind",
            "--room",
            &id,
            "--directory",
            gone.to_str().unwrap(),
        ],
    );
    fs::remove_dir(&gone).unwrap();

    // The send itself succeeds and says nothing: exit 0, the Record on
    // stdout, empty stderr. Only the delivery ledger shows that no Agent
    // could start.
    let sent = sandbox.address(outside, &id, "Check cwd");
    assert!(sent.status.success());
    assert!(sent.stderr.is_empty());
    let assignment: serde_json::Value = serde_json::from_slice(&sent.stdout).unwrap();
    assert_eq!(assignment["room"], id);
    sandbox.wait_for("the assignment to wait for a directory", || {
        sandbox.builder_delivery(outside, &id)["error"]
            .as_str()
            .is_some_and(|error| error.contains("bind it again before starting the Agent"))
    });
    let waiting = sandbox.builder_delivery(outside, &id);
    assert_eq!(waiting["state"], "pending");
    assert_eq!(
        waiting["error"],
        format!(
            "task directory is unavailable: {}; bind it again before starting the Agent",
            gone.display()
        )
    );
    let panel = tearoom::collab::panel_name(&sandbox.task_store(), &id, "builder").unwrap();
    assert!(!sandbox.live_terminals().contains(&panel));
    assert!(!marker.exists());

    // No further message is needed: the rebind alone lets the waiting
    // assignment reach an Agent in the new directory.
    let rebound = sandbox.success(outside, &["task", "bind", "--room", &id, "--managed"]);
    let managed = outside.join("state/tearoom/tasks/work").join(&id);
    let rebound: serde_json::Value = serde_json::from_slice(&rebound.stdout).unwrap();
    assert_eq!(
        rebound,
        serde_json::json!({ "id": id, "directory": managed.canonicalize().unwrap() })
    );
    sandbox.wait_for("the resumed wake in a real hc terminal", || {
        fs::read_to_string(&marker).is_ok_and(|text| text.contains("Check cwd"))
    });
    let panel = sandbox.catalog_panel(outside, &id);
    assert_eq!(panel["state"], "live");
    assert_eq!(
        panel["cwd"].as_str(),
        managed.canonicalize().unwrap().to_str()
    );
    sandbox.wait_for("the scripted reply to close the assignment", || {
        sandbox.builder_delivery(outside, &id)["state"] == "completed"
    });
    let history = sandbox.history(outside, &id);
    assert!(history.contains("External intake"));
    assert!(history.contains("Check cwd"));
    assert!(history.contains("Repaired after rebinding"));
    assert_eq!(history.lines().count(), 3);
    assert!(!managed.join(".tearoom").exists());
}

#[test]
#[ignore = "starts an isolated user service and hc server"]
fn an_unbound_task_gets_the_managed_directory_at_its_first_launch() {
    let sandbox = ServiceSandbox::new();
    let outside = sandbox._temp.path();
    let script = outside.join("agent.sh");
    let marker = outside.join("prompt.txt");
    replying_agent_script(&script, &marker, "Done in the managed directory");
    let id = sandbox.intake(outside, "Try the managed directory", "External intake");
    sandbox.staff(outside, &id, &script);
    let work = outside.join("state/tearoom/tasks/work");
    let listed = |sandbox: &ServiceSandbox| -> serde_json::Value {
        let output = sandbox.success(outside, &["task", "list"]);
        let tasks: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(tasks[0]["id"], id);
        tasks[0]["directory"].clone()
    };
    assert_eq!(listed(&sandbox), serde_json::Value::Null);
    assert!(!work.exists());

    sandbox.address(outside, &id, "Check cwd");
    sandbox.wait_for("the first wake in a real hc terminal", || {
        fs::read_to_string(&marker).is_ok_and(|text| text.contains("Check cwd"))
    });
    let managed = work.join(&id).canonicalize().unwrap();
    assert_eq!(listed(&sandbox), serde_json::json!(managed.to_str()));
    let panel = sandbox.catalog_panel(outside, &id);
    assert_eq!(panel["state"], "live");
    assert_eq!(panel["cwd"].as_str(), managed.to_str());
    sandbox.wait_for("the scripted reply to close the assignment", || {
        sandbox.builder_delivery(outside, &id)["state"] == "completed"
    });

    // Room history stays in the task Store; the directory holds only what
    // the Agent puts there.
    let history = sandbox.history(outside, &id);
    assert!(history.contains("External intake"));
    assert!(history.contains("Check cwd"));
    assert!(history.contains("Done in the managed directory"));
    assert_eq!(history.lines().count(), 3);
    assert!(!managed.join(".tearoom").exists());
    assert_eq!(fs::read_dir(&managed).unwrap().count(), 0);
}

/// A service that predates task binding answers `register-task` with the old
/// registry's refusal; a new CLI must turn that exact reply into remediation
/// naming `tearoom service stop`.
#[test]
#[ignore = "runs a stub service socket"]
fn an_old_service_refusing_task_registration_names_the_remediation() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    let sandbox = ServiceSandbox::new();
    let outside = sandbox._temp.path();
    sandbox.intake(
        outside,
        "Register against the old service",
        "External intake",
    );

    // A stub socket in place of the pre-task service. The connect-only probe
    // from `ensure_running` closes without a request; the register request
    // after it gets the refusal an old service would produce.
    let listener = {
        fs::create_dir_all(&sandbox.service_dir).unwrap();
        UnixListener::bind(sandbox.service_dir.join("service.sock")).unwrap()
    };
    let responder = std::thread::spawn(move || loop {
        let (mut stream, _) = listener.accept().unwrap();
        let mut line = String::new();
        if BufReader::new(&stream).read_line(&mut line).unwrap_or(0) == 0 {
            continue;
        }
        let request: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
        assert_eq!(request["action"], "register-task");
        stream
            .write_all(b"{\"ok\":false,\"error\":\"unknown service request\"}\n")
            .unwrap();
        break;
    });

    let output = sandbox
        .command(outside)
        .args(["--task-list", "collab", "run"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("the running Tearoom service predates task directory binding"),
        "{error}"
    );
    assert!(error.contains("tearoom service stop"), "{error}");
    responder.join().unwrap();
}

/// One HTTP request against a `collab pair` address; the face closes every
/// response, so read-to-end collects the whole reply.
fn probe_url(
    address: &str,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&str>,
) -> (u16, String) {
    let authority = address
        .trim_start_matches("http://")
        .split('/')
        .next()
        .expect("address carries a path-free authority");
    let mut stream = std::net::TcpStream::connect(authority).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut request = format!("{method} {path} HTTP/1.1\r\nhost: probe\r\nconnection: close\r\n");
    if let Some(token) = token {
        request.push_str(&format!("authorization: Bearer {token}\r\n"));
    }
    if let Some(body) = body {
        request.push_str(&format!(
            "content-type: application/json\r\ncontent-length: {}\r\n",
            body.len()
        ));
    }
    request.push_str("\r\n");
    if let Some(body) = body {
        request.push_str(body);
    }
    stream.write_all(request.as_bytes()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let (head, body) = response.split_once("\r\n\r\n").unwrap_or((&response, ""));
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .expect("status code")
        .parse()
        .expect("numeric status");
    (status, body.to_owned())
}

#[test]
#[ignore = "starts an isolated user service and hc server"]
fn addressed_send_starts_service_that_outlives_the_cli() {
    let sandbox = ServiceSandbox::new();
    let root = sandbox._temp.path().join("workspace");
    let script = sandbox._temp.path().join("agent.sh");
    let marker = sandbox._temp.path().join("seen");
    agent_script(&script, &marker);
    sandbox.setup_workspace(&root, &script);

    sandbox.send(&root, "stay alive");
    sandbox.wait_for("agent delivery after the send command exits", || {
        fs::read_to_string(&marker)
            .unwrap_or_default()
            .contains("stay alive")
    });
    let status = sandbox.status(&root);
    assert_eq!(status["running"], true);
    assert_eq!(status["workspaces"].as_array().unwrap().len(), 1);
}

#[test]
#[ignore = "starts an isolated user service and hc server"]
fn service_survives_a_client_that_connects_and_closes_without_a_request() {
    use std::os::unix::net::UnixStream;

    let sandbox = ServiceSandbox::new();
    let root = sandbox._temp.path().join("workspace");
    let script = sandbox._temp.path().join("agent.sh");
    let marker = sandbox._temp.path().join("seen");
    agent_script(&script, &marker);
    sandbox.setup_workspace(&root, &script);
    sandbox.send(&root, "start before probe");
    sandbox.wait_for("agent delivery before disconnect", || {
        fs::read_to_string(&marker)
            .unwrap_or_default()
            .contains("start before probe")
    });

    drop(UnixStream::connect(sandbox.service_dir.join("service.sock")).unwrap());
    std::thread::sleep(Duration::from_millis(750));
    let status = sandbox.status(&root);
    assert_eq!(status["running"], true);
    assert_eq!(status["workspaces"].as_array().unwrap().len(), 1);
}

#[test]
#[ignore = "starts an isolated user service and hc server"]
fn one_service_dispatches_two_workspaces_and_duplicate_activations_register_once() {
    let sandbox = ServiceSandbox::new();
    let first = sandbox._temp.path().join("workspace-one");
    let second = sandbox._temp.path().join("workspace-two");
    let first_script = sandbox._temp.path().join("agent-one.sh");
    let second_script = sandbox._temp.path().join("agent-two.sh");
    let first_marker = sandbox._temp.path().join("one.seen");
    let second_marker = sandbox._temp.path().join("two.seen");
    agent_script(&first_script, &first_marker);
    agent_script(&second_script, &second_marker);
    sandbox.setup_workspace(&first, &first_script);
    sandbox.setup_workspace(&second, &second_script);

    sandbox.send(&first, "first workspace");
    sandbox.send(&second, "second workspace");
    sandbox.success(&first, &["collab", "run"]);
    sandbox.success(&second, &["collab", "run"]);
    sandbox.wait_for("both workspace agents", || {
        fs::read_to_string(&first_marker)
            .unwrap_or_default()
            .contains("first workspace")
            && fs::read_to_string(&second_marker)
                .unwrap_or_default()
                .contains("second workspace")
    });

    let status = sandbox.status(&first);
    let workspaces = status["workspaces"].as_array().unwrap();
    assert_eq!(status["running"], true);
    assert_eq!(workspaces.len(), 2);
    let first_root = fs::canonicalize(first.join(".tearoom")).unwrap();
    let second_root = fs::canonicalize(second.join(".tearoom")).unwrap();
    assert!(workspaces
        .iter()
        .any(|entry| entry["root"] == first_root.to_str().unwrap()));
    assert!(workspaces
        .iter()
        .any(|entry| entry["root"] == second_root.to_str().unwrap()));
    let terminals = sandbox.live_terminals();
    let first_panel =
        tearoom::collab::panel_name(&first.join(".tearoom"), "project", "worker").unwrap();
    let second_panel =
        tearoom::collab::panel_name(&second.join(".tearoom"), "project", "worker").unwrap();
    assert!(
        terminals.contains(&first_panel),
        "first agent missing: {terminals:?}"
    );
    assert!(
        terminals.contains(&second_panel),
        "second agent missing: {terminals:?}"
    );
}

#[test]
#[ignore = "starts isolated user services and hc servers"]
fn service_rejects_a_second_hc_session_without_disturbing_either_session() {
    let mut sandbox = ServiceSandbox::new();
    let first = sandbox._temp.path().join("workspace-one");
    let second = sandbox._temp.path().join("workspace-two");
    let first_script = sandbox._temp.path().join("agent-one.sh");
    let second_script = sandbox._temp.path().join("agent-two.sh");
    let first_marker = sandbox._temp.path().join("one.seen");
    let second_marker = sandbox._temp.path().join("two.seen");
    agent_script(&first_script, &first_marker);
    agent_script(&second_script, &second_marker);
    sandbox.setup_workspace(&first, &first_script);
    sandbox.setup_workspace(&second, &second_script);
    sandbox.send(&first, "first session owns service");
    sandbox.wait_for("first session agent", || {
        fs::read_to_string(&first_marker)
            .unwrap_or_default()
            .contains("first session owns service")
    });

    let other_session = format!("{}-other", sandbox.session);
    let other_runtime = sandbox._temp.path().join("other-runtime");
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&other_runtime)
        .unwrap();
    sandbox
        .other_sessions
        .push((other_session.clone(), other_runtime.clone()));
    let other_socket = other_runtime.join("hc.sock");
    let unrelated = sandbox
        .command_with(&second, &other_session, &other_socket)
        .args([
            "hc",
            "run",
            "--bg",
            "--name",
            "unrelated",
            "--no-parent",
            "/bin/sh",
            "-c",
            "exec sleep 3600",
        ])
        .output()
        .unwrap();
    assert!(
        unrelated.status.success(),
        "{}",
        String::from_utf8_lossy(&unrelated.stderr)
    );
    let foreign_send = sandbox
        .command_with(&second, &other_session, &other_socket)
        .args([
            "send",
            "--room",
            "project",
            "--as",
            "human",
            "--to",
            "@worker",
            "--text",
            "must stay saved",
        ])
        .output()
        .unwrap();
    assert!(!foreign_send.status.success());
    let error = String::from_utf8_lossy(&foreign_send.stderr);
    assert!(error.contains("record saved"), "{error}");
    assert!(error.contains("uses hc socket"), "{error}");
    assert!(
        fs::read_to_string(second.join(".tearoom/rooms/project/records.jsonl"))
            .unwrap()
            .contains("must stay saved")
    );

    let original_status = sandbox.status(&first);
    assert_eq!(original_status["running"], true);
    assert_eq!(original_status["workspaces"].as_array().unwrap().len(), 1);
    let primary_live = sandbox.live_terminals();
    assert!(primary_live.contains(&"tearoom-service".to_owned()));
    let foreign_live = sandbox
        .command_with(&second, &other_session, &other_socket)
        .args(["hc", "ls", "--json"])
        .output()
        .unwrap();
    assert!(foreign_live.status.success());
    let foreign_live: serde_json::Value = serde_json::from_slice(&foreign_live.stdout).unwrap();
    assert!(foreign_live["terminals"]
        .as_array()
        .unwrap()
        .iter()
        .any(|terminal| terminal["name"] == "unrelated" && terminal["state"] == "live"));
    assert!(!foreign_live["terminals"]
        .as_array()
        .unwrap()
        .iter()
        .any(|terminal| terminal["name"] == "tearoom-service"));
}

#[test]
#[ignore = "starts an isolated user service and hc server"]
fn a_new_addressed_message_restarts_a_stopped_service() {
    let sandbox = ServiceSandbox::new();
    let root = sandbox._temp.path().join("workspace");
    let script = sandbox._temp.path().join("agent.sh");
    let marker = sandbox._temp.path().join("seen");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\nprintf '\\033]7501;state=idle\\007'\nreply_seq=1\nwhile IFS= read -r line; do printf '%s\\n' \"$line\" >> '{}'; case \"$line\" in *'record 3'*) reply_seq=3;; *'Message from '*) printf '\\033]7501;state=working\\007'; sleep 1; '{}' send --room project --as worker --reply-to \"project#$reply_seq\" --text received; printf '\\033]7501;state=done\\007';; esac; done\n",
            marker.display(),
            env!("CARGO_BIN_EXE_tearoom")
        ),
    )
    .unwrap();
    sandbox.setup_workspace(&root, &script);

    sandbox.send(&root, "before stop");
    sandbox.wait_for("first delivery", || {
        fs::read_to_string(&marker)
            .unwrap_or_default()
            .contains("before stop")
    });
    sandbox.wait_for("first delivery completion", || {
        sandbox.worker_delivery_state(&root, 1) == "completed"
    });
    sandbox.wait_for("first Room reply", || {
        fs::read_to_string(root.join(".tearoom/rooms/project/records.jsonl"))
            .unwrap_or_default()
            .contains("received")
    });
    sandbox.success(&root, &["service", "stop"]);
    assert_eq!(sandbox.status(&root)["running"], false);

    sandbox.send(&root, "after stop");
    sandbox.wait_for("service restart delivery", || {
        fs::read_to_string(&marker)
            .unwrap_or_default()
            .contains("after stop")
    });
    let status = sandbox.status(&root);
    assert_eq!(status["running"], true);
    assert_eq!(status["workspaces"].as_array().unwrap().len(), 1);
    assert!(
        fs::read_to_string(root.join(".tearoom/rooms/project/records.jsonl"))
            .unwrap()
            .contains("after stop")
    );
    sandbox.wait_for("second delivery completion", || {
        sandbox.worker_delivery_state(&root, 3) == "completed"
    });
    assert_eq!(sandbox.worker_delivery_state(&root, 1), "completed");
}

#[test]
#[ignore = "starts an isolated user service and hc server"]
fn stop_reports_replaced_workspace_without_killing_new_workspace_terminals() {
    use tearoom::collab::panel_name;

    let sandbox = ServiceSandbox::new();
    let root = sandbox._temp.path().join("workspace");
    let old_root = sandbox._temp.path().join("workspace-old");
    let script = sandbox._temp.path().join("old-agent.sh");
    let marker = sandbox._temp.path().join("old-agent.seen");
    agent_script(&script, &marker);
    sandbox.setup_workspace(&root, &script);
    sandbox.send(&root, "registered before replacement");
    sandbox.wait_for("old workspace agent", || {
        fs::read_to_string(&marker)
            .unwrap_or_default()
            .contains("registered before replacement")
    });
    let old_panel = panel_name(&root.join(".tearoom"), "project", "worker").unwrap();

    fs::rename(&root, &old_root).unwrap();
    fs::create_dir_all(&root).unwrap();
    sandbox.success(
        &root,
        &[
            "role",
            "init",
            "--name",
            "worker",
            "--agent-type",
            "probe",
            "--command",
            "worker",
        ],
    );
    sandbox.success(
        &root,
        &["room", "init", "--name", "project", "--role", "worker"],
    );
    sandbox.success(
        &root,
        &[
            "hc",
            "run",
            "--bg",
            "--name",
            "new-workspace-terminal",
            "--no-parent",
            "/bin/sh",
            "-c",
            "exec sleep 3600",
        ],
    );
    sandbox.wait_for("new workspace terminal", || {
        sandbox
            .live_terminals()
            .contains(&"new-workspace-terminal".to_owned())
    });

    let stopped = sandbox.output(&root, &["service", "stop"]);
    assert!(!stopped.status.success());
    let result: serde_json::Value = serde_json::from_slice(&stopped.stdout).unwrap();
    let cleanup_errors = result["cleanup_errors"].as_array().unwrap();
    assert!(!cleanup_errors.is_empty());
    assert!(cleanup_errors
        .iter()
        .any(|error| error.as_str().unwrap_or_default().contains("identity")));
    let error = String::from_utf8_lossy(&stopped.stderr);
    assert!(error.contains("retained for cleanup retry"), "{error}");

    let live = sandbox.live_terminals();
    assert!(
        !live.contains(&old_panel),
        "old service Agent survived replacement cleanup: {live:?}"
    );
    assert!(live.contains(&"new-workspace-terminal".to_owned()));
}

#[test]
#[ignore = "starts an isolated user service and hc server"]
fn stop_cleans_service_agents_but_keeps_unrelated_terminal_and_reads_do_not_restart() {
    let sandbox = ServiceSandbox::new();
    let root = sandbox._temp.path().join("workspace");
    let script = sandbox._temp.path().join("agent.sh");
    let marker = sandbox._temp.path().join("seen");
    agent_script(&script, &marker);
    sandbox.setup_workspace(&root, &script);

    sandbox.success(
        &root,
        &[
            "hc",
            "run",
            "--bg",
            "--name",
            "unrelated",
            "--no-parent",
            "/bin/sh",
            "-c",
            "exec sleep 3600",
        ],
    );
    sandbox.send(&root, "stop me");
    sandbox.wait_for("service agent before stop", || {
        fs::read_to_string(&marker)
            .unwrap_or_default()
            .contains("stop me")
    });
    let service_panels = sandbox.live_terminals();
    sandbox.success(&root, &["service", "stop"]);
    sandbox.wait_for("service agent cleanup", || {
        let live = sandbox.live_terminals();
        service_panels
            .iter()
            .filter(|name| name.as_str() != "unrelated")
            .all(|name| !live.contains(name))
    });
    assert!(sandbox.live_terminals().contains(&"unrelated".to_owned()));

    sandbox.success(&root, &["read", "--room", "project"]);
    assert_eq!(sandbox.status(&root)["running"], false);
}

#[test]
#[ignore = "starts an isolated user service and hc server"]
fn killing_service_terminal_kills_its_agents_but_preserves_unrelated_terminal() {
    use tearoom::collab::panel_name;

    let sandbox = ServiceSandbox::new();
    let root = sandbox._temp.path().join("workspace");
    let script = sandbox._temp.path().join("agent.sh");
    let marker = sandbox._temp.path().join("seen");
    agent_script(&script, &marker);
    sandbox.setup_workspace(&root, &script);
    sandbox.send(&root, "watch parent death");
    sandbox.wait_for("service agent to receive its work", || {
        fs::read_to_string(&marker)
            .unwrap_or_default()
            .contains("watch parent death")
    });
    sandbox.success(
        &root,
        &[
            "hc",
            "run",
            "--bg",
            "--name",
            "unrelated",
            "--no-parent",
            "/bin/sh",
            "-c",
            "exec sleep 3600",
        ],
    );

    let agent = panel_name(&root.join(".tearoom"), "project", "worker").unwrap();
    sandbox.wait_for("service and agent terminals", || {
        let live = sandbox.live_terminals();
        live.contains(&"tearoom-service".to_owned())
            && live.contains(&agent)
            && live.contains(&"unrelated".to_owned())
    });
    sandbox.success(&root, &["hc", "kill", "tearoom-service"]);
    sandbox.wait_for("hc parent-terminal cleanup", || {
        let live = sandbox.live_terminals();
        !live.contains(&"tearoom-service".to_owned())
            && !live.contains(&agent)
            && live.contains(&"unrelated".to_owned())
    });
    assert_eq!(sandbox.status(&root)["running"], false);
}

#[test]
#[ignore = "starts an isolated user service and hc server"]
fn crashed_service_can_continue_the_room_after_reconciliation() {
    let sandbox = ServiceSandbox::new();
    let root = sandbox._temp.path().join("workspace");
    let script = sandbox._temp.path().join("agent.sh");
    let marker = sandbox._temp.path().join("seen");
    fs::write(
        &script,
        format!(
            r#"#!/bin/sh
set -e
marker='{}'
tearoom='{}'
printf '\033]7501;state=idle\007'
while IFS= read -r line; do
    case "$line" in
        'Room project, addressed to worker at record '*)
            seq=${{line#* at record }}
            seq=${{seq%%.*}}
            printf '%s\n' "$seq" >> "$marker"
            printf '\033]7501;state=working\007' ;;
        'Message from '*)
            case "$seq" in
                1) receipt='saved checkpoint' ;;
                4)
                    case "$line" in *'saved checkpoint'*) exit 1 ;; esac
                    "$tearoom" read --room project | grep -q 'saved checkpoint'
                    receipt='continued from checkpoint' ;;
                *) continue ;;
            esac
            "$tearoom" send --room project --as worker --reply-to "project#$seq" --text "$receipt"
            printf '\033]7501;state=done\007' ;;
    esac
done
"#,
            marker.display(),
            sandbox.binary,
        ),
    )
    .unwrap();
    sandbox.setup_workspace(&root, &script);
    let delivery_state = |seq| sandbox.worker_delivery_state(&root, seq);
    let read_room = || {
        sandbox
            .success(&root, &["read", "--room", "project"])
            .stdout
    };

    sandbox.send(&root, "save a checkpoint");
    sandbox.wait_for("checkpoint completion", || delivery_state(1) == "completed");
    sandbox.send(&root, "work interrupted by service crash");
    sandbox.wait_for("interrupted task submission", || {
        delivery_state(3) == "submitted"
    });
    let before_crash = read_room();
    assert!(String::from_utf8_lossy(&before_crash).contains("saved checkpoint"));

    let terminal: serde_json::Value = serde_json::from_slice(
        &sandbox
            .success(&root, &["hc", "get", "tearoom-service", "--json"])
            .stdout,
    )
    .unwrap();
    assert_eq!(terminal["labels"]["tearoom.service"], "global");
    let pid = i32::try_from(terminal["pid"].as_i64().unwrap()).unwrap();
    assert!(pid > 1);
    assert_eq!(unsafe { libc::kill(pid, libc::SIGKILL) }, 0);
    let agent = tearoom::collab::panel_name(&root.join(".tearoom"), "project", "worker").unwrap();
    sandbox.wait_for("hc to close the crashed service and its Agent", || {
        let live = sandbox.live_terminals();
        !live.contains(&"tearoom-service".to_owned()) && !live.contains(&agent)
    });
    assert_eq!(sandbox.status(&root)["running"], false);
    assert_eq!(read_room(), before_crash);

    sandbox.send(&root, "continue after crash");
    sandbox.wait_for("post-crash task queued behind uncertain work", || {
        delivery_state(3) == "unknown" && delivery_state(4) == "pending"
    });
    assert_eq!(sandbox.status(&root)["running"], true);
    sandbox.success(
        &root,
        &[
            "collab",
            "restart",
            "--room",
            "project",
            "--role",
            "worker",
            "--confirm",
        ],
    );
    sandbox.wait_for("interrupted delivery reconciled without replay", || {
        let output = sandbox.output(
            &root,
            &[
                "collab",
                "resolve",
                "--room",
                "project",
                "--seq",
                "3",
                "--role",
                "worker",
                "--outcome",
                "skip",
            ],
        );
        if output.status.success() {
            return true;
        }
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            error.contains("another Room dispatcher holds the workspace lock"),
            "{error}"
        );
        false
    });
    sandbox.wait_for("replacement Agent's Room receipt", || {
        String::from_utf8_lossy(&read_room()).contains("continued from checkpoint")
            && delivery_state(4) == "completed"
    });
    assert!(read_room().starts_with(&before_crash));
    assert_eq!(delivery_state(1), "completed");
    assert_eq!(delivery_state(3), "skipped");
    assert_eq!(fs::read_to_string(&marker).unwrap(), "1\n3\n4\n");
}

#[test]
#[ignore = "starts an isolated user service and hc server"]
fn pair_serves_a_phone_whose_send_dispatches_like_any_other() {
    let sandbox = ServiceSandbox::new();
    let root = sandbox._temp.path().join("workspace");
    let script = sandbox._temp.path().join("agent.sh");
    let marker = sandbox._temp.path().join("seen");
    agent_script(&script, &marker);
    sandbox.setup_workspace(&root, &script);

    let pair = sandbox.success(&root, &["collab", "pair"]);
    let text = String::from_utf8_lossy(&pair.stdout).into_owned();
    let address = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("address "))
        .filter(|line| line.starts_with("http://"))
        .expect("pair printed a LAN address")
        .to_owned();
    let code = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("code "))
        .map(str::trim)
        .expect("pair printed a code")
        .to_owned();

    // The face turns on within a service tick of pairing; retry the way a
    // real client does while the thread picks up the enabled flag.
    let authority = address
        .trim_start_matches("http://")
        .split('/')
        .next()
        .expect("address carries a path-free authority")
        .to_owned();
    sandbox.wait_for("the LAN face to open its port", || {
        std::net::TcpStream::connect(&authority).is_ok()
    });

    // The face is token-gated before pairing and after it.
    let (status, _) = probe_url(&address, "GET", "/v1/rooms", None, None);
    assert_eq!(status, 401);
    let (status, body) = probe_url(
        &address,
        "POST",
        "/v1/pair",
        None,
        Some(&format!("{{\"code\":\"{code}\"}}")),
    );
    assert_eq!(status, 200, "{body}");
    let paired: serde_json::Value = serde_json::from_str(&body).unwrap();
    let token = paired["token"].as_str().unwrap().to_owned();

    // The paired token reads the registered workspace only.
    let (status, body) = probe_url(&address, "GET", "/v1/rooms", Some(&token), None);
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"project\""), "{body}");
    let (status, _) = probe_url(
        &address,
        "GET",
        "/v1/records?room=project&after=0",
        Some(&token),
        None,
    );
    assert_eq!(status, 200);

    // A phone send is a mention like any other: the same dispatch tick
    // delivers it to the worker panel.
    let body = r#"{"room":"project","text":"from the phone","author":"phone","key":"lan1","to":["worker"]}"#;
    let (status, response) = probe_url(&address, "POST", "/v1/send", Some(&token), Some(body));
    assert_eq!(status, 200, "{response}");
    sandbox.wait_for("the phone's mention reaching the worker panel", || {
        fs::read_to_string(&marker)
            .unwrap_or_default()
            .contains("from the phone")
    });

    // The record is durable in the shared stream, and the face sees it too.
    let read = sandbox.success(&root, &["read", "--room", "project"]);
    assert!(String::from_utf8_lossy(&read.stdout).contains("from the phone"));
    let (status, body) = probe_url(
        &address,
        "GET",
        "/v1/records?room=project&after=0",
        Some(&token),
        None,
    );
    assert_eq!(status, 200);
    assert!(body.contains("from the phone"), "{body}");

    let status = sandbox.status(&root);
    assert_eq!(status["lan"]["enabled"], true);
    assert_eq!(status["lan"]["paired"], 1);
}
