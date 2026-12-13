use super::*;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;

#[test]
fn quit_state_machine_prevents_reentry_and_allows_final_exit() {
    let quit = QuitCoordinator::new(false);
    assert!(quit.should_hide_on_close_for_platform(true));
    assert!(!quit.should_hide_on_close_for_platform(false));

    assert_eq!(quit.on_exit_requested(), ExitDecision::StartQuit);
    assert!(!quit.should_hide_on_close_for_platform(true));
    assert_eq!(quit.on_exit_requested(), ExitDecision::AlreadyInProgress);
    assert!(!quit.begin_explicit_quit());

    // User cancels confirmation -> returns to IDLE.
    quit.cancel_quit();
    assert!(quit.should_hide_on_close_for_platform(true));
    assert!(quit.begin_explicit_quit());
    assert_eq!(quit.on_exit_requested(), ExitDecision::AlreadyInProgress);

    quit.mark_cleaning();
    assert_eq!(quit.on_exit_requested(), ExitDecision::AlreadyInProgress);

    quit.mark_ready_to_exit();
    assert_eq!(quit.on_exit_requested(), ExitDecision::AllowExit);
}

#[test]
fn confirmation_message_triggers_only_for_active_workers() {
    assert_eq!(quit_confirmation_message(0), None);
    assert!(quit_confirmation_message(1)
        .unwrap()
        .contains("1 active Worker is"));
    assert!(quit_confirmation_message(3)
        .unwrap()
        .contains("3 active Workers are"));
}

#[test]
fn active_worker_count_reads_isolated_store() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(active_worker_count_in(dir.path()), 0);

    let store = Store::open_or_init(dir.path()).unwrap();
    let project = store.create_project("Demo", &[]).unwrap();
    let task = store.create_task(&project.id, "T1", "", &[]).unwrap();
    assert_eq!(active_worker_count_in(dir.path()), 0);

    let w1 = store
        .spawn_worker(&tearoom::store::workers::WorkerSpawn {
            task: task.id.clone(),
            command: vec!["/bin/true".into()],
            cwd: "/".into(),
            prompt: "check".into(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(active_worker_count_in(dir.path()), 1);

    store
        .settle_worker(
            &w1.id,
            tearoom::core::WorkerState::Done,
            Some(0),
            None,
            None,
        )
        .unwrap();
    assert_eq!(active_worker_count_in(dir.path()), 0);
}

#[cfg(unix)]
fn mock_hc(
    replies: Vec<Value>,
) -> (
    tempfile::TempDir,
    HcClient,
    std::thread::JoinHandle<Vec<Value>>,
) {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("mock-hc.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    listener.set_nonblocking(true).unwrap();
    let handle = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for reply in replies {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(
                            Instant::now() < deadline,
                            "mock_hc timed out waiting for client call"
                        );
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(e) => panic!("mock_hc accept failed: {e}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            seen.push(serde_json::from_str(&line).unwrap());
            writeln!(stream, "{reply}").unwrap();
        }
        seen
    });
    (dir, HcClient::new(&sock), handle)
}

#[cfg(unix)]
#[test]
fn cleanup_removes_finished_tearoom_records_and_stops_hc_when_empty() {
    let (_dir, client, server) = mock_hc(vec![
        json!({"jsonrpc": "2.0", "id": 1, "result": {"terminals": []}}),
        json!({"jsonrpc": "2.0", "id": 1, "result": {"terminals": [
            {"address": "t1", "name": "tearoom-service", "state": "finished", "labels": {"tearoom.service": "global"}},
            {"address": "t2", "name": "tr-w-1", "state": "finished", "labels": {"tearoom.workspace": "ws-1"}},
            {"address": "t3", "name": "zsh", "state": "finished", "labels": {"herdr.space": "s1"}}
        ]}}),
        json!({"jsonrpc": "2.0", "id": 1, "result": {"removed": true}}),
        json!({"jsonrpc": "2.0", "id": 1, "result": {"removed": true}}),
        json!({"jsonrpc": "2.0", "id": 1, "result": {"terminals": []}}),
        json!({"jsonrpc": "2.0", "id": 1, "result": {"stopped": true}}),
    ]);
    cleanup_hc_after_service_stop(&client, Some("ws-1"));
    let calls = server.join().unwrap();
    let methods: Vec<&str> = calls
        .iter()
        .map(|c| c["method"].as_str().unwrap())
        .collect();
    assert_eq!(
        methods,
        vec![
            "terminal.list",
            "terminal.list",
            "terminal.rm",
            "terminal.rm",
            "terminal.list",
            "server.stop",
        ]
    );
    assert_eq!(calls[2]["params"]["terminal"], "t1");
    assert_eq!(calls[3]["params"]["terminal"], "t2");
}

#[cfg(unix)]
#[test]
fn cleanup_leaves_shared_hc_running_when_herdr_terminal_is_live() {
    let (_dir, client, server) = mock_hc(vec![
        json!({"jsonrpc": "2.0", "id": 1, "result": {"terminals": [
            {"address": "t8", "name": "zsh", "state": "live", "labels": {"herdr.space": "s1", "herdr.tab": "tab1"}}
        ]}}),
        json!({"jsonrpc": "2.0", "id": 1, "result": {"terminals": [
            {"address": "t1", "name": "tearoom-service", "state": "finished", "labels": {"tearoom.service": "global"}},
            {"address": "t8", "name": "zsh", "state": "live", "labels": {"herdr.space": "s1", "herdr.tab": "tab1"}}
        ]}}),
        json!({"jsonrpc": "2.0", "id": 1, "result": {"removed": true}}),
        json!({"jsonrpc": "2.0", "id": 1, "result": {"terminals": [
            {"address": "t8", "name": "zsh", "state": "live", "labels": {"herdr.space": "s1", "herdr.tab": "tab1"}}
        ]}}),
    ]);
    cleanup_hc_after_service_stop(&client, Some("ws-1"));
    let calls = server.join().unwrap();
    let methods: Vec<&str> = calls
        .iter()
        .map(|c| c["method"].as_str().unwrap())
        .collect();
    assert_eq!(
        methods,
        vec![
            "terminal.list",
            "terminal.list",
            "terminal.rm",
            "terminal.list"
        ]
    );
    assert_eq!(calls[2]["params"]["terminal"], "t1");
}
