//! Durable Room-to-panel dispatch over SQLite and herdr-core panels.
#[path = "dispatch/idle.rs"]
mod idle;
#[cfg(test)]
#[path = "dispatch/mock_runtime.rs"]
mod mock_runtime;
#[cfg(test)]
#[path = "dispatch/mock_wake.rs"]
mod mock_wake;
#[path = "dispatch/propagate.rs"]
mod propagate;
#[path = "dispatch/routing.rs"]
mod routing;
#[path = "dispatch/wake_hc.rs"]
mod wake_hc;
#[path = "dispatch/wake_launch.rs"]
mod wake_launch;
#[path = "dispatch/wake_reconcile.rs"]
mod wake_reconcile;
#[path = "dispatch/wake_run.rs"]
mod wake_run;
#[path = "dispatch/wake_runtime.rs"]
mod wake_runtime;
#[path = "dispatch/wake_settle.rs"]
mod wake_settle;
#[path = "dispatch/wake_sweep.rs"]
mod wake_sweep;
#[path = "dispatch/wake_sync.rs"]
mod wake_sync;
#[path = "dispatch/wake_view.rs"]
mod wake_view;
#[path = "dispatch/wakes.rs"]
mod wakes;

use super::bot_home::ensure_bot_home;
use super::panel_name;
use super::runtime::{PanelStatus, Runtime};
use crate::store::dispatch_db::{DeliveryRow, DeliveryState};
use crate::store::Store;
use anyhow::{bail, Context, Result};
pub use idle::{idle_limit, IdleClock};
pub use routing::RoomPulse;
pub use wake_runtime::WakeRunRow;
pub use wake_sync::WakeScheduler;
pub use wake_view::open_wake_entry;

pub struct Dispatcher<R> {
    pub store: Store,
    pub runtime: R,
}

/// How many launches one delivery gets before its first prompt; past this
/// the delivery is handed to the owner as `unknown`.
const DEAD_LAUNCHES: u32 = 3;

impl<R: Runtime> Dispatcher<R> {
    pub fn deliveries(&self, room_filter: Option<&str>) -> Result<Vec<DeliveryRow>> {
        let filter = match room_filter {
            Some(r) => Some(self.store.resolve_room(r)?.id),
            None => None,
        };
        self.store.list_deliveries(filter.as_deref())
    }

    /// Advances dispatch and returns each Room's new Records for the wake
    /// scheduler's tick.
    pub fn pump(&self) -> Result<Vec<RoomPulse>> {
        self.store.recover_submitting()?;
        self.reconcile_submitted()?;
        let pulses = routing::scan(&self.store)?;
        propagate::release_delivered_idle_panels(&self.store, &self.runtime)?;
        for row in self.store.list_deliveries(None)? {
            if row.state != DeliveryState::Pending
                || !self
                    .store
                    .is_head_of_queue(&row.room_id, row.seq, &row.bot_id)?
            {
                continue;
            }
            self.deliver(&row)?;
        }
        Ok(pulses)
    }

    /// Gives back the panels of every Room idle for the configured limit.
    pub fn release_idle(&self, clock: &mut IdleClock) -> Result<Vec<String>> {
        clock.sweep(&self.store, &self.runtime)
    }

    fn reconcile_submitted(&self) -> Result<()> {
        for row in self.store.list_deliveries(None)? {
            if row.state == DeliveryState::Submitted {
                match self.runtime.status(&row.panel) {
                    Ok(PanelStatus::Done | PanelStatus::Idle) => {
                        self.store.update_delivery_state(
                            &row.room_id,
                            row.seq,
                            &row.bot_id,
                            DeliveryState::Completed,
                            "",
                        )?;
                    }
                    Ok(PanelStatus::Missing) => {
                        self.store.update_delivery_state(
                            &row.room_id,
                            row.seq,
                            &row.bot_id,
                            DeliveryState::Unknown,
                            "bot panel disappeared during delivery; inspect before resolving",
                        )?;
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    pub fn resolve(
        &self,
        room_id: &str,
        seq: u64,
        bot_id: &str,
        outcome: &str,
        confirm: bool,
    ) -> Result<()> {
        let rows = self.store.list_deliveries(Some(room_id))?;
        let row = rows
            .into_iter()
            .find(|r| r.seq == seq && r.bot_id == bot_id)
            .with_context(|| format!("no delivery for {room_id}#{seq} @{bot_id}"))?;
        if row.state != DeliveryState::Unknown {
            bail!(
                "delivery {room_id}#{seq} @{bot_id} is {}, not unknown",
                row.state.as_str()
            );
        }
        match outcome {
            "delivered" => {
                self.store
                    .update_delivery_state(room_id, seq, bot_id, DeliveryState::Completed, "")
            }
            "skip" => self.store.update_delivery_state(
                room_id,
                seq,
                bot_id,
                DeliveryState::Skipped,
                "manually skipped",
            ),
            "retry" => {
                if !confirm {
                    bail!("--confirm is required to retry an unknown delivery");
                }
                self.store.update_delivery_state(
                    room_id,
                    seq,
                    bot_id,
                    DeliveryState::Pending,
                    "",
                )?;
                // The owner adjudicated, so the row's earlier launches no
                // longer count against this one.
                self.store.set_delivery_attempts(&row, 0)
            }
            _ => bail!("unknown outcome {outcome:?}; expected delivered, skip, or retry"),
        }
    }

    pub fn restart(&self, room_id: &str, bot_id: &str, confirm: bool) -> Result<()> {
        let room = self
            .store
            .get_room(room_id)?
            .with_context(|| format!("unknown room {room_id:?}"))?;
        if !room.roster.iter().any(|id| id == bot_id) {
            bail!("bot {bot_id:?} is not on room {:?} roster", room.title);
        }
        let bot = self
            .store
            .get_bot(bot_id)?
            .with_context(|| format!("unknown bot {bot_id:?}"))?;
        let panel = panel_name(self.store.root(), &room.id, &bot.id)?;
        let status = self.runtime.status(&panel)?;
        if status == PanelStatus::Working {
            bail!(
                "panel {panel} is working; wait for its turn to end, or stop it with tearoom hc kill {panel}"
            );
        }
        let waiting: Vec<String> = self
            .store
            .list_deliveries(Some(&room.id))?
            .into_iter()
            .filter(|d| {
                d.bot_id == bot.id
                    && matches!(d.state, DeliveryState::Submitted | DeliveryState::Unknown)
            })
            .map(|d| format!("{}#{}", room.id, d.seq))
            .collect();
        if !waiting.is_empty() && !confirm {
            bail!(
                "delivery {} is submitted or uncertain; inspect it, then pass --confirm to replace the panel",
                waiting.join(", ")
            );
        }
        self.store.clear_active_panel(&room.id, &bot.id)?;
        if status != PanelStatus::Missing {
            self.runtime.stop(&panel)?;
        }
        ensure_bot_home(self.store.root(), &bot, None)?;
        self.store.ensure_room_files_dir(&room.id)?;
        self.runtime
            .launch(&panel, &room.id, &bot, self.store.root())?;
        self.store.mark_active_panel(&room.id, &bot.id)?;
        Ok(())
    }

    fn deliver(&self, row: &DeliveryRow) -> Result<()> {
        let Some(bot) = self.store.get_bot(&row.bot_id)? else {
            return self.store.update_delivery_state(
                &row.room_id,
                row.seq,
                &row.bot_id,
                DeliveryState::Unknown,
                "target bot definition is missing",
            );
        };
        let mut status = self.runtime.status(&row.panel)?;
        if status == PanelStatus::Missing {
            // This pending row's prompt was never typed, and nothing earlier
            // is in flight (a submitted or unknown row would block the queue),
            // so a fresh panel cannot duplicate a turn. A panel that vanished
            // after its turn was typed is `unknown` via reconcile_submitted.
            // The launch is counted whatever killed the panel before it: one
            // that died between two pumps is counted by this launch.
            let previous_exit = self.runtime.exited(&row.panel)?;
            ensure_bot_home(self.store.root(), &bot, None)?;
            self.store.ensure_room_files_dir(&row.room_id)?;
            self.runtime
                .launch(&row.panel, &row.room_id, &bot, self.store.root())?;
            self.store.mark_active_panel(&row.room_id, &row.bot_id)?;
            if self.count_launch(row, previous_exit)? {
                return Ok(());
            }
            status = self.runtime.status(&row.panel)?;
        }
        if !matches!(status, PanelStatus::Idle | PanelStatus::Done) {
            // Not ready for its prompt; the next pump reads the panel again.
            return Ok(());
        }
        if let Some(child_id) = row.source_child_room.as_deref() {
            self.store.supersede_pending_child_events(
                &row.room_id,
                &row.bot_id,
                child_id,
                row.seq,
            )?;
            let still_pending = self
                .store
                .list_deliveries(Some(&row.room_id))?
                .into_iter()
                .any(|d| {
                    d.seq == row.seq && d.bot_id == row.bot_id && d.state == DeliveryState::Pending
                });
            if !still_pending {
                return Ok(());
            }
        }
        let wake = self.build_wake(row)?;
        self.store.update_delivery_state(
            &row.room_id,
            row.seq,
            &row.bot_id,
            DeliveryState::Submitting,
            "",
        )?;
        match self.runtime.submit(&row.panel, &wake, status) {
            Ok(res) if res.accepted => self.store.update_delivery_state(
                &row.room_id,
                row.seq,
                &row.bot_id,
                DeliveryState::Submitted,
                "",
            ),
            Ok(res) if res.pending => self.store.update_delivery_state(
                &row.room_id,
                row.seq,
                &row.bot_id,
                DeliveryState::Pending,
                "",
            ),
            Ok(_) => self.store.update_delivery_state(
                &row.room_id,
                row.seq,
                &row.bot_id,
                DeliveryState::Unknown,
                "hc did not confirm whether the panel started the turn",
            ),
            Err(err) => self.store.update_delivery_state(
                &row.room_id,
                row.seq,
                &row.bot_id,
                DeliveryState::Unknown,
                &format!("hc submit failed: {err:#}"),
            ),
        }
    }

    /// Counts one launch of this delivery's panel. At three launches with no
    /// submitted turn the delivery goes `unknown`, saying what happened and
    /// that nothing was sent, so a broken Bot command cannot relaunch forever.
    fn count_launch(&self, row: &DeliveryRow, previous_exit: Option<String>) -> Result<bool> {
        let attempts = row.attempts + 1;
        self.store.set_delivery_attempts(row, attempts)?;
        if attempts < DEAD_LAUNCHES {
            return Ok(false);
        }
        let why = previous_exit.unwrap_or_else(|| "no exit was recorded".to_owned());
        self.store.update_delivery_state(
            &row.room_id,
            row.seq,
            &row.bot_id,
            DeliveryState::Unknown,
            &format!("the Bot's command exited at once ({why}); the message was not sent"),
        )?;
        Ok(true)
    }

    fn build_wake(&self, row: &DeliveryRow) -> Result<String> {
        let room = self
            .store
            .get_room(&row.room_id)?
            .with_context(|| format!("missing room {}", row.room_id))?;
        let records = self
            .store
            .read(&row.room_id, row.seq.saturating_sub(1), None)?;
        let record = records
            .into_iter()
            .find(|r| r.seq == row.seq)
            .with_context(|| format!("missing record {}#{}", row.room_id, row.seq))?;
        Ok(routing::format_wake(self.store.root(), &room, &record))
    }
}

#[cfg(test)]
mod tests {
    use super::mock_runtime::MockRuntime;
    use super::*;
    use crate::collab::runtime::SubmitResult;
    use crate::core::{AppendRequest, Bot};
    use std::path::Path;

    struct Fixture {
        _dir: tempfile::TempDir,
        store: Store,
        room: String,
        bot: String,
        panel: String,
    }

    /// A management Room: no lifecycle close, so delivery edges are the only
    /// thing a pump can move.
    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Lead", &["pi".into()]).unwrap();
        let room = store
            .create_room("Lobby", None, std::slice::from_ref(&bot.id), None, &[])
            .unwrap();
        let panel = panel_name(store.root(), &room.id, &bot.id).unwrap();
        Fixture {
            _dir: dir,
            store,
            room: room.id,
            bot: bot.id,
            panel,
        }
    }

    fn address(f: &Fixture, text: &str) {
        f.store
            .append(
                &f.room,
                AppendRequest {
                    author: "owner",
                    content: &format!(r#"{{"text":"{text}","mentions":["{}"]}}"#, f.bot),
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
    }

    /// A `MockRuntime` with controllable delivery edges: fresh panels may
    /// die at launch or between pumps, and turns may never start.
    struct EdgeRuntime {
        inner: MockRuntime,
        dies_at_launch: bool,
        /// Why an absent panel ended, as an hc record of a finished terminal
        /// does; empty means absent panels leave no exit to read.
        exit_note: &'static str,
        /// Submits still answered `pending` before one is accepted;
        /// `u32::MAX` never accepts.
        held_submits: std::cell::Cell<u32>,
    }

    impl EdgeRuntime {
        fn dying() -> Self {
            Self {
                inner: MockRuntime::new(),
                dies_at_launch: true,
                exit_note: "127: zsh: command not found: /nonexistent/x",
                held_submits: std::cell::Cell::new(0),
            }
        }

        fn holding() -> Self {
            Self {
                inner: MockRuntime::new(),
                dies_at_launch: false,
                exit_note: "",
                held_submits: std::cell::Cell::new(u32::MAX),
            }
        }

        /// Panels die between pumps (never at launch), every turn stays
        /// unstarted, and an absent panel names its exit.
        fn dies_between_pumps() -> Self {
            Self {
                inner: MockRuntime::new(),
                dies_at_launch: false,
                exit_note: "1: startup failed",
                held_submits: std::cell::Cell::new(u32::MAX),
            }
        }
    }

    impl Runtime for EdgeRuntime {
        fn status(&self, panel: &str) -> Result<PanelStatus> {
            self.inner.status(panel)
        }
        fn launch(&self, panel: &str, room_id: &str, bot: &Bot, root: &Path) -> Result<()> {
            self.inner.launch(panel, room_id, bot, root)?;
            if self.dies_at_launch {
                self.inner.statuses.borrow_mut().remove(panel);
            }
            Ok(())
        }
        fn stop(&self, panel: &str) -> Result<()> {
            self.inner.stop(panel)
        }
        fn stop_room(&self, room_id: &str) -> Result<Vec<String>> {
            self.inner.stop_room(room_id)
        }
        fn submit(&self, panel: &str, task: &str, status: PanelStatus) -> Result<SubmitResult> {
            let held = self.held_submits.get();
            if held > 0 {
                self.held_submits.set(held - 1);
                return Ok(SubmitResult {
                    pending: true,
                    ..Default::default()
                });
            }
            self.inner.submit(panel, task, status)
        }
        fn exited(&self, panel: &str) -> Result<Option<String>> {
            Ok(
                (self.inner.status(panel)? == PanelStatus::Missing && !self.exit_note.is_empty())
                    .then_some(self.exit_note.to_owned()),
            )
        }
    }

    fn deliveries(f: &Fixture) -> Vec<DeliveryRow> {
        Dispatcher {
            store: f.store.clone(),
            runtime: MockRuntime::new(),
        }
        .deliveries(Some(&f.room))
        .unwrap()
    }

    #[test]
    fn a_pending_row_with_a_missing_panel_launches_fresh_and_stays_pending() {
        let f = fixture();
        // The old panel is gone, but its active row survives it.
        f.store.mark_active_panel(&f.room, &f.bot).unwrap();
        address(&f, "follow up");
        let dispatcher = Dispatcher {
            store: f.store.clone(),
            runtime: EdgeRuntime::holding(),
        };
        dispatcher.pump().unwrap();
        assert!(dispatcher
            .runtime
            .inner
            .calls
            .borrow()
            .iter()
            .any(|c| c.starts_with(&format!("launch:{}:{}", f.room, f.bot))));
        let rows = deliveries(&f);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].state, DeliveryState::Pending);
        assert_eq!(rows[0].attempts, 1);
    }

    #[test]
    fn three_dead_launches_leave_unknown_with_the_exit_named() {
        let f = fixture();
        address(&f, "build it");
        let dispatcher = Dispatcher {
            store: f.store.clone(),
            runtime: EdgeRuntime::dying(),
        };
        dispatcher.pump().unwrap();
        dispatcher.pump().unwrap();
        dispatcher.pump().unwrap();
        let launches = dispatcher
            .runtime
            .inner
            .calls
            .borrow()
            .iter()
            .filter(|c| c.starts_with("launch:"))
            .count();
        assert_eq!(launches, 3);
        let rows = deliveries(&f);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].state, DeliveryState::Unknown);
        assert_eq!(rows[0].attempts, 3);
        assert!(
            rows[0]
                .error
                .contains("127: zsh: command not found: /nonexistent/x"),
            "error: {}",
            rows[0].error
        );
        assert!(rows[0].error.contains("the message was not sent"));
    }

    /// The S10 walk's loss: a panel that comes up, never starts its turn,
    /// and dies before the next pump. The launch that replaces it counts
    /// the death, so three such launches end the delivery as `unknown`.
    #[test]
    fn a_panel_dead_between_pumps_is_counted_by_the_next_launch() {
        let f = fixture();
        address(&f, "build it");
        let dispatcher = Dispatcher {
            store: f.store.clone(),
            runtime: EdgeRuntime::dies_between_pumps(),
        };
        dispatcher.pump().unwrap();
        dispatcher
            .runtime
            .inner
            .statuses
            .borrow_mut()
            .remove(&f.panel);
        dispatcher.pump().unwrap();
        dispatcher
            .runtime
            .inner
            .statuses
            .borrow_mut()
            .remove(&f.panel);
        dispatcher.pump().unwrap();
        let launches = dispatcher
            .runtime
            .inner
            .calls
            .borrow()
            .iter()
            .filter(|c| c.starts_with("launch:"))
            .count();
        assert_eq!(launches, 3);
        let rows = deliveries(&f);
        assert_eq!(rows[0].state, DeliveryState::Unknown);
        assert_eq!(rows[0].attempts, 3);
        assert!(
            rows[0].error.contains("1: startup failed"),
            "error: {}",
            rows[0].error
        );
        assert!(rows[0].error.contains("the message was not sent"));
    }

    /// One death between pumps, then a relaunch that works: the message is
    /// delivered, and the two launches stay on the row.
    #[test]
    fn one_relaunch_that_then_works_is_delivered_with_two_launches() {
        let f = fixture();
        address(&f, "build it");
        let runtime = EdgeRuntime::dies_between_pumps();
        runtime.held_submits.set(1);
        let dispatcher = Dispatcher {
            store: f.store.clone(),
            runtime,
        };
        dispatcher.pump().unwrap();
        dispatcher
            .runtime
            .inner
            .statuses
            .borrow_mut()
            .remove(&f.panel);
        dispatcher.pump().unwrap();
        assert_eq!(deliveries(&f)[0].state, DeliveryState::Submitted);
        dispatcher
            .runtime
            .inner
            .statuses
            .borrow_mut()
            .insert(f.panel.clone(), PanelStatus::Done);
        dispatcher.pump().unwrap();
        let rows = deliveries(&f);
        assert_eq!(rows[0].state, DeliveryState::Completed);
        assert_eq!(rows[0].attempts, 2);
    }

    #[test]
    fn a_submitted_row_whose_panel_vanished_still_goes_unknown() {
        let f = fixture();
        address(&f, "build it");
        let dispatcher = Dispatcher {
            store: f.store.clone(),
            runtime: MockRuntime::new(),
        };
        dispatcher.pump().unwrap();
        assert_eq!(deliveries(&f)[0].state, DeliveryState::Submitted);
        dispatcher.runtime.statuses.borrow_mut().remove(&f.panel);
        dispatcher.pump().unwrap();
        let rows = deliveries(&f);
        assert_eq!(rows[0].state, DeliveryState::Unknown);
        assert!(
            rows[0]
                .error
                .contains("bot panel disappeared during delivery"),
            "error: {}",
            rows[0].error
        );
    }

    #[test]
    fn a_message_recorded_after_delivered_keeps_the_warm_panel() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Lead", &["pi".into()]).unwrap();
        let parent = store
            .create_room(
                "Proj",
                None,
                std::slice::from_ref(&bot.id),
                Some(&bot.id),
                &[],
            )
            .unwrap();
        let child = store
            .create_room(
                "Task",
                Some(&parent.id),
                std::slice::from_ref(&bot.id),
                None,
                &[],
            )
            .unwrap();
        let panel = panel_name(store.root(), &child.id, &bot.id).unwrap();
        let dispatcher = Dispatcher {
            store: store.clone(),
            runtime: MockRuntime::new(),
        };
        store
            .append(
                &child.id,
                AppendRequest {
                    author: "owner",
                    content: &format!(r#"{{"text":"do it","mentions":["{}"]}}"#, bot.id),
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        dispatcher.pump().unwrap();
        // The Bot ends its turn by recording `delivered`; the owner answers
        // seconds later, and the next pump sees both new records together.
        dispatcher
            .runtime
            .statuses
            .borrow_mut()
            .insert(panel, PanelStatus::Done);
        for content in [
            r#"{"text":"done","room_progress":"delivered"}"#.to_owned(),
            format!(r#"{{"text":"one more thing","mentions":["{}"]}}"#, bot.id),
        ] {
            store
                .append(
                    &child.id,
                    AppendRequest {
                        author: "owner",
                        content: &content,
                        idempotency_key: "",
                        allow_runtime_author: false,
                    },
                )
                .unwrap();
        }
        dispatcher.pump().unwrap();
        assert!(dispatcher
            .runtime
            .calls
            .borrow()
            .iter()
            .all(|c| !c.starts_with("stop_room:") && !c.starts_with("stop:")));
        let rows = dispatcher.deliveries(Some(&child.id)).unwrap();
        assert_eq!(rows[0].state, DeliveryState::Completed);
        assert_eq!(rows[1].state, DeliveryState::Submitted);
    }
}
