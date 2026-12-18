//! Local JSON-RPC client for the separate herdr-core runtime.
//! Delivery policy belongs to the collaboration layer, not this transport.

pub mod attach;
#[cfg(unix)]
pub mod events;
mod socket;

use serde_json::{json, Value};
use std::fmt;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Identifies whether an RPC may have reached hc when it failed.
#[derive(Debug)]
pub enum HcError {
    Configuration(String),
    Connect(io::Error),
    Startup(String),
    /// The core may have received some or all of the request; do not blindly retry.
    Submission(io::Error),
    /// The core may have executed the request even if its reply was not received.
    Response(io::Error),
    Protocol(String),
    Remote(Value),
    Unsupported,
}

impl HcError {
    pub fn timed_out(&self) -> bool {
        match self {
            Self::Connect(e) | Self::Submission(e) | Self::Response(e) => {
                matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                )
            }
            _ => false,
        }
    }

    /// A remote refusal that means the requested terminal does not exist.
    pub fn is_not_found(&self) -> bool {
        matches!(self, Self::Remote(error) if error["data"]["kind"] == "not_found")
    }

    /// A remote refusal that means the terminal is still live (e.g. `terminal.rm`).
    pub fn is_live(&self) -> bool {
        matches!(self, Self::Remote(error) if error["data"]["kind"] == "live")
    }

    /// A remote refusal where hc confirms nothing was typed and retry is safe.
    pub fn is_retryable_submit_rejection(&self) -> bool {
        matches!(self, Self::Remote(error)
            if matches!(error["data"]["kind"].as_str(), Some("status_mismatch" | "blocked"))
                || error["data"]["hint"].as_str().is_some_and(|hint| hint.starts_with("nothing was typed")))
    }

    /// True only when connecting to the hc socket failed with an unreachable
    /// transport error (never for Remote refusals or post-write uncertainty).
    pub fn is_unreachable(&self) -> bool {
        matches!(
            self,
            Self::Connect(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound
                        | io::ErrorKind::ConnectionRefused
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::BrokenPipe
                        | io::ErrorKind::ConnectionAborted
                )
        )
    }
}

/// Marker error indicating an `hc` operation could not reach the runtime.
#[derive(Debug)]
pub struct HcUnreachableError(pub String);

impl fmt::Display for HcUnreachableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "hc unreachable: {}", self.0)
    }
}

impl std::error::Error for HcUnreachableError {}

/// Returns true when any cause in `err` is an unreachable `hc` transport failure.
pub fn is_hc_unreachable(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        cause
            .downcast_ref::<HcError>()
            .is_some_and(HcError::is_unreachable)
            || cause.is::<HcUnreachableError>()
    })
}

impl fmt::Display for HcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Configuration(e) => write!(f, "invalid hc configuration: {e}"),
            Self::Connect(e) => write!(f, "cannot connect to hc: {e}"),
            Self::Startup(e) => write!(f, "cannot start hc: {e}"),
            Self::Submission(e) => write!(f, "hc request submission is uncertain: {e}"),
            Self::Response(e) => write!(f, "hc response is uncertain: {e}"),
            Self::Protocol(e) => write!(f, "invalid hc response: {e}"),
            Self::Remote(e) => write!(f, "hc rejected request: {e}"),
            Self::Unsupported => {
                write!(f, "hc local RPC transport is unsupported on this platform")
            }
        }
    }
}

impl std::error::Error for HcError {}

/// One connection and one request per call, like hc's short-lived client.
pub struct HcClient {
    socket: PathBuf,
    autostart: bool,
}

impl HcClient {
    pub fn new(socket: impl Into<PathBuf>) -> Self {
        Self {
            socket: socket.into(),
            autostart: false,
        }
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// Disable implicit core autostart so callers route outages through one recovery gate.
    pub fn without_autostart(mut self) -> Self {
        self.autostart = false;
        self
    }

    /// Use an existing runtime without starting a new one.
    pub fn call_existing(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, HcError> {
        let client = Self {
            socket: self.socket.clone(),
            autostart: false,
        };
        client.call(method, params, timeout)
    }

    /// Explicit recovery may start a stopped core even when automatic
    /// startup is disabled; ordinary calls still honor that switch.
    #[cfg(unix)]
    pub fn start(&self, timeout: Duration) -> Result<(), HcError> {
        start_hc(timeout)
    }

    /// The caller chooses a timeout appropriate to the method; no retry occurs here.
    #[cfg(unix)]
    pub fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, HcError> {
        use std::os::unix::net::UnixStream;
        let mut stream = match UnixStream::connect(&self.socket) {
            Ok(stream) => stream,
            Err(error)
                if self.autostart
                    && matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                    ) =>
            {
                start_hc(timeout)?;
                UnixStream::connect(&self.socket).map_err(HcError::Connect)?
            }
            Err(error) => return Err(HcError::Connect(error)),
        };
        stream
            .set_read_timeout(Some(timeout))
            .map_err(HcError::Connect)?;
        stream
            .set_write_timeout(Some(timeout))
            .map_err(HcError::Connect)?;
        let mut request =
            serde_json::to_vec(&json!({"jsonrpc":"2.0", "id":1, "method":method, "params":params}))
                .map_err(|e| HcError::Protocol(e.to_string()))?;
        request.push(b'\n');
        stream.write_all(&request).map_err(HcError::Submission)?;
        let mut line = String::new();
        if BufReader::new(stream)
            .read_line(&mut line)
            .map_err(HcError::Response)?
            == 0
        {
            return Err(HcError::Protocol(
                "core closed the connection without a response".into(),
            ));
        }
        let response: Value =
            serde_json::from_str(&line).map_err(|e| HcError::Protocol(e.to_string()))?;
        if response.get("id") != Some(&json!(1)) || response.get("jsonrpc") != Some(&json!("2.0")) {
            return Err(HcError::Protocol(
                "response id or JSON-RPC version did not match".into(),
            ));
        }
        if let Some(error) = response.get("error") {
            return Err(HcError::Remote(error.clone()));
        }
        response
            .get("result")
            .cloned()
            .ok_or_else(|| HcError::Protocol("missing result".into()))
    }

    #[cfg(not(unix))]
    pub fn call(
        &self,
        _method: &str,
        _params: Value,
        _timeout: Duration,
    ) -> Result<Value, HcError> {
        Err(HcError::Unsupported)
    }
}

#[cfg(unix)]
fn start_hc(timeout: Duration) -> Result<(), HcError> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::Instant;
    // Let hc resolve its own core startup and mismatched-session safeguards.
    let mut child =
        Command::new(std::env::current_exe().map_err(|error| HcError::Startup(error.to_string()))?)
            .args(["hc", "ls", "--json"])
            // An explicit recovery start has already passed its own confirmation.
            .env_remove("TEAROOM_HC_AUTOSTART")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| HcError::Startup(error.to_string()))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => {
                let mut buf = Vec::new();
                if let Some(stderr) = child.stderr.take() {
                    let _ = stderr.take(4096).read_to_end(&mut buf);
                }
                let detail = String::from_utf8_lossy(&buf);
                return Err(HcError::Startup(format_exit_error(status, &detail)));
            }
            Ok(None) if start.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(HcError::Startup("startup timed out".into()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(error) => return Err(HcError::Startup(error.to_string())),
        }
    }
}

#[cfg(unix)]
fn format_exit_error(status: std::process::ExitStatus, stderr: &str) -> String {
    let detail = stderr.trim();
    if detail.is_empty() {
        format!("hc ls exited with {status}")
    } else {
        format!("hc ls exited with {status}: {detail}")
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    fn socket() -> PathBuf {
        std::env::temp_dir().join(format!(
            "tr-hc-{}-{}.sock",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn socket_selection_matches_hc_precedence() {
        let path = |s: &str, e: Option<&str>, c: Option<&str>, r: Option<&str>| {
            socket::socket_path(
                s,
                e.map(Into::into),
                c.map(Into::into),
                r.map(Into::into),
                "/state".into(),
            )
            .unwrap()
        };
        assert_eq!(
            path("x", Some("/explicit"), Some("/config"), Some("/run")),
            PathBuf::from("/explicit")
        );
        assert_eq!(
            path("x", None, Some("/config"), Some("/run")),
            PathBuf::from("/config")
        );
        assert_eq!(
            path(" x ", None, None, Some("/run")),
            PathBuf::from("/run/herdr-core/x.sock")
        );
        assert_eq!(
            path("", None, None, None),
            PathBuf::from("/state/herdr-core/default/default.sock")
        );
        assert!(socket::socket_path("../bad", None, None, None, "/state".into()).is_err());
    }

    #[test]
    fn sends_one_json_rpc_request_and_returns_the_result() {
        let path = socket();
        let listener = UnixListener::bind(&path).unwrap();
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            let request: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(request["method"], "terminal.list");
            assert_eq!(request["params"], json!({"all": false}));
            stream
                .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"terminals\":[]}}\n")
                .unwrap();
        });
        let result = HcClient::new(&path)
            .call(
                "terminal.list",
                json!({"all": false}),
                Duration::from_secs(1),
            )
            .unwrap();
        assert_eq!(result["terminals"], json!([]));
        worker.join().unwrap();
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn distinguishes_connect_and_response_timeout() {
        let path = socket();
        assert!(matches!(
            HcClient::new(&path).call("terminal.list", json!({}), Duration::from_secs(1)),
            Err(HcError::Connect(_))
        ));
        let listener = UnixListener::bind(&path).unwrap();
        let worker = std::thread::spawn(move || {
            let (_stream, _) = listener.accept().unwrap();
            std::thread::sleep(Duration::from_millis(150));
        });
        let error = HcClient::new(&path)
            .call("terminal.send", json!({}), Duration::from_millis(25))
            .unwrap_err();
        assert!(matches!(error, HcError::Response(_)));
        assert!(error.timed_out());
        worker.join().unwrap();
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn startup_exit_error_includes_trimmed_stderr_when_present() {
        use std::os::unix::process::ExitStatusExt;
        let status = std::process::ExitStatus::from_raw(256);
        assert_eq!(
            format_exit_error(status, "  session mismatch\n"),
            format!("hc ls exited with {status}: session mismatch")
        );
        assert_eq!(
            format_exit_error(status, "  \n"),
            format!("hc ls exited with {status}")
        );
    }

    #[test]
    fn without_autostart_disables_implicit_start_and_classifies_unreachable() {
        let missing = socket();
        let client = HcClient::new(&missing).without_autostart();
        assert!(!client.autostart);
        let err = client
            .call("server.status", json!({}), Duration::from_millis(200))
            .unwrap_err();
        assert!(
            err.is_unreachable(),
            "expected unreachable Connect error, got {err}"
        );
        let wrapped: anyhow::Error = err.into();
        assert!(is_hc_unreachable(&wrapped));

        let marker: anyhow::Error = HcUnreachableError("socket missing".into()).into();
        assert!(is_hc_unreachable(&marker));

        assert!(!HcError::Configuration("bad".into()).is_unreachable());
        assert!(!HcError::Startup("exit".into()).is_unreachable());
        assert!(!HcError::Submission(io::Error::from(io::ErrorKind::BrokenPipe)).is_unreachable());
        assert!(!HcError::Response(io::Error::from(io::ErrorKind::TimedOut)).is_unreachable());
        assert!(!HcError::Protocol("eof".into()).is_unreachable());
        assert!(!HcError::Remote(json!({"code": -32000})).is_unreachable());
        assert!(!HcError::Unsupported.is_unreachable());
        assert!(
            !HcError::Connect(io::Error::from(io::ErrorKind::PermissionDenied)).is_unreachable()
        );
        assert!(
            HcError::Connect(io::Error::from(io::ErrorKind::ConnectionRefused)).is_unreachable()
        );
    }
}
