//! Optional contract smoke against an isolated local hc runtime and test shell.
#![cfg(unix)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};
use tearoom::collab::runtime::{HcRuntime, PanelStatus, Runtime};
use tearoom::core::Bot;
use tearoom::hc::{HcClient, HcError};

struct HcSession {
    socket: PathBuf,
}
impl Drop for HcSession {
    fn drop(&mut self) {
        let _ = Command::new(env!("CARGO_BIN_EXE_tearoom"))
            .args(["hc", "server", "stop", "--json"])
            .output();
        let _ = fs::remove_file(&self.socket);
    }
}

#[test]
#[ignore = "starts an isolated hc core and terminal"]
fn direct_rpc_and_delivery_use_an_isolated_core() {
    let temp = tempfile::tempdir().unwrap();
    let socket = PathBuf::from(format!("/tmp/tearoom-hc-{}.sock", std::process::id()));
    std::env::set_var("HC_SESSION", format!("tearoom-test-{}", std::process::id()));
    std::env::set_var("HC_SOCKET", &socket);
    std::env::set_var("XDG_CONFIG_HOME", temp.path().join("config"));
    std::env::set_var("XDG_STATE_HOME", temp.path().join("state"));
    let _session = HcSession { socket };

    let start = Command::new(env!("CARGO_BIN_EXE_tearoom"))
        .args(["hc", "ls", "--json"])
        .output()
        .unwrap();
    assert!(
        start.status.success(),
        "{}",
        String::from_utf8_lossy(&start.stderr)
    );

    let bot_id = "worker-12345678";
    fs::create_dir_all(temp.path().join("bots").join(bot_id)).unwrap();
    let script = temp.path().join("agent.sh");
    fs::write(
        &script,
        "#!/bin/sh\nprintf '\\033]7501;state=idle\\007'\nwhile IFS= read -r line; do\n  printf '\\033]7501;state=working\\007'\n  sleep 1\n  printf '\\033]7501;state=done\\007'\ndone\n",
    )
    .unwrap();
    let client = HcClient::from_env().unwrap();
    let timeout = Duration::from_secs(15);
    let list = client
        .call("terminal.list", serde_json::json!({"all": false}), timeout)
        .unwrap();
    assert!(list["terminals"].as_array().unwrap().is_empty());
    assert!(matches!(
        client.call(
            "terminal.get",
            serde_json::json!({"terminal": "missing"}),
            timeout
        ),
        Err(HcError::Remote(_))
    ));

    let runtime = HcRuntime {
        client,
        timeout,
        workspace_label: Some("isolated-rpc-test".into()),
        caller: None,
    };
    let bot = Bot {
        id: bot_id.into(),
        name: "worker".into(),
        command: vec!["sh".into(), script.to_string_lossy().into_owned()],
        created: String::new(),
    };
    runtime
        .launch("direct-probe", "project", &bot, temp.path())
        .unwrap();
    let deadline = Instant::now() + timeout;
    while runtime.status("direct-probe").unwrap() != PanelStatus::Idle {
        assert!(Instant::now() < deadline, "hc idle was not observed");
        std::thread::sleep(Duration::from_millis(50));
    }
    let result = runtime
        .submit("direct-probe", "first task", PanelStatus::Idle)
        .unwrap();
    assert!(result.accepted);
    assert_eq!(result.started, Some(true));
    assert!(matches!(
        runtime.status("direct-probe").unwrap(),
        PanelStatus::Idle | PanelStatus::Working | PanelStatus::Done
    ));
    runtime.stop("direct-probe").unwrap();

    let blocked = Bot {
        command: vec![
            "sh".into(),
            "-c".into(),
            "printf 'Choose a release target.\\n\\033]7501;state=blocked:kind=question\\007'; sleep 30".into(),
        ],
        ..bot
    };
    runtime
        .launch("blocked-probe", "project", &blocked, temp.path())
        .unwrap();
    let deadline = Instant::now() + timeout;
    while runtime.status("blocked-probe").unwrap() != PanelStatus::Blocked {
        assert!(Instant::now() < deadline, "hc blockage was not observed");
        std::thread::sleep(Duration::from_millis(50));
    }
    runtime.stop("blocked-probe").unwrap();
}

#[test]
fn submit_retries_unavailable_nothing_typed_and_errors_on_unknown_rejection() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    let temp = tempfile::tempdir().unwrap();
    let sock = temp.path().join("mock-hc.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    let server = std::thread::spawn(move || {
        let replies = [
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"data":{"hint":"nothing was typed; check hc read t2, then retry","kind":"unavailable"},"message":"t2 is still starting: its output has not settled"}}"#,
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"data":{"kind":"internal"},"message":"terminal write interrupted"}}"#,
        ];
        for reply in replies {
            let (mut stream, _) = listener.accept().unwrap();
            let mut req = String::new();
            BufReader::new(&stream).read_line(&mut req).unwrap();
            writeln!(stream, "{reply}").unwrap();
        }
    });

    let runtime = HcRuntime {
        client: HcClient::new(&sock),
        timeout: Duration::from_secs(2),
        workspace_label: None,
        caller: None,
    };
    let pending = runtime
        .submit("tr-panel", "hello", PanelStatus::Idle)
        .unwrap();
    assert!(pending.pending);
    assert!(!pending.accepted);
    assert!(runtime
        .submit("tr-panel", "hello", PanelStatus::Idle)
        .is_err());
    server.join().unwrap();
}
