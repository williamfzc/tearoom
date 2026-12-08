//! `herdr-core` implementation of the WorkerRuntime seam.
use super::runtime::HcRuntime;
use super::worker_runtime::{
    PromptResult, WorkerEventSource, WorkerFacts, WorkerLaunch, WorkerLaunchFailure, WorkerReceipt,
    WorkerRuntime, WorkerSubscription,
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
        let state = super::terminal_report(&value)
            .state
            .unwrap_or("unknown")
            .to_owned();
        Ok(WorkerFacts::Live {
            address: exact,
            state,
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
            json!({"terminal": address, "lines": 20}),
            self.timeout,
        ) {
            Ok(value) => Ok(value["text"].as_str().map(str::to_owned)),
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
}

#[cfg(unix)]
struct HcWorkerEvents(crate::hc::events::HcEvents);

#[cfg(unix)]
impl WorkerEventSource for HcWorkerEvents {
    fn drain(&mut self) -> Result<Vec<Value>> {
        self.0.drain().map_err(Into::into)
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
