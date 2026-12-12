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
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct WorkerPump {
    label: Option<String>,
    source: Option<Box<dyn WorkerEventSource>>,
    trackers: HashMap<String, WorkerEventTracker>,
    notified_blocks: HashMap<String, (u64, String)>,
    startup_unknown: HashMap<String, (String, Instant)>,
    missed: bool,
    last_disconnect: Option<String>,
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
                    self.last_disconnect =
                        Some("hc worker event stream reported missed events".into());
                    self.source = None;
                }
            }
            Err(error) => {
                self.startup_unknown.clear();
                self.last_disconnect = Some(format!("{error:#}"));
                self.source = None;
                self.missed = true;
                for tracker in self.trackers.values_mut() {
                    tracker.reset_after_reconnect();
                }
            }
        }
    }

    pub fn take_disconnect_note(&mut self) -> Option<String> {
        self.last_disconnect.take()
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

    pub fn report_settles(&self, address: &str, reported: bool) -> bool {
        !self.missed
            && self
                .trackers
                .get(address)
                .is_some_and(|tracker| tracker.report_settles(reported))
    }

    pub fn should_notify_block(&self, worker_id: &str, turn: u64, state: &str) -> bool {
        self.notified_blocks
            .get(worker_id)
            .is_none_or(|(t, s)| *t != turn || s != state)
    }

    pub fn mark_block_notified(&mut self, worker_id: &str, turn: u64, state: &str) {
        self.notified_blocks
            .insert(worker_id.to_owned(), (turn, state.to_owned()));
    }

    pub fn clear_block_notified(&mut self, worker_id: &str) {
        self.notified_blocks.remove(worker_id);
    }

    pub fn startup_stalled(&mut self, worker_id: &str, address: &str, now: Instant) -> bool {
        let entry = self
            .startup_unknown
            .entry(worker_id.to_owned())
            .or_insert_with(|| (address.to_owned(), now));
        if entry.0 != address {
            *entry = (address.to_owned(), now);
        }
        now.duration_since(entry.1) >= Duration::from_secs(20)
    }

    pub fn clear_startup_unknown(&mut self, worker_id: &str) {
        self.startup_unknown.remove(worker_id);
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
            self.startup_unknown.clear();
        }
        let params = event.get("params").unwrap_or(event);
        if let Some(address) = params["terminal"].as_str() {
            if params["type"].as_str() == Some("status") {
                let state = params["data"]["status"]["state"]
                    .as_str()
                    .or_else(|| params["data"]["state"].as_str());
                if state.is_some_and(|state| state != "unknown") {
                    self.startup_unknown
                        .retain(|_, (tracked, _)| tracked != address);
                }
            }
            self.trackers
                .entry(address.to_owned())
                .or_default()
                .observe(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collab::dispatch::Dispatcher;
    use crate::collab::worker_runtime::{
        PromptResult, WorkerFacts, WorkerLaunch, WorkerLaunchFailure, WorkerReceipt, WorkerRuntime,
    };
    use crate::core::WorkerState;
    use crate::store::{workers::WorkerSpawn, Store};
    use std::cell::{Cell, RefCell};

    #[test]
    fn startup_unknown_requires_continuous_observations_on_same_terminal() {
        let mut pump = WorkerPump::default();
        let now = Instant::now();
        assert!(!pump.startup_stalled("w", "t1", now));
        assert!(!pump.startup_stalled("w", "t1", now + Duration::from_secs(19)));
        assert!(pump.startup_stalled("w", "t1", now + Duration::from_secs(20)));
        assert!(!pump.startup_stalled("w", "t2", now + Duration::from_secs(21)));
        pump.clear_startup_unknown("w");
        assert!(!pump.startup_stalled("w", "t2", now + Duration::from_secs(42)));
        pump.observe(&json!({"params": {"type": "status", "terminal": "t2", "data": {"status": {"state": "working"}}}}));
        assert!(!pump.startup_stalled("w", "t2", now + Duration::from_secs(63)));
    }

    #[test]
    fn dispatcher_warns_once_without_settling_or_stopping_unknown_worker() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        store.allow_all_worker_commands_for_tests();
        let bot = store.create_bot("Lead", &["mock".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        let task = store.create_task(&project.id, "Build", "", &[]).unwrap();
        let worker = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["mock".into()],
                cwd: dir.path().display().to_string(),
                prompt: "build".into(),
                caller_project_id: Some(project.id.clone()),
                caller_task_id: None,
                caller_bot_id: Some(bot.id.clone()),
                idempotency_key: "stall-pump".into(),
            })
            .unwrap();
        assert!(store.claim_worker_launch(&worker.id).unwrap());
        store
            .bind_worker_launch(&worker.id, "t-stall", None)
            .unwrap();
        let dispatcher = Dispatcher {
            store,
            runtime: StubRuntime::new("t-stall", "unknown"),
        };
        let mut pump = WorkerPump::default();
        pump.startup_unknown.insert(
            worker.id.clone(),
            ("t-stall".into(), Instant::now() - Duration::from_secs(21)),
        );
        dispatcher.pump(&mut pump).unwrap();
        dispatcher.pump(&mut pump).unwrap();
        assert_eq!(
            dispatcher
                .store
                .get_worker(&worker.id)
                .unwrap()
                .unwrap()
                .state,
            WorkerState::Launching
        );
        assert!(dispatcher.runtime.stopped.borrow().is_empty());
        assert_eq!(
            dispatcher
                .store
                .inbox(&project.id, &bot.id, false)
                .unwrap()
                .len(),
            1
        );
    }

    struct EmptySource;
    impl WorkerEventSource for EmptySource {
        fn drain(&mut self) -> Result<Vec<Value>> {
            Ok(Vec::new())
        }
    }

    struct StubRuntime {
        address: String,
        live_state: String,
        live: Cell<bool>,
        stopped: RefCell<Vec<String>>,
    }

    impl StubRuntime {
        fn new(address: &str, live_state: &str) -> Self {
            Self {
                address: address.to_owned(),
                live_state: live_state.to_owned(),
                live: Cell::new(true),
                stopped: RefCell::new(Vec::new()),
            }
        }
    }

    impl WorkerRuntime for StubRuntime {
        fn subscribe_worker_events(&self, _labels: &Value) -> Result<Option<WorkerSubscription>> {
            let terminals = if self.live.get() {
                json!([{"address": self.address, "status": {"state": self.live_state}, "turn": 2}])
            } else {
                json!([])
            };
            Ok(Some(WorkerSubscription {
                snapshot: json!({"terminals": terminals}),
                source: Box::new(EmptySource),
            }))
        }

        fn launch_worker(
            &self,
            _launch: &WorkerLaunch,
        ) -> std::result::Result<WorkerReceipt, WorkerLaunchFailure> {
            unreachable!("not used in reconnect test")
        }

        fn facts(&self, _address: &str, _worker_id: &str, _task_id: &str) -> Result<WorkerFacts> {
            if self.live.get() {
                Ok(WorkerFacts::Live {
                    address: self.address.clone(),
                    state: self.live_state.clone(),
                    activity: None,
                    turn: Some(2),
                })
            } else {
                Ok(WorkerFacts::Missing)
            }
        }

        fn submit_worker(&self, _address: &str, _prompt: &str) -> Result<PromptResult> {
            unreachable!("not used in reconnect test")
        }

        fn diagnostic_tail(&self, _address: &str) -> Result<Option<String>> {
            Ok(None)
        }

        fn stop_worker(&self, address: &str) -> Result<()> {
            self.stopped.borrow_mut().push(address.to_owned());
            self.live.set(false);
            Ok(())
        }

        fn remove_worker(&self, _address: &str) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn report_settles_requires_reported_non_missed_and_settled_state() {
        let mut pump = WorkerPump::default();
        let runtime = StubRuntime::new("t-1", "idle");
        pump.arm_before_submit("t-1");
        pump.trackers
            .get_mut("t-1")
            .unwrap()
            .reset_after_reconnect();
        pump.start(&runtime, "ws").unwrap();

        assert!(!pump.clean_end("t-1"));
        assert!(pump.report_settles("t-1", true));
        assert!(!pump.report_settles("t-1", false));

        for busy in ["working", "blocked", "error"] {
            pump.observe(&json!({
                "params": {"type": "status", "terminal": "t-1", "data": {"status": {"state": busy}}}
            }));
            assert!(!pump.report_settles("t-1", true), "{busy} must not settle");
        }

        pump.observe(&json!({
            "params": {"type": "status", "terminal": "t-1", "data": {"status": {"state": "idle"}}}
        }));
        assert!(pump.report_settles("t-1", true));

        pump.observe(&json!({"params": {"type": "missed"}}));
        assert!(!pump.report_settles("t-1", true));
    }

    #[test]
    fn dispatcher_settles_reported_worker_after_reconnect_without_clean_end() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Lead", &["mock".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        let task = store.create_task(&project.id, "Build", "", &[]).unwrap();

        store.allow_all_worker_commands_for_tests();
        let reported = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["mock".into()],
                cwd: dir.path().display().to_string(),
                prompt: "do reported work".into(),
                caller_project_id: Some(project.id.clone()),
                caller_task_id: None,
                caller_bot_id: Some(bot.id.clone()),
                idempotency_key: "k1".into(),
            })
            .unwrap();
        assert!(store.claim_worker_launch(&reported.id).unwrap());
        store
            .set_worker_running(&reported.id, Some("t-rep"), Some(0), 1_000)
            .unwrap();
        store
            .report_worker(&reported.id, "verified artifact", "r1")
            .unwrap();

        let runtime = StubRuntime::new("t-rep", "idle");
        let dispatcher = Dispatcher {
            store: Store::open_or_init(dir.path()).unwrap(),
            runtime,
        };
        let mut pump = WorkerPump::default();
        dispatcher.pump(&mut pump).unwrap();

        let settled = dispatcher.store.get_worker(&reported.id).unwrap().unwrap();
        assert_eq!(settled.state, WorkerState::Done);
        assert!(settled.result_seq.is_some());
        assert!(settled.cleaned_up);
        assert_eq!(dispatcher.runtime.stopped.borrow().as_slice(), ["t-rep"]);
        let inbox = dispatcher.store.inbox(&project.id, &bot.id, false).unwrap();
        assert_eq!(inbox.len(), 1);
        assert_eq!(inbox[0].kind, "worker_done");
    }

    #[test]
    fn dispatcher_keeps_unreported_worker_running_after_reconnect() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Lead", &["mock".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        let task = store.create_task(&project.id, "Build", "", &[]).unwrap();

        store.allow_all_worker_commands_for_tests();
        let unreported = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["mock".into()],
                cwd: dir.path().display().to_string(),
                prompt: "do unreported work".into(),
                caller_project_id: Some(project.id.clone()),
                caller_task_id: None,
                caller_bot_id: Some(bot.id.clone()),
                idempotency_key: "k2".into(),
            })
            .unwrap();
        assert!(store.claim_worker_launch(&unreported.id).unwrap());
        store
            .set_worker_running(
                &unreported.id,
                Some("t-unrep"),
                Some(0),
                chrono::Utc::now().timestamp_millis(),
            )
            .unwrap();

        let runtime = StubRuntime::new("t-unrep", "idle");
        let dispatcher = Dispatcher {
            store: Store::open_or_init(dir.path()).unwrap(),
            runtime,
        };
        let mut pump = WorkerPump::default();
        dispatcher.pump(&mut pump).unwrap();

        let still_running = dispatcher
            .store
            .get_worker(&unreported.id)
            .unwrap()
            .unwrap();
        assert_eq!(still_running.state, WorkerState::Running);
        assert!(still_running.result_seq.is_none());
        assert!(dispatcher.runtime.stopped.borrow().is_empty());
    }

    struct FailingSource;
    impl WorkerEventSource for FailingSource {
        fn drain(&mut self) -> Result<Vec<Value>> {
            anyhow::bail!("broken event pipe")
        }
    }

    #[test]
    fn drain_error_records_disconnect_note_once_and_resets_trackers() {
        let mut pump = WorkerPump {
            source: Some(Box::new(FailingSource)),
            ..WorkerPump::default()
        };
        pump.arm_before_submit("t-1");
        pump.drain();

        assert!(pump.missed("t-1"));
        assert_eq!(
            pump.take_disconnect_note().as_deref(),
            Some("broken event pipe")
        );
        assert!(pump.take_disconnect_note().is_none());
    }

    #[test]
    fn dispatcher_pushes_worker_blocked_once_and_keeps_worker_running() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        store.allow_all_worker_commands_for_tests();
        let bot = store.create_bot("Lead", &["mock".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        let task = store.create_task(&project.id, "Build", "", &[]).unwrap();
        let worker = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["mock".into()],
                cwd: dir.path().display().to_string(),
                prompt: "run build".into(),
                caller_project_id: Some(project.id.clone()),
                caller_task_id: None,
                caller_bot_id: Some(bot.id.clone()),
                idempotency_key: "blk-pump-1".into(),
            })
            .unwrap();
        assert!(store.claim_worker_launch(&worker.id).unwrap());
        store
            .set_worker_running(
                &worker.id,
                Some("t-blk"),
                Some(0),
                chrono::Utc::now().timestamp_millis(),
            )
            .unwrap();

        let runtime = StubRuntime::new("t-blk", "blocked");
        let dispatcher = Dispatcher {
            store: Store::open_or_init(dir.path()).unwrap(),
            runtime,
        };
        let mut pump = WorkerPump::default();
        dispatcher.pump(&mut pump).unwrap();
        dispatcher.pump(&mut pump).unwrap();

        let still_running = dispatcher.store.get_worker(&worker.id).unwrap().unwrap();
        assert_eq!(still_running.state, WorkerState::Running);
        assert!(dispatcher.runtime.stopped.borrow().is_empty());

        let inbox = dispatcher.store.inbox(&project.id, &bot.id, false).unwrap();
        assert_eq!(inbox.len(), 1);
        assert_eq!(inbox[0].kind, "worker_blocked");
        assert_eq!(inbox[0].ref_id, worker.id);
    }
}
