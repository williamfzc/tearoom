//! The hc runtime boundary for launching and addressing Bot terminals.
#[path = "runtime_cleanup.rs"]
mod cleanup;
#[path = "runtime_launch.rs"]
mod launch;
use super::terminal_report;
use crate::core::Bot;
use crate::hc::HcClient;
use anyhow::{bail, Context, Result};
pub use cleanup::WorkspaceStop;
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
    fn launch_task(
        &self,
        _panel: &str,
        _task_id: &str,
        _project_id: &str,
        _bot: &Bot,
        _workspace_root: &Path,
    ) -> Result<()> {
        Ok(())
    }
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
    /// Live `(Task, Bot)` side-thread terminals owned by this workspace as
    /// `(panel_name, address)` pairs, so orphan panels can be reclaimed.
    fn live_task_bot_terminals(&self) -> Result<Vec<(String, String)>> {
        Ok(Vec::new())
    }
    fn stop_project(&self, project_id: &str) -> Result<Vec<String>>;
    fn submit(&self, panel: &str, task: &str, status: PanelStatus) -> Result<SubmitResult>;
    /// Nudge a working terminal now; a refusal leaves the message to the pump.
    fn submit_follow_up(&self, _panel: &str, _text: &str) -> Result<SubmitResult> {
        Ok(SubmitResult::default())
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
    pub caller: Option<String>,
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
                Err(crate::hc::HcError::Connect(error))
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                    ) =>
                {
                    return Ok(Vec::new())
                }
                Err(error) => return Err(error.into()),
            };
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

    fn launch_task(
        &self,
        panel: &str,
        task_id: &str,
        project_id: &str,
        bot: &Bot,
        workspace_root: &Path,
    ) -> Result<()> {
        self.launch_task_bot(panel, task_id, project_id, bot, workspace_root)
    }

    fn stop(&self, panel: &str) -> Result<()> {
        match self
            .client
            .call_existing("terminal.kill", json!({"terminal": panel}), self.timeout)
        {
            Ok(_) => Ok(()),
            Err(error) if error.is_not_found() => Ok(()),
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

    fn live_task_bot_terminals(&self) -> Result<Vec<(String, String)>> {
        let Some(label) = self.workspace_label.as_deref() else {
            return Ok(Vec::new());
        };
        Ok(self
            .live_terminals()?
            .into_iter()
            .filter_map(|t| {
                let name = t["name"].as_str()?;
                let labels = &t["labels"];
                if t["state"] != "live"
                    || !name.starts_with("tr-t-")
                    || labels["tearoom.workspace"].as_str() != Some(label)
                    || labels["tearoom.task"].as_str().is_none()
                    || labels["tearoom.bot"].as_str().is_none()
                {
                    return None;
                }
                Some((name.to_owned(), t["address"].as_str()?.to_owned()))
            })
            .collect())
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

    fn exited(&self, panel: &str) -> Result<Option<String>> {
        let got =
            self.client
                .call_existing("terminal.get", json!({"terminal": panel}), self.timeout);
        let term = match got {
            Ok(term) if term["state"].as_str() == Some("live") => return Ok(None),
            Ok(term) => term,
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
