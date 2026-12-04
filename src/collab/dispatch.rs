//! Durable Room-to-panel dispatch over SQLite and herdr-core panels.
#[path = "dispatch/idle.rs"]
mod idle;
#[cfg(test)]
#[path = "dispatch/mock_runtime.rs"]
mod mock_runtime;
#[path = "dispatch/propagate.rs"]
mod propagate;
#[path = "dispatch/routing.rs"]
mod routing;

use super::bot_home::ensure_bot_home;
use super::panel_name;
use super::runtime::{PanelStatus, Runtime};
use crate::store::dispatch_db::{DeliveryRow, DeliveryState};
use crate::store::Store;
use anyhow::{bail, Context, Result};
pub use idle::{idle_limit, IdleClock};

pub struct Dispatcher<R> {
    pub store: Store,
    pub runtime: R,
}

impl<R: Runtime> Dispatcher<R> {
    pub fn deliveries(&self, room_filter: Option<&str>) -> Result<Vec<DeliveryRow>> {
        let filter = match room_filter {
            Some(r) => Some(self.store.resolve_room(r)?.id),
            None => None,
        };
        self.store.list_deliveries(filter.as_deref())
    }

    pub fn pump(&self) -> Result<()> {
        self.store.recover_submitting()?;
        self.reconcile_submitted()?;
        routing::scan(&self.store)?;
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
        Ok(())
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
                self.store
                    .update_delivery_state(room_id, seq, bot_id, DeliveryState::Pending, "")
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
            if self.store.is_active_panel(&row.room_id, &row.bot_id)? {
                return self.store.update_delivery_state(
                    &row.room_id,
                    row.seq,
                    &row.bot_id,
                    DeliveryState::Unknown,
                    "previously active panel disappeared; inspect and run room restart or service resolve",
                );
            }
            ensure_bot_home(self.store.root(), &bot, None)?;
            self.store.ensure_room_files_dir(&row.room_id)?;
            self.runtime
                .launch(&row.panel, &row.room_id, &bot, self.store.root())?;
            self.store.mark_active_panel(&row.room_id, &row.bot_id)?;
            status = self.runtime.status(&row.panel)?;
        }
        if !matches!(status, PanelStatus::Idle | PanelStatus::Done) {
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
