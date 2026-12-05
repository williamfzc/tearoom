//! Persistent ordered-event pump for Worker terminals.
//!
//! A service owns one pump for its lifetime. A reconnect marks every tracked
//! Worker uncertain until a fresh subscription snapshot has been observed.
use super::worker_runtime::{
    WorkerEventSource, WorkerEventTracker, WorkerRuntime, WorkerSubscription,
};
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Default)]
pub struct WorkerPump {
    label: Option<String>,
    source: Option<Box<dyn WorkerEventSource>>,
    trackers: HashMap<String, WorkerEventTracker>,
    missed: bool,
}

impl WorkerPump {
    pub fn start<R: WorkerRuntime>(&mut self, runtime: &R, workspace_label: &str) -> Result<()> {
        if self.source.is_some() && self.label.as_deref() == Some(workspace_label) {
            return Ok(());
        }
        self.source = None;
        self.label = Some(workspace_label.to_owned());
        self.missed = true;
        for tracker in self.trackers.values_mut() {
            tracker.reset_after_reconnect();
        }
        let Some(WorkerSubscription { snapshot, source }) =
            runtime.subscribe_worker_events(&json!({"tearoom.workspace": workspace_label}))?
        else {
            self.missed = false;
            return Ok(());
        };
        self.observe_snapshot(&snapshot);
        self.source = Some(source);
        self.missed = false;
        Ok(())
    }

    pub fn drain(&mut self) {
        let Some(source) = self.source.as_mut() else {
            return;
        };
        match source.drain() {
            Ok(events) => {
                events.iter().for_each(|event| self.observe(event));
                if self.missed {
                    self.source = None;
                }
            }
            Err(_) => {
                self.source = None;
                self.missed = true;
                for tracker in self.trackers.values_mut() {
                    tracker.reset_after_reconnect();
                }
            }
        }
    }

    pub fn missed(&self, address: &str) -> bool {
        self.missed
            || self
                .trackers
                .get(address)
                .is_some_and(|tracker| tracker.missed_events)
    }

    pub fn arm_before_submit(&mut self, address: &str) {
        self.trackers
            .entry(address.to_owned())
            .or_default()
            .reset_before_submit();
    }

    pub fn observed_working(&self, address: &str) -> bool {
        self.trackers
            .get(address)
            .is_some_and(|tracker| tracker.saw_working)
    }

    pub fn clean_end(&self, address: &str) -> bool {
        self.trackers
            .get(address)
            .is_some_and(WorkerEventTracker::clean_end)
    }

    fn observe_snapshot(&mut self, snapshot: &Value) {
        for terminal in snapshot["terminals"].as_array().into_iter().flatten() {
            let Some(address) = terminal["address"].as_str() else {
                continue;
            };
            let tracker = self.trackers.entry(address.to_owned()).or_default();
            tracker.observe(&json!({
                "params": {
                    "type": "status",
                    "terminal": address,
                    "data": terminal.get("status").cloned().unwrap_or(Value::Null),
                    "turn": terminal.get("turn").cloned().unwrap_or(Value::Null)
                }
            }));
            tracker.missed_events = false;
        }
    }

    fn observe(&mut self, event: &Value) {
        if event.get("params").and_then(|p| p["type"].as_str()) == Some("missed")
            || event["type"].as_str() == Some("missed")
        {
            self.missed = true;
        }
        let params = event.get("params").unwrap_or(event);
        if let Some(address) = params["terminal"].as_str() {
            self.trackers
                .entry(address.to_owned())
                .or_default()
                .observe(event);
        }
    }
}
