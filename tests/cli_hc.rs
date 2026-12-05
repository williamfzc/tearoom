//! Optional lifecycle proof for the embedded hc CLI and an isolated shell.
#![cfg(unix)]
use std::fs;
use std::path::PathBuf;
use std::process::Command;

struct EmbeddedHc {
    binary: &'static str,
    socket: PathBuf,
    config: PathBuf,
    state: PathBuf,
    home: PathBuf,
    session: String,
}

impl EmbeddedHc {
    fn command(&self) -> Command {
        let mut command = Command::new(self.binary);
        command
            .env("HC_SESSION", &self.session)
            .env("HC_SOCKET", &self.socket)
            .env("XDG_CONFIG_HOME", &self.config)
            .env("XDG_STATE_HOME", &self.state)
            .env("HOME", &self.home)
            .env("PATH", "/usr/bin:/bin");
        command
    }

    fn run(&self, args: &[&str]) -> std::process::Output {
        self.command().args(args).output().unwrap()
    }
}

impl Drop for EmbeddedHc {
    fn drop(&mut self) {
        let _ = self.run(&["hc", "kill", "tearoom-restart-probe", "--json"]);
        let _ = self.run(&["hc", "server", "stop", "--json"]);
        let _ = fs::remove_file(&self.socket);
    }
}

#[test]
#[ignore = "starts an isolated hc core and terminal"]
fn embedded_hc_runs_and_keeps_a_terminal_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let binary = env!("CARGO_BIN_EXE_tearoom");
    let hc = EmbeddedHc {
        binary,
        socket: PathBuf::from(format!("/tmp/tr-hc-{}.sock", std::process::id())),
        config: dir.path().join("config"),
        state: dir.path().join("state"),
        home: dir.path().join("home"),
        session: format!("tearoom-restart-{}", std::process::id()),
    };
    let original = fs::read(binary).unwrap();

    let refused = hc.run(&["hc", "update", "--json"]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("update Tearoom instead"));
    assert_eq!(fs::read(binary).unwrap(), original);

    let started = hc.run(&["hc", "ls", "--json"]);
    assert!(
        started.status.success(),
        "{}",
        String::from_utf8_lossy(&started.stderr)
    );
    let run = hc.run(&[
        "hc",
        "run",
        "--bg",
        "--name",
        "tearoom-restart-probe",
        "--no-parent",
        "/bin/sh",
        "-c",
        "echo EMBEDDED-TERMINAL; exec sleep 3600",
    ]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );

    let read = hc.run(&["hc", "read", "tearoom-restart-probe", "--lines", "10"]);
    assert!(
        read.status.success(),
        "{}",
        String::from_utf8_lossy(&read.stderr)
    );
    assert!(String::from_utf8_lossy(&read.stdout).contains("EMBEDDED-TERMINAL"));

    let restart = hc.run(&["hc", "server", "restart", "--json"]);
    assert!(
        restart.status.success(),
        "{}",
        String::from_utf8_lossy(&restart.stderr)
    );
    let read_after_restart = hc.run(&["hc", "read", "tearoom-restart-probe", "--lines", "10"]);
    assert!(
        read_after_restart.status.success(),
        "{}",
        String::from_utf8_lossy(&read_after_restart.stderr)
    );
    assert!(String::from_utf8_lossy(&read_after_restart.stdout).contains("EMBEDDED-TERMINAL"));

    let killed = hc.run(&["hc", "kill", "tearoom-restart-probe", "--json"]);
    assert!(
        killed.status.success(),
        "{}",
        String::from_utf8_lossy(&killed.stderr)
    );
}
