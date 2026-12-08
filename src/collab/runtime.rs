//! The hc runtime boundary for launching and addressing Bot terminals.
#[path = "runtime_cleanup.rs"]
mod cleanup;
use super::terminal_report;
use crate::core::Bot;
use crate::hc::HcClient;
use anyhow::{bail, Context, Result};
pub use cleanup::WorkspaceStop;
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
    fn stop_project(&self, project_id: &str) -> Result<Vec<String>>;
    fn submit(&self, panel: &str, task: &str, status: PanelStatus) -> Result<SubmitResult>;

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
        Ok(self
            .live_terminals()?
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
        let mut env = super::agent_env(self.client.socket())?;
        for (key, value) in [
            ("TEAROOM_WORKER", String::new()),
            ("TEAROOM_TASK", String::new()),
            ("TEAROOM_ACTOR", bot.id.clone()),
            ("TEAROOM_PROJECT", project_id.to_owned()),
            (
                "TEAROOM_PROJECT_FILES",
                workspace_root
                    .join("projects")
                    .join(project_id)
                    .join("files")
                    .display()
                    .to_string(),
            ),
            ("TEAROOM_HOME", workspace_root.display().to_string()),
        ] {
            env.insert(key.into(), json!(value));
        }
        let cwd = workspace_root.join("bots").join(&bot.id);
        let mut labels = json!({
            "tearoom.project": stable_label(project_id),
            "tearoom.bot": stable_label(&bot.id)
        });
        if let Some(workspace) = &self.workspace_label {
            labels["tearoom.workspace"] = json!(workspace);
        }
        let mut argv = super::ensure_pi_lifecycle(&bot.command)?;
        if matches!(prog, "traecli" | "trae-cli" | "traex" | "trae")
            && !argv.iter().any(|a| a == "--add-dir")
        {
            argv.push("--add-dir".into());
            argv.push(workspace_root.display().to_string());
        }
        let mut params = json!({
            "argv": argv,
            "name": panel,
            "cwd": cwd,
            "env": env,
            "no_parent": self.caller.is_none(),
            "no_notify": true,
            "outlive_parent": true,
            "labels": labels
        });
        if let Some(caller) = &self.caller {
            params["caller"] = json!(caller);
        }
        self.call("terminal.run", params)?;
        Ok(())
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
        let matched = self
            .live_terminals()?
            .into_iter()
            .find(|term| term["name"] == panel);
        let Some(term) = matched else { return Ok(None) };
        if term["labels"]["tearoom.workspace"].as_str() != self.workspace_label.as_deref()
            || term["labels"]["tearoom.project"] != stable_label(project)
            || term["labels"]["tearoom.bot"] != stable_label(bot)
        {
            bail!("refusing an unrelated terminal named {panel}");
        }
        let address = term["address"]
            .as_str()
            .context("terminal without address")?;
        Ok(Some((address.to_owned(), PanelStatus::reported(&term))))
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

/// Render the deterministic label used to bind a terminal to one entity.
pub fn stable_label(value: &str) -> String {
    use sha2::{Digest, Sha256};
    if value.len() <= 32 && !value.contains(['=', ',', '\n', '\r']) {
        return value.into();
    }
    format!(
        "lbl-{}",
        hex::encode(&Sha256::digest(value.as_bytes())[..12])
    )
}
