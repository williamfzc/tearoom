//! In-memory `Runtime` for dispatcher tests: statuses are set by hand and calls are recorded.
use crate::collab::runtime::{PanelStatus, Runtime, SubmitResult};
use crate::core::Bot;
use anyhow::{bail, Result};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Default)]
pub(super) struct MockRuntime {
    pub(super) statuses: RefCell<BTreeMap<String, PanelStatus>>,
    pub(super) calls: RefCell<Vec<String>>,
    pub(super) rooms: RefCell<BTreeMap<String, String>>,
    pub(super) failing_stop_rooms: RefCell<Vec<String>>,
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
