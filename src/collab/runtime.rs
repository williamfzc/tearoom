//! The hc runtime boundary: launching verbatim Bot commands, status queries, and child cleanup.
use super::terminal_report;
use crate::core::Bot;
use crate::hc::HcClient;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::collections::BTreeSet;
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

#[derive(Default)]
pub struct WorkspaceStop {
    pub stopped: Vec<String>,
    pub failed: Vec<String>,
}

pub trait Runtime {
    fn status(&self, panel: &str) -> Result<PanelStatus>;
    fn launch(&self, panel: &str, room_id: &str, bot: &Bot, workspace_root: &Path) -> Result<()>;
    fn stop(&self, panel: &str) -> Result<()>;
    fn stop_room(&self, room_id: &str) -> Result<Vec<String>>;
    fn submit(&self, panel: &str, task: &str, status: PanelStatus) -> Result<SubmitResult>;

    /// Why a finished panel ended (`"<exit>: <last line>"`); `None` if live or absent.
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

    pub fn stop_workspace(&self) -> Result<WorkspaceStop> {
        let Some(label) = self.workspace_label.as_deref() else {
            bail!("workspace identity is unavailable; refusing broad terminal cleanup");
        };
        let terminals = self.live_terminals()?;
        let parents: Vec<&Value> = terminals
            .iter()
            .filter(|t| t["labels"]["tearoom.workspace"].as_str() == Some(label))
            .collect();
        self.kill_panels_and_children(&terminals, &parents)
    }

    fn kill_panels_and_children(
        &self,
        all_live: &[Value],
        parents: &[&Value],
    ) -> Result<WorkspaceStop> {
        let parent_addrs: Vec<&str> = parents
            .iter()
            .filter_map(|t| t["address"].as_str())
            .collect();
        let mut names = BTreeSet::new();
        for t in parents {
            if let Some(name) = t["name"].as_str() {
                names.insert(name.to_owned());
            }
        }
        for t in all_live {
            let Some(addr) = t["address"].as_str() else {
                continue;
            };
            if parent_addrs
                .iter()
                .any(|p| addr.starts_with(&format!("{p}/")))
            {
                if let Some(name) = t["name"].as_str() {
                    names.insert(name.to_owned());
                }
            }
        }
        let mut result = WorkspaceStop::default();
        for panel in names {
            match self.client.call_existing(
                "terminal.kill",
                json!({"terminal": panel}),
                self.timeout,
            ) {
                Ok(_) => result.stopped.push(panel),
                Err(error) => result.failed.push(format!("{panel}: {error}")),
            }
        }
        Ok(result)
    }
}

impl Runtime for HcRuntime {
    fn status(&self, panel: &str) -> Result<PanelStatus> {
        Ok(self
            .live_terminals()?
            .iter()
            .find(|t| t["name"] == panel && t["state"] == "live")
            .map_or(PanelStatus::Missing, PanelStatus::reported))
    }

    fn launch(&self, panel: &str, room_id: &str, bot: &Bot, workspace_root: &Path) -> Result<()> {
        if bot.command.is_empty() {
            bail!("bot {:?} has no command", bot.name);
        }
        let prog = Path::new(&bot.command[0])
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        if prog == "codex" && !bot.command.iter().any(|a| a == "--no-daemon") {
            bail!("Codex command must include --no-daemon");
        }
        let mut argv = vec![
            "/usr/bin/env".to_owned(),
            format!("TEAROOM_ACTOR={}", bot.id),
            format!("TEAROOM_HOME={}", workspace_root.display()),
        ];
        argv.extend(bot.command.iter().cloned());
        let cwd = workspace_root.join("bots").join(&bot.id);
        let mut labels = json!({
            "tearoom.room": stable_label(room_id),
            "tearoom.bot": stable_label(&bot.id)
        });
        if let Some(workspace) = &self.workspace_label {
            labels["tearoom.workspace"] = json!(workspace);
        }
        let mut params = json!({
            "argv": argv,
            "name": panel,
            "cwd": cwd,
            "no_parent": self.caller.is_none(),
            "labels": labels
        });
        if let Some(caller) = &self.caller {
            params["caller"] = json!(caller);
        }
        self.call("terminal.run", params)?;
        Ok(())
    }

    fn stop(&self, panel: &str) -> Result<()> {
        self.call("terminal.kill", json!({"terminal": panel}))?;
        Ok(())
    }

    fn stop_room(&self, room_id: &str) -> Result<Vec<String>> {
        let Some(label) = self.workspace_label.as_deref() else {
            return Ok(Vec::new());
        };
        let room_lbl = stable_label(room_id);
        let terminals = self.live_terminals()?;
        let parents: Vec<&Value> = terminals
            .iter()
            .filter(|t| {
                t["labels"]["tearoom.workspace"].as_str() == Some(label)
                    && t["labels"]["tearoom.room"].as_str() == Some(room_lbl.as_str())
            })
            .collect();
        let res = self.kill_panels_and_children(&terminals, &parents)?;
        Ok(res.stopped)
    }

    fn submit(&self, panel: &str, task: &str, mut status: PanelStatus) -> Result<SubmitResult> {
        if status == PanelStatus::Done {
            status = self.status(panel)?;
        }
        if !matches!(status, PanelStatus::Idle | PanelStatus::Done) {
            return Ok(SubmitResult {
                pending: true,
                ..Default::default()
            });
        }
        let guard = (status == PanelStatus::Idle).then_some("idle");
        let result = match self.client.call(
            "terminal.send",
            json!({"terminal": panel, "text": task, "if": guard}),
            self.timeout,
        ) {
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
            accepted: started == Some(true),
            started,
            pending: false,
        })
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
        let page = json!({"terminal": panel, "lines": 20});
        let text = self
            .client
            .call_existing("terminal.read", page, self.timeout)
            .ok()
            .and_then(|read| read["text"].as_str().map(str::to_owned));
        let last = text.as_deref().and_then(|out| {
            out.lines()
                .rev()
                .map(str::trim)
                .find(|line| !line.is_empty())
        });
        Ok(Some(format!("{code}: {}", last.unwrap_or(""))))
    }
}

fn stable_label(value: &str) -> String {
    use sha2::{Digest, Sha256};
    if value.len() <= 32 && !value.contains(['=', ',', '\n', '\r']) {
        return value.into();
    }
    format!(
        "lbl-{}",
        hex::encode(&Sha256::digest(value.as_bytes())[..12])
    )
}
