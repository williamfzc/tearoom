//! Optional contract smoke against an isolated local hc runtime and test shell.
#![cfg(unix)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};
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

    let term = client
        .call(
            "terminal.run",
            serde_json::json!({
                "name":"direct-probe","argv":["/bin/sh", script.to_str().unwrap()]
            }),
            timeout,
        )
        .unwrap();
    let address = term["address"].as_str().unwrap_or("direct-probe");
    let status = || {
        client
            .call(
                "terminal.get",
                serde_json::json!({"terminal":address}),
                timeout,
            )
            .unwrap()["status"]["state"]
            .clone()
    };
    let deadline = Instant::now() + timeout;
    while status() != "idle" {
        assert!(Instant::now() < deadline, "hc idle was not observed");
        std::thread::sleep(Duration::from_millis(50));
    }
    let (snapshot, mut events) = client
        .subscribe_events(serde_json::json!({}), timeout)
        .unwrap();
    assert!(snapshot["terminals"]
        .as_array()
        .unwrap()
        .iter()
        .any(|terminal| {
            terminal["address"] == address && terminal["status"]["state"] == "idle"
        }));
    let result = client
        .call(
            "terminal.send",
            serde_json::json!({
                "terminal":address,"text":"first task","if":"idle"
            }),
            timeout,
        )
        .unwrap();
    assert_eq!(result["started"], true);
    let err = client
        .call(
            "terminal.send",
            serde_json::json!({
                "terminal":address,"text":"must not be sent","if":"idle"
            }),
            timeout,
        )
        .unwrap_err();
    assert!(err.is_retryable_submit_rejection(), "{err}");
    let mut words = Vec::new();
    let deadline = Instant::now() + timeout;
    while words.len() < 2 {
        assert!(
            Instant::now() < deadline,
            "missing hc status events: {words:?}"
        );
        for event in events.drain().unwrap() {
            let params = &event["params"];
            if params["terminal"] == address && params["type"] == "status" {
                if let Some(state) = params["data"]["status"]["state"].as_str() {
                    words.push(state.to_owned());
                }
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(words, ["working", "done"]);
    client
        .call(
            "terminal.kill",
            serde_json::json!({"terminal":address}),
            timeout,
        )
        .unwrap();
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

    let client = HcClient::new(&sock);
    let send = || {
        client
            .call(
                "terminal.send",
                serde_json::json!({
                    "terminal":"tr-panel","text":"hello","if":"idle"
                }),
                Duration::from_secs(2),
            )
            .unwrap_err()
    };
    assert!(send().is_retryable_submit_rejection());
    assert!(!send().is_retryable_submit_rejection());
    server.join().unwrap();
}
