//! Worker execution seam over `herdr-core`.
//!
//! This module owns terminal identity and one-shot prompt safety; the Store
//! owns Worker state, reports, and settlement transactions.
use anyhow::Result;
use serde_json::Value;

pub trait WorkerEventSource: Send {
    fn drain(&mut self) -> Result<Vec<Value>>;
}

pub struct WorkerSubscription {
    pub snapshot: Value,
    pub source: Box<dyn WorkerEventSource>,
}

#[derive(Clone, Debug)]
pub struct WorkerLaunch {
    pub worker_id: String,
    pub task_id: String,
    pub project_dir: String,
    pub project_files: String,
    pub panel: String,
    pub command: Vec<String>,
    pub cwd: String,
    pub task_files: String,
    pub workspace: String,
    pub workspace_label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerReceipt {
    pub address: String,
    pub baseline_turn: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkerLaunchFailure {
    Refused(String),
    Unreachable(String),
    Unconfirmed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkerFacts {
    Missing,
    Live {
        address: String,
        state: String,
        activity: Option<String>,
        turn: Option<u64>,
    },
    Finished {
        address: String,
        exit_code: Option<i32>,
        signal: Option<i32>,
    },
}

/// Live terminal snapshot returned by `worker read`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerTerminalRead {
    pub address: String,
    pub live: bool,
    pub state: String,
    pub activity: Option<String>,
    pub turn: Option<u64>,
    pub text: String,
}

/// Interactive input sent to a live Worker terminal via `worker input`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkerInput {
    Text(String),
    Keys(Vec<String>),
    Interrupt,
}

/// Outcome of sending interactive input to a live Worker terminal.
#[derive(Clone, Debug)]
pub struct WorkerInputReceipt {
    pub address: String,
    pub before_state: String,
    pub result: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptResult {
    Accepted { turn: Option<u64> },
    NotReady,
    Unconfirmed(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PromptGuard {
    accepted: bool,
    uncertain: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchGuard {
    claimed: bool,
    pub receipt: Option<WorkerReceipt>,
    pub uncertain: bool,
}

impl LaunchGuard {
    pub fn claim(&mut self) -> bool {
        if self.claimed {
            return false;
        }
        self.claimed = true;
        true
    }

    pub fn observe(&mut self, result: &std::result::Result<WorkerReceipt, WorkerLaunchFailure>) {
        match result {
            Ok(receipt) => self.receipt = Some(receipt.clone()),
            Err(WorkerLaunchFailure::Unconfirmed(_)) => self.uncertain = true,
            Err(_) => {}
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkerEventTracker {
    pub state: Option<String>,
    pub turn: Option<u64>,
    pub saw_blocked: bool,
    pub saw_working: bool,
    pub missed_events: bool,
    armed: bool,
}

impl WorkerEventTracker {
    pub fn observe(&mut self, event: &Value) {
        let params = event.get("params").unwrap_or(event);
        if params["type"].as_str() == Some("missed") {
            self.missed_events = true;
            return;
        }
        let status = params
            .get("data")
            .or_else(|| params.get("status"))
            .unwrap_or(params);
        let status = status.get("status").unwrap_or(status);
        let state = status
            .get("state")
            .and_then(Value::as_str)
            .or_else(|| status.as_str());
        if let Some(state) = state {
            if state == "working" && self.saw_blocked {
                self.saw_blocked = false;
            }
            self.state = Some(state.to_owned());
            self.saw_blocked |= matches!(state, "blocked" | "error");
            if self.armed {
                self.saw_working |= state == "working";
                if state == "working" {
                    self.missed_events = false;
                }
            }
        }
        if let Some(turn) = params
            .get("turn")
            .or_else(|| status.get("turn"))
            .and_then(Value::as_u64)
        {
            self.turn = Some(turn);
        }
    }

    pub fn remains_live_after_block(&self) -> bool {
        self.saw_blocked && matches!(self.state.as_deref(), Some("idle" | "done" | "working"))
    }

    pub fn report_settles(&self, reported: bool) -> bool {
        reported
            && !self.missed_events
            && !matches!(self.state.as_deref(), Some("working" | "blocked" | "error"))
    }

    pub fn clean_end(&self) -> bool {
        self.armed
            && self.saw_working
            && !self.saw_blocked
            && !self.missed_events
            && matches!(self.state.as_deref(), Some("idle" | "done"))
    }

    pub fn reset_after_reconnect(&mut self) {
        self.state = None;
        self.turn = None;
        self.missed_events = true;
        self.armed = false;
    }

    pub fn reset_before_submit(&mut self) {
        self.state = None;
        self.turn = None;
        self.saw_blocked = false;
        self.saw_working = false;
        self.missed_events = false;
        self.armed = true;
    }
}

impl PromptGuard {
    /// Records the first prompt outcome. An uncertain RPC is terminal: a
    /// caller must reconcile the exact terminal and never resend blindly.
    pub fn observe(&mut self, result: &PromptResult) -> bool {
        if self.accepted || self.uncertain {
            return false;
        }
        match result {
            PromptResult::Accepted { .. } => self.accepted = true,
            PromptResult::Unconfirmed(_) => self.uncertain = true,
            PromptResult::NotReady => return false,
        }
        true
    }

    pub fn accepted(&self) -> bool {
        self.accepted
    }

    pub fn uncertain(&self) -> bool {
        self.uncertain
    }
}

pub trait WorkerRuntime {
    fn subscribe_worker_events(&self, _labels: &Value) -> Result<Option<WorkerSubscription>> {
        Ok(None)
    }

    fn launch_worker(
        &self,
        launch: &WorkerLaunch,
    ) -> std::result::Result<WorkerReceipt, WorkerLaunchFailure>;
    fn facts(&self, address: &str, worker_id: &str, task_id: &str) -> Result<WorkerFacts>;
    fn submit_worker(&self, address: &str, prompt: &str) -> Result<PromptResult>;
    fn diagnostic_tail(&self, address: &str) -> Result<Option<String>>;
    fn stop_worker(&self, address: &str) -> Result<()>;
    fn remove_worker(&self, address: &str) -> Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn accepted_prompt_cannot_be_sent_twice() {
        let mut guard = PromptGuard::default();
        assert!(guard.observe(&PromptResult::Accepted { turn: Some(4) }));
        assert!(!guard.observe(&PromptResult::Accepted { turn: Some(5) }));
        assert!(guard.accepted());
    }
    #[test]
    fn a_launch_intent_is_claimed_once_even_when_the_reply_is_lost() {
        let receipt = WorkerReceipt {
            address: "t-worker".into(),
            baseline_turn: Some(0),
        };
        let mut guard = LaunchGuard::default();
        assert!(guard.claim());
        guard.observe(&Err(WorkerLaunchFailure::Unconfirmed("reply lost".into())));
        assert!(!guard.claim());
        assert!(guard.uncertain);
        guard.observe(&Ok(receipt.clone()));
        assert_eq!(guard.receipt, Some(receipt));
        assert!(!guard.claim());
    }
    #[test]
    fn lost_reply_is_uncertain_and_never_retried() {
        let mut guard = PromptGuard::default();
        assert!(guard.observe(&PromptResult::Unconfirmed("connection closed".into())));
        assert!(!guard.observe(&PromptResult::Accepted { turn: Some(7) }));
        assert!(guard.uncertain());
    }
    #[test]
    fn not_ready_can_retry_until_a_single_acceptance() {
        let mut guard = PromptGuard::default();
        assert!(!guard.observe(&PromptResult::NotReady));
        assert!(guard.observe(&PromptResult::Accepted { turn: None }));
        assert!(!guard.observe(&PromptResult::Unconfirmed("late".into())));
    }
    #[test]
    fn blocked_then_idle_is_not_an_implicit_worker_settlement() {
        let mut tracker = WorkerEventTracker::default();
        tracker.observe(&json!({"status": {"state": "working"}, "turn": 1}));
        tracker.observe(&json!({"status": {"state": "blocked"}, "turn": 1}));
        tracker.observe(&json!({"status": {"state": "idle"}, "turn": 1}));
        assert!(tracker.remains_live_after_block());
        assert!(!tracker.report_settles(false));
        assert!(tracker.report_settles(true));
    }

    #[test]
    fn adapter_error_then_idle_is_not_a_clean_end() {
        let mut tracker = WorkerEventTracker::default();
        tracker.reset_before_submit();
        tracker.observe(&json!({"params":{"type":"status","data":{"status":{"state":"working"}}}}));
        tracker.observe(&json!({"params":{"type":"status","data":{"status":{"state":"error"}}}}));
        tracker.observe(&json!({"params":{"type":"status","data":{"status":{"state":"idle"}}}}));
        assert!(!tracker.clean_end());
        assert!(!tracker.report_settles(false));
    }
    #[test]
    fn clean_end_requires_an_armed_working_to_idle_edge() {
        let mut tracker = WorkerEventTracker::default();
        tracker.reset_before_submit();
        tracker.observe(&json!({"params":{"type":"status","data":{"status":{"state":"working"}}}}));
        tracker.observe(&json!({"params":{"type":"status","data":{"status":{"state":"blocked"}}}}));
        tracker.observe(&json!({"params":{"type":"status","data":{"status":{"state":"idle"}}}}));
        assert!(!tracker.clean_end());
        tracker.observe(&json!({"params":{"type":"status","data":{"status":{"state":"working"}}}}));
        tracker.observe(&json!({"params":{"type":"status","data":{"status":{"state":"idle"}}}}));
        assert!(tracker.clean_end());
    }
    #[test]
    fn a_gap_needs_a_fresh_working_event_before_clean_end() {
        let mut tracker = WorkerEventTracker::default();
        tracker.reset_before_submit();
        tracker.observe(&json!({"params":{"type":"status","data":{"status":{"state":"working"}}}}));
        tracker.observe(&json!({"method":"events.notification","params":{"type":"missed"}}));
        tracker.observe(&json!({"params":{"type":"status","data":{"status":{"state":"idle"}}}}));
        assert!(!tracker.clean_end());
        tracker.observe(&json!({"params":{"type":"status","data":{"status":{"state":"working"}}}}));
        tracker.observe(&json!({"params":{"type":"status","data":{"status":{"state":"idle"}}}}));
        assert!(tracker.clean_end());
    }
}
