//! The hc runtime boundary for launching and addressing Bot terminals.
#[path = "runtime_cleanup.rs"]
mod cleanup;
#[path = "runtime_launch.rs"]
mod launch;
use super::terminal_report;
use crate::core::Bot;
use crate::hc::HcClient;
use anyhow::{bail, Context, Result};
pub use cleanup::{
    is_tearoom_terminal, is_workspace_or_service_terminal, is_workspace_terminal, should_stop_hc,
    WorkspaceStop,
};
pub use launch::stable_label;
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelStatus {
    Missing,
    Idle,
    Done,
    Working,
    Blocked,
    Unknown,
}

impl PanelStatus {
    fn reported(terminal: &Value) -> Self {
        match terminal_report(terminal).state {
            Some("idle") => Self::Idle,
            Some("done") => Self::Done,
            Some("working") => Self::Working,
            Some("blocked" | "error") => Self::Blocked,
            _ => Self::Unknown,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Idle => "idle",
            Self::Done => "done",
            Self::Working => "working",
            Self::Blocked => "blocked",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SubmitResult {
    pub accepted: bool,
    pub started: Option<bool>,
    pub pending: bool,
}

pub trait Runtime {
    fn status(&self, panel: &str) -> Result<PanelStatus>;
    fn launch(&self, panel: &str, project_id: &str, bot: &Bot, workspace_root: &Path)
        -> Result<()>;
    fn stop(&self, panel: &str) -> Result<()>;
    fn bot_terminal(
        &self,
        panel: &str,
        _project: &str,
        _bot: &str,
    ) -> Result<Option<(String, PanelStatus)>> {
        let status = self.status(panel)?;
        Ok((status != PanelStatus::Missing).then(|| (panel.to_owned(), status)))
    }
    fn task_bot_terminal(
        &self,
        panel: &str,
        _task_id: &str,
        _bot: &str,
    ) -> Result<Option<(String, PanelStatus)>> {
        let status = self.status(panel)?;
        Ok((status != PanelStatus::Missing).then(|| (panel.to_owned(), status)))
    }
    fn stop_project(&self, project_id: &str) -> Result<Vec<String>>;
    fn submit(&self, panel: &str, task: &str, status: PanelStatus) -> Result<SubmitResult>;
    /// Nudge a working terminal now; a refusal leaves the message to the pump.
    fn submit_follow_up(&self, _panel: &str, _text: &str) -> Result<SubmitResult> {
        Ok(SubmitResult::default())
    }

    /// Send an interrupt (`Esc` for status-reporting CLIs, else `Ctrl+C`) to a
    /// working terminal and return the raw `hc` outcome string when available.
    fn interrupt(&self, _panel: &str) -> Result<Option<String>> {
        Ok(None)
    }

    /// Exit evidence for a finished panel, if hc still retains it.
    fn exited(&self, _panel: &str) -> Result<Option<String>> {
        Ok(None)
    }
}

pub struct HcRuntime {
    pub client: HcClient,
    pub timeout: Duration,
    pub workspace_label: Option<String>,
    /// When true (service pumps), unreachable `hc` errors propagate instead of
    /// collapsing to empty terminal lists or `None`.
    pub strict_hc: bool,
}

impl HcRuntime {
    fn call(&self, method: &str, params: Value) -> Result<Value> {
        Ok(self.client.call(method, params, self.timeout)?)
    }

    fn send_terminal(&self, params: Value) -> Result<SubmitResult> {
        let result = match self.client.call("terminal.send", params, self.timeout) {
            Ok(result) => result,
            Err(err) if err.is_retryable_submit_rejection() => {
                return Ok(SubmitResult {
                    pending: true,
                    ..Default::default()
                });
            }
            Err(err) => return Err(err.into()),
        };
        let started = result["started"].as_bool();
        Ok(SubmitResult {
            accepted: started != Some(false),
            started,
            pending: false,
        })
    }

    fn live_terminals(&self) -> Result<Vec<Value>> {
        let mut list =
            match self
                .client
                .call_existing("terminal.list", json!({"all": false}), self.timeout)
            {
                Ok(listed) => listed,
                Err(error) if !self.strict_hc && error.is_unreachable() => return Ok(Vec::new()),
                Err(error) => return Err(error.into()),
            };
        serde_json::from_value(list["terminals"].take()).context("invalid hc terminal list")
    }

    /// List terminals carrying this workspace's label, strictly propagating `hc` errors.
    pub fn workspace_terminals(&self, all: bool) -> Result<Vec<Value>> {
        let Some(label) = self.workspace_label.as_deref() else {
            return Ok(Vec::new());
        };
        let mut list = self.client.call_existing(
            "terminal.list",
            json!({"all": all, "labels": {"tearoom.workspace": label}}),
            self.timeout,
        )?;
        serde_json::from_value(list["terminals"].take()).context("invalid hc terminal list")
    }
}

impl Runtime for HcRuntime {
    fn status(&self, panel: &str) -> Result<PanelStatus> {
        let live = self.live_terminals()?;
        Ok(live
            .iter()
            .find(|t| t["name"] == panel && t["state"] == "live")
            .map_or(PanelStatus::Missing, PanelStatus::reported))
    }

    fn launch(
        &self,
        panel: &str,
        project_id: &str,
        bot: &Bot,
        workspace_root: &Path,
    ) -> Result<()> {
        self.launch_project_bot(panel, project_id, bot, workspace_root)
    }

    fn stop(&self, panel: &str) -> Result<()> {
        let killed = match self.client.call_existing(
            "terminal.kill",
            json!({"terminal": panel}),
            self.timeout,
        ) {
            Ok(term) => term,
            Err(error) if error.is_not_found() => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        let target = killed["address"].as_str().unwrap_or(panel);
        match self
            .client
            .call_existing("terminal.rm", json!({"terminal": target}), self.timeout)
        {
            Ok(_) => Ok(()),
            Err(error) if error.is_not_found() || error.is_live() => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    fn bot_terminal(
        &self,
        panel: &str,
        project: &str,
        bot: &str,
    ) -> Result<Option<(String, PanelStatus)>> {
        self.lookup_bot_terminal(panel, "tearoom.project", project, bot)
    }

    fn task_bot_terminal(
        &self,
        panel: &str,
        task_id: &str,
        bot: &str,
    ) -> Result<Option<(String, PanelStatus)>> {
        self.lookup_bot_terminal(panel, "tearoom.task", task_id, bot)
    }

    fn stop_project(&self, project_id: &str) -> Result<Vec<String>> {
        let Some(label) = self.workspace_label.as_deref() else {
            return Ok(Vec::new());
        };
        let project_label = stable_label(project_id);
        let terminals = self.live_terminals()?;
        let parents: Vec<&Value> = terminals
            .iter()
            .filter(|t| {
                t["labels"]["tearoom.workspace"].as_str() == Some(label)
                    && t["labels"]["tearoom.project"].as_str() == Some(project_label.as_str())
            })
            .collect();
        let res = self.kill_panels_and_children(&terminals, &parents)?;
        if !res.failed.is_empty() {
            bail!("{}", res.failed.join("; "));
        }
        Ok(res.stopped)
    }

    fn submit(&self, panel: &str, task: &str, status: PanelStatus) -> Result<SubmitResult> {
        if !matches!(
            status,
            PanelStatus::Idle | PanelStatus::Done | PanelStatus::Unknown
        ) {
            return Ok(SubmitResult {
                pending: true,
                ..Default::default()
            });
        }
        let mut params = json!({"terminal": panel, "text": task});
        if status == PanelStatus::Idle {
            params["if"] = json!("idle");
        }
        self.send_terminal(params)
    }

    fn submit_follow_up(&self, panel: &str, text: &str) -> Result<SubmitResult> {
        // `if: working` is a guard, not a wait: a refusal just leaves it to the pump.
        self.send_terminal(json!({"terminal": panel, "text": text, "if": "working"}))
    }

    fn interrupt(&self, panel: &str) -> Result<Option<String>> {
        let result = self.client.call_existing(
            "terminal.interrupt",
            json!({"terminal": panel}),
            self.timeout,
        )?;
        Ok(result["outcome"]
            .as_str()
            .or_else(|| result["status"].as_str())
            .or_else(|| result["state"].as_str())
            .map(str::to_owned))
    }

    fn exited(&self, panel: &str) -> Result<Option<String>> {
        let got =
            self.client
                .call_existing("terminal.get", json!({"terminal": panel}), self.timeout);
        let term = match got {
            Ok(term) if term["state"].as_str() == Some("live") => return Ok(None),
            Ok(term) => term,
            Err(error) if self.strict_hc && error.is_unreachable() => return Err(error.into()),
            // A terminal that cannot be found or read reports no exit.
            Err(_) => return Ok(None),
        };
        let code = match term["exit_code"].as_i64() {
            Some(code) => code.to_string(),
            None => format!("signal {}", term["signal"].as_i64().unwrap_or(0)),
        };
        Ok(Some(code))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::collab::worker_runtime::WorkerRuntime;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    fn mock_hc(
        replies: Vec<&'static str>,
    ) -> (
        tempfile::TempDir,
        HcRuntime,
        std::thread::JoinHandle<Vec<Value>>,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("mock-hc.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for reply in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                seen.push(serde_json::from_str(&line).unwrap());
                writeln!(stream, "{reply}").unwrap();
            }
            seen
        });
        let runtime = HcRuntime {
            client: HcClient::new(&sock),
            timeout: Duration::from_secs(2),
            workspace_label: Some("ws".into()),
            strict_hc: false,
        };
        (dir, runtime, server)
    }

    #[test]
    fn hc_runtime_stop_kills_then_removes_by_returned_address() {
        let (_dir, runtime, server) = mock_hc(vec![
            r#"{"jsonrpc":"2.0","id":1,"result":{"address":"t42","state":"finished"}}"#,
            r#"{"jsonrpc":"2.0","id":1,"result":{"removed":true}}"#,
            r#"{"jsonrpc":"2.0","id":1,"result":{"address":"t43","state":"live"}}"#,
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"data":{"kind":"live"},"message":"live"}}"#,
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"data":{"kind":"not_found"},"message":"not_found"}}"#,
        ]);
        runtime.stop("tr-bot-1").unwrap();
        runtime.stop("t43").unwrap();
        runtime.stop("t-gone").unwrap();

        let calls = server.join().unwrap();
        let summary: Vec<(&str, &str)> = calls
            .iter()
            .map(|c| {
                (
                    c["method"].as_str().unwrap(),
                    c["params"]["terminal"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                ("terminal.kill", "tr-bot-1"),
                ("terminal.rm", "t42"),
                ("terminal.kill", "t43"),
                ("terminal.rm", "t43"),
                ("terminal.kill", "t-gone"),
            ]
        );
    }

    #[test]
    fn worker_remove_ignores_not_found_and_surfaces_live_for_retry() {
        let (_dir, runtime, server) = mock_hc(vec![
            r#"{"jsonrpc":"2.0","id":1,"result":{"removed":true}}"#,
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"data":{"kind":"not_found"},"message":"not_found"}}"#,
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"data":{"kind":"live"},"message":"live"}}"#,
        ]);
        runtime.remove_worker("t1").unwrap();
        runtime.remove_worker("t2").unwrap();
        assert!(runtime.remove_worker("t3").is_err());

        let calls = server.join().unwrap();
        assert_eq!(calls.len(), 3);
        assert!(calls.iter().all(|c| c["method"] == "terminal.rm"));
    }
}
