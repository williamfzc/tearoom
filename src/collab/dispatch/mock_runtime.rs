//! In-memory `Runtime` for dispatcher tests: statuses are set by hand and
//! every call is recorded. The wake half of the same mock — the `WakeProc`
//! seam played by this one `MockRuntime` — lives in `mock_wake.rs`.
use crate::collab::runtime::{PanelStatus, Runtime, SubmitResult};
use crate::core::Bot;
use anyhow::{bail, Result};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Default)]
pub(super) struct MockRuntime {
    pub(super) statuses: RefCell<BTreeMap<String, PanelStatus>>,
    pub(super) calls: RefCell<Vec<String>>,
    pub(super) rooms: RefCell<BTreeMap<String, String>>,
    pub(super) failing_stop_rooms: RefCell<Vec<String>>,
    pub(super) terms: RefCell<BTreeMap<String, super::mock_wake::MockTerm>>,
    pub(super) refused_launches: RefCell<BTreeSet<String>>,
    pub(super) unconfirmed_launches: RefCell<BTreeSet<String>>,
    /// Launches that started the terminal and then lost the reply, as an EOF
    /// or a failed persistence flush after a successful start does.
    pub(super) lost_reply_launches: RefCell<BTreeMap<String, String>>,
    pub(super) unreachable_launches: RefCell<BTreeSet<String>>,
    /// Kills that took effect but whose reply failed.
    pub(super) failing_kill_replies: RefCell<BTreeSet<String>>,
    pub(super) failing_kills: RefCell<BTreeSet<String>>,
    pub(super) failing_removes: RefCell<BTreeSet<String>>,
    /// Terminals whose observation fails, as an hc error does.
    pub(super) failing_facts: RefCell<BTreeSet<String>>,
}

impl MockRuntime {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn record(&self, call: String) {
        self.calls.borrow_mut().push(call);
    }
}

impl Runtime for MockRuntime {
    fn status(&self, panel: &str) -> Result<PanelStatus> {
        Ok(self
            .statuses
            .borrow()
            .get(panel)
            .copied()
            .unwrap_or(PanelStatus::Missing))
    }
    fn launch(&self, panel: &str, room_id: &str, bot: &Bot, _: &Path) -> Result<()> {
        self.record(format!("launch:{room_id}:{}", bot.id));
        self.rooms
            .borrow_mut()
            .insert(panel.to_owned(), room_id.to_owned());
        self.statuses
            .borrow_mut()
            .insert(panel.to_owned(), PanelStatus::Idle);
        Ok(())
    }
    fn stop(&self, panel: &str) -> Result<()> {
        self.record(format!("stop:{panel}"));
        self.statuses.borrow_mut().remove(panel);
        Ok(())
    }
    fn stop_room(&self, room_id: &str) -> Result<Vec<String>> {
        self.record(format!("stop_room:{room_id}"));
        if self
            .failing_stop_rooms
            .borrow()
            .contains(&room_id.to_owned())
        {
            bail!("hc unavailable");
        }
        let panels: Vec<String> = self
            .rooms
            .borrow()
            .iter()
            .filter(|(_, room)| room.as_str() == room_id)
            .map(|(panel, _)| panel.clone())
            .collect();
        self.statuses
            .borrow_mut()
            .retain(|panel, _| !panels.contains(panel));
        Ok(panels)
    }
    fn submit(&self, panel: &str, task: &str, _: PanelStatus) -> Result<SubmitResult> {
        self.record(format!(
            "submit:{panel}:{}",
            task.lines().next().unwrap_or("")
        ));
        self.statuses
            .borrow_mut()
            .insert(panel.to_owned(), PanelStatus::Working);
        Ok(SubmitResult {
            accepted: true,
            started: Some(true),
            pending: false,
        })
    }
}
