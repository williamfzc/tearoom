//! `herdr-core` implementation of the WorkerRuntime seam.
use super::runtime::HcRuntime;
use super::worker_runtime::{
    PromptResult, WorkerEventSource, WorkerFacts, WorkerInput, WorkerInputReceipt, WorkerLaunch,
    WorkerLaunchFailure, WorkerReceipt, WorkerRuntime, WorkerSubscription, WorkerTerminalRead,
};
use crate::hc::HcError;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

impl WorkerRuntime for HcRuntime {
    #[cfg(unix)]
    fn subscribe_worker_events(&self, labels: &Value) -> Result<Option<WorkerSubscription>> {
        let (snapshot, events) = self.client.subscribe_events(labels.clone(), self.timeout)?;
        Ok(Some(WorkerSubscription {
            snapshot,
            source: Box::new(HcWorkerEvents(events)),
        }))
    }

    fn launch_worker(
        &self,
        launch: &WorkerLaunch,
    ) -> std::result::Result<WorkerReceipt, WorkerLaunchFailure> {
        if launch.command.is_empty() {
            return Err(WorkerLaunchFailure::Refused(
                "worker command is empty".into(),
            ));
        }
        let labels = json!({"tearoom.workspace": launch.workspace_label, "tearoom.task": launch.task_id, "tearoom.worker": launch.worker_id});
        let mut env = super::agent_env(self.client.socket())
            .map_err(|error| WorkerLaunchFailure::Refused(error.to_string()))?;
        let command = super::ensure_pi_lifecycle(&launch.command)
            .map_err(|error| WorkerLaunchFailure::Refused(error.to_string()))?;
        env.extend(
            [
                ("TEAROOM_ACTOR", String::new()),
                ("TEAROOM_PROJECT", String::new()),
                ("TEAROOM_PROJECT_DIR", launch.project_dir.clone()),
                ("TEAROOM_PROJECT_FILES", launch.project_files.clone()),
                ("TEAROOM_HOME", launch.workspace.clone()),
                ("TEAROOM_TASK", launch.task_id.clone()),
                ("TEAROOM_TASK_FILES", launch.task_files.clone()),
                ("TEAROOM_WORKER", launch.worker_id.clone()),
            ]
            .into_iter()
            .map(|(k, v)| (k.into(), Value::String(v))),
        );
        let value = self.client.call("terminal.run", json!({"argv": command, "cwd": launch.cwd, "name": launch.panel, "labels": labels, "env": env, "no_parent": true}), self.timeout).map_err(classify_launch)?;
        let address = value["address"]
            .as_str()
            .context("hc launch returned no exact terminal address")
            .map_err(|error| WorkerLaunchFailure::Unconfirmed(error.to_string()))?
            .to_owned();
        Ok(WorkerReceipt {
            address,
            baseline_turn: value["turn"].as_u64(),
        })
    }

    fn facts(&self, address: &str, worker_id: &str, task_id: &str) -> Result<WorkerFacts> {
        let value = match self.client.call_existing(
            "terminal.get",
            json!({"terminal": address}),
            self.timeout,
        ) {
            Ok(value) => value,
            Err(error) if error.is_not_found() => return Ok(WorkerFacts::Missing),
            Err(error) => return Err(error.into()),
        };
        let labels = &value["labels"];
        if labels["tearoom.worker"].as_str() != Some(worker_id)
            || labels["tearoom.task"].as_str() != Some(task_id)
            || self
                .workspace_label
                .as_deref()
                .is_some_and(|expected| labels["tearoom.workspace"].as_str() != Some(expected))
        {
            return Ok(WorkerFacts::Missing);
        }
        let exact = value["address"].as_str().unwrap_or(address).to_owned();
        if value["state"].as_str() != Some("live") {
            return Ok(WorkerFacts::Finished {
                address: exact,
                exit_code: value["exit_code"].as_i64().map(|v| v as i32),
                signal: value["signal"].as_i64().map(|v| v as i32),
            });
        }
        let report = super::terminal_report(&value);
        let state = report.state.unwrap_or("unknown").to_owned();
        Ok(WorkerFacts::Live {
            address: exact,
            state,
            activity: report.activity,
            turn: value["turn"].as_u64(),
        })
    }

    fn submit_worker(&self, address: &str, prompt: &str) -> Result<PromptResult> {
        if prompt.is_empty() {
            bail!("worker prompt is empty");
        }
        let value = match self.client.call(
            "terminal.send",
            json!({"terminal": address, "text": prompt, "if": "idle"}),
            self.timeout,
        ) {
            Ok(value) => value,
            Err(error) if error.is_retryable_submit_rejection() => {
                return Ok(PromptResult::NotReady)
            }
            Err(HcError::Submission(error) | HcError::Response(error)) => {
                return Ok(PromptResult::Unconfirmed(error.to_string()))
            }
            Err(HcError::Protocol(error)) => return Ok(PromptResult::Unconfirmed(error)),
            Err(error) => return Err(error.into()),
        };
        Ok(if value["started"] == Value::Bool(true) {
            PromptResult::Accepted {
                turn: value["turn"].as_u64(),
            }
        } else {
            PromptResult::Unconfirmed(
                "hc accepted terminal.send without confirming a started turn".into(),
            )
        })
    }

    fn diagnostic_tail(&self, address: &str) -> Result<Option<String>> {
        match self.client.call_existing(
            "terminal.read",
            json!({"terminal": address, "lines": 100}),
            self.timeout,
        ) {
            Ok(value) => Ok(value["text"].as_str().and_then(trim_diagnostic_tail)),
            Err(error) if error.is_not_found() => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn stop_worker(&self, address: &str) -> Result<()> {
        match self
            .client
            .call_existing("terminal.kill", json!({"terminal": address}), self.timeout)
        {
            Ok(_) => Ok(()),
            Err(error) if error.is_not_found() => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    fn remove_worker(&self, address: &str) -> Result<()> {
        match self
            .client
            .call_existing("terminal.rm", json!({"terminal": address}), self.timeout)
        {
            Ok(_) => Ok(()),
            Err(error) if error.is_not_found() => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

impl HcRuntime {
    /// Read a label-verified Worker terminal's current status and screen/scrollback text.
    pub fn read_worker_terminal(
        &self,
        reference: &str,
        worker_id: &str,
        task_id: &str,
        lines: u32,
    ) -> Result<WorkerTerminalRead> {
        let (address, live, state, activity, turn) =
            match self.facts(reference, worker_id, task_id)? {
                WorkerFacts::Live {
                    address,
                    state,
                    activity,
                    turn,
                } => (address, true, state, activity, turn),
                WorkerFacts::Finished { address, .. } => {
                    (address, false, "finished".to_owned(), None, None)
                }
                WorkerFacts::Missing => bail!("Worker {worker_id} terminal is not running"),
            };
        let read = self.client.call_existing(
            "terminal.read",
            json!({"terminal": address, "lines": lines}),
            self.timeout,
        )?;
        Ok(WorkerTerminalRead {
            address,
            live,
            state,
            activity,
            turn,
            text: read["text"].as_str().unwrap_or_default().to_owned(),
        })
    }

    /// Send text, named keys, or an interrupt to a live, label-verified Worker terminal.
    pub fn send_worker_input(
        &self,
        reference: &str,
        worker_id: &str,
        task_id: &str,
        input: &WorkerInput,
    ) -> Result<WorkerInputReceipt> {
        let WorkerFacts::Live {
            address,
            state: before_state,
            ..
        } = self.facts(reference, worker_id, task_id)?
        else {
            bail!("Worker {worker_id} terminal is not live");
        };
        let result = match input {
            WorkerInput::Text(text) => self.client.call_existing(
                "terminal.send",
                json!({"terminal": address, "text": text, "force": true}),
                self.timeout,
            )?,
            WorkerInput::Keys(keys) => self.client.call_existing(
                "terminal.keys",
                json!({"terminal": address, "keys": keys}),
                self.timeout,
            )?,
            WorkerInput::Interrupt => self.client.call_existing(
                "terminal.interrupt",
                json!({"terminal": address}),
                self.timeout,
            )?,
        };
        Ok(WorkerInputReceipt {
            address,
            before_state,
            result,
        })
    }
}

#[cfg(unix)]
struct HcWorkerEvents(crate::hc::events::HcEvents);

#[cfg(unix)]
impl WorkerEventSource for HcWorkerEvents {
    fn drain(&mut self) -> Result<Vec<Value>> {
        self.0.drain().map_err(Into::into)
    }
}

fn trim_diagnostic_tail(raw: &str) -> Option<String> {
    let mut lines: Vec<&str> = raw
        .lines()
        .rev()
        .skip_while(|line| line.trim().is_empty())
        .take(30)
        .collect();
    lines.reverse();
    while lines.first().is_some_and(|line| line.trim().is_empty()) {
        lines.remove(0);
    }
    if lines.is_empty() {
        None
    } else {
        Some(lines.join("\n"))
    }
}

fn classify_launch(error: HcError) -> WorkerLaunchFailure {
    let text = error.to_string();
    match error {
        HcError::Configuration(_) | HcError::Unsupported => WorkerLaunchFailure::Refused(text),
        HcError::Remote(ref e) if e["data"]["kind"] == "invalid_params" => {
            WorkerLaunchFailure::Refused(text)
        }
        HcError::Connect(e) => WorkerLaunchFailure::Unreachable(e.to_string()),
        HcError::Startup(e) => WorkerLaunchFailure::Unreachable(e),
        _ => WorkerLaunchFailure::Unconfirmed(text),
    }
}

#[cfg(test)]
mod tests {
    use super::trim_diagnostic_tail;

    #[test]
    fn trim_diagnostic_tail_strips_tui_blank_padding_and_keeps_last_30_lines() {
        let mut raw = String::new();
        for i in 1..=40 {
            raw.push_str(&format!("line {i}\n"));
        }
        raw.push_str("\n   \n\n\n");
        let trimmed = trim_diagnostic_tail(&raw).unwrap();
        let lines: Vec<&str> = trimmed.lines().collect();
        assert_eq!(lines.len(), 30);
        assert_eq!(lines.first().copied(), Some("line 11"));
        assert_eq!(lines.last().copied(), Some("line 40"));
        assert!(trim_diagnostic_tail("   \n\n\t\n").is_none());
    }
}
