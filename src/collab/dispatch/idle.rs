//! Idle panel release: the mechanics of giving a Room's panels back, shared by
//! close (`Delivered` / `Canceled`) and by the idle limit.
use crate::collab::panel_name;
use crate::collab::runtime::{PanelStatus, Runtime};
use crate::store::dispatch_db::DeliveryState;
use crate::store::Store;
use anyhow::Result;
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

/// Idle time before panels are released and the service exits; `TEAROOM_IDLE_SECS` overrides it.
pub const DEFAULT_IDLE_SECS: u64 = 30 * 60;
/// Panel state is re-read on this cadence rather than on every dispatch pump.
const SWEEP: Duration = Duration::from_secs(5);

pub fn idle_limit() -> Duration {
    parse_idle_limit(std::env::var("TEAROOM_IDLE_SECS").ok().as_deref())
}

/// A positive whole number of seconds; anything else falls back to the default.
fn parse_idle_limit(value: Option<&str>) -> Duration {
    value
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .map_or(Duration::from_secs(DEFAULT_IDLE_SECS), Duration::from_secs)
}

/// Whether any delivery to `room` (to any Room when `None`) is queued or in flight.
/// `unknown` is excluded: it waits for the owner, not for a live panel.
pub(super) fn in_flight(store: &Store, room: Option<&str>) -> Result<bool> {
    Ok(store.list_deliveries(room)?.iter().any(|d| {
        matches!(
            d.state,
            DeliveryState::Pending | DeliveryState::Submitting | DeliveryState::Submitted
        )
    }))
}

/// Stops every panel of `room`; the rows go only once hc confirmed the kill, so a
/// failed stop leaves the Room tracked and retried.
pub(super) fn release_room<R: Runtime>(store: &Store, runtime: &R, room_id: &str) -> Result<bool> {
    match runtime.stop_room(room_id) {
        Ok(_) => {
            store.clear_room_active_panels(room_id)?;
            Ok(true)
        }
        Err(_) => Ok(false),
    }
}

/// Per-Room idle clocks for one dispatcher host; a fresh service starts with none.
pub struct IdleClock {
    limit: Duration,
    every: Duration,
    since: HashMap<String, Instant>,
    swept: Option<Instant>,
    live_seen: bool,
    empty_since: Option<Instant>,
}

impl IdleClock {
    pub fn new(limit: Duration) -> Self {
        Self::with_sweep(limit, SWEEP)
    }

    #[cfg(test)]
    pub(crate) fn immediate(limit: Duration) -> Self {
        Self::with_sweep(limit, Duration::ZERO)
    }

    fn with_sweep(limit: Duration, every: Duration) -> Self {
        Self {
            limit,
            every,
            since: HashMap::new(),
            swept: None,
            live_seen: true,
            empty_since: None,
        }
    }

    /// Releases panels of every Room idle for the limit; returns those Room ids.
    pub fn sweep(&mut self, store: &Store, runtime: &impl Runtime) -> Result<Vec<String>> {
        let now = Instant::now();
        if self
            .swept
            .is_some_and(|at| now.duration_since(at) < self.every)
        {
            return Ok(Vec::new());
        }
        self.swept = Some(now);
        let rows = store.list_active_panels()?;
        let mut rooms: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (room, bot) in &rows {
            rooms.entry(room.as_str()).or_default().push(bot.as_str());
        }
        self.live_seen = false;
        let mut released = Vec::new();
        for (room, bots) in rooms {
            let mut idle = !in_flight(store, Some(room))?;
            let mut live = false;
            for bot in bots {
                let panel = panel_name(store.root(), room, bot)?;
                match runtime.status(&panel) {
                    // Only observed idleness counts: a live panel that is not
                    // idle keeps its Room, and a missing one keeps its row.
                    Ok(PanelStatus::Idle | PanelStatus::Done) => live = true,
                    Ok(PanelStatus::Missing) => idle = false,
                    _ => {
                        live = true;
                        idle = false;
                    }
                }
            }
            if !idle {
                self.since.remove(room);
                self.live_seen |= live;
                continue;
            }
            let since = *self.since.entry(room.to_owned()).or_insert(now);
            if now.duration_since(since) >= self.limit && release_room(store, runtime, room)? {
                self.since.remove(room);
                released.push(room.to_owned());
            } else {
                self.live_seen |= live;
            }
        }
        Ok(released)
    }

    /// How long the workspace has had no live panel and nothing in flight, if it
    /// has. Nothing is known to be idle before the first sweep.
    pub fn workspace_idle_for(&mut self, store: &Store) -> Result<Option<Duration>> {
        let now = Instant::now();
        let quiet = self.swept.is_some() && !self.live_seen && !in_flight(store, None)?;
        self.empty_since = if quiet {
            Some(self.empty_since.unwrap_or(now))
        } else {
            None
        };
        Ok(self.empty_since.map(|at| now.duration_since(at)))
    }

    pub fn limit(&self) -> Duration {
        self.limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collab::dispatch::mock_runtime::MockRuntime;
    use crate::collab::dispatch::Dispatcher;
    use crate::core::AppendRequest;
    use crate::store::dispatch_db::DeliveryRow;

    struct Fixture {
        _dir: tempfile::TempDir,
        store: Store,
        runtime: MockRuntime,
        room: String,
        bot: String,
        panel: String,
    }

    /// A management Room carries no lifecycle, so only the idle limit can release it.
    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Lead", &["pi".into()]).unwrap();
        let room = store
            .create_room("Lobby", None, std::slice::from_ref(&bot.id), None, &[])
            .unwrap();
        let runtime = MockRuntime::new();
        let panel = panel_name(store.root(), &room.id, &bot.id).unwrap();
        runtime
            .rooms
            .borrow_mut()
            .insert(panel.clone(), room.id.clone());
        runtime
            .statuses
            .borrow_mut()
            .insert(panel.clone(), PanelStatus::Idle);
        store.mark_active_panel(&room.id, &bot.id).unwrap();
        // A delivery points at a Record, so the Room needs one to address.
        store
            .append(
                &room.id,
                AppendRequest {
                    author: "owner",
                    content: r#"{"text":"a note that wakes nobody"}"#,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        Fixture {
            _dir: dir,
            store,
            runtime,
            room: room.id,
            bot: bot.id,
            panel,
        }
    }

    fn set_status(f: &Fixture, status: PanelStatus) {
        f.runtime
            .statuses
            .borrow_mut()
            .insert(f.panel.clone(), status);
    }

    fn set_delivery(f: &Fixture, state: DeliveryState) {
        f.store
            .update_delivery_state(&f.room, 1, &f.bot, state, "")
            .unwrap();
    }

    fn insert_delivery(f: &Fixture, state: DeliveryState) {
        f.store
            .insert_delivery(&DeliveryRow {
                room_id: f.room.clone(),
                seq: 1,
                bot_id: f.bot.clone(),
                panel: f.panel.clone(),
                state,
                error: String::new(),
                source_child_room: None,
                attempts: 0,
            })
            .unwrap();
    }

    fn sweep(f: &Fixture, clock: &mut IdleClock) -> Vec<String> {
        clock.sweep(&f.store, &f.runtime).unwrap()
    }

    #[test]
    fn idle_room_is_released_once_the_limit_passes() {
        let f = fixture();
        let mut clock = IdleClock::immediate(Duration::from_secs(3600));
        assert!(sweep(&f, &mut clock).is_empty());
        assert!(f.store.is_active_panel(&f.room, &f.bot).unwrap());
        clock.limit = Duration::ZERO;
        assert_eq!(sweep(&f, &mut clock), vec![f.room.clone()]);
        assert!(!f.store.has_active_panels().unwrap());
        assert_eq!(f.runtime.status(&f.panel).unwrap(), PanelStatus::Missing);
    }

    #[test]
    fn a_room_that_turns_busy_starts_its_idle_clock_over() {
        let f = fixture();
        let mut clock = IdleClock::immediate(Duration::from_millis(150));
        assert!(sweep(&f, &mut clock).is_empty());
        std::thread::sleep(Duration::from_millis(200));
        set_status(&f, PanelStatus::Working);
        assert!(sweep(&f, &mut clock).is_empty());
        set_status(&f, PanelStatus::Idle);
        // Still idle for no time at all: an unreset clock would have released here.
        assert!(sweep(&f, &mut clock).is_empty());
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(sweep(&f, &mut clock), vec![f.room.clone()]);
    }

    #[test]
    fn only_observed_idle_panels_are_released() {
        for (status, idle, live) in [
            (PanelStatus::Idle, true, true),
            (PanelStatus::Done, true, true),
            // Working with nothing in flight is still live work.
            (PanelStatus::Working, false, true),
            (PanelStatus::Blocked, false, true),
            (PanelStatus::Unknown, false, true),
            (PanelStatus::Missing, false, false),
        ] {
            let f = fixture();
            set_status(&f, status);
            let mut clock = IdleClock::immediate(Duration::from_secs(3600));
            assert!(sweep(&f, &mut clock).is_empty(), "{status:?}");
            assert_eq!(clock.live_seen, live, "{status:?}");
            assert_eq!(
                clock.workspace_idle_for(&f.store).unwrap().is_none(),
                live,
                "{status:?}"
            );
            clock.limit = Duration::ZERO;
            assert_eq!(!sweep(&f, &mut clock).is_empty(), idle, "{status:?}");
            assert_eq!(f.store.has_active_panels().unwrap(), !idle, "{status:?}");
            // A Room released in this sweep no longer counts as live.
            assert_eq!(clock.live_seen, live && !idle, "{status:?}");
            assert_eq!(
                clock.workspace_idle_for(&f.store).unwrap().is_none(),
                live && !idle,
                "{status:?}"
            );
        }
    }

    #[test]
    fn queued_or_submitted_delivery_blocks_release_but_unknown_does_not() {
        let f = fixture();
        let mut clock = IdleClock::immediate(Duration::ZERO);
        insert_delivery(&f, DeliveryState::Pending);
        assert!(sweep(&f, &mut clock).is_empty());
        set_delivery(&f, DeliveryState::Submitted);
        assert!(sweep(&f, &mut clock).is_empty());
        set_delivery(&f, DeliveryState::Unknown);
        assert_eq!(sweep(&f, &mut clock), vec![f.room.clone()]);
    }

    #[test]
    fn workspace_is_idle_only_with_no_live_panel_and_nothing_in_flight() {
        let f = fixture();
        let mut clock = IdleClock::immediate(Duration::from_secs(3600));
        // Before the first sweep nothing is known to be idle.
        assert_eq!(clock.workspace_idle_for(&f.store).unwrap(), None);
        assert!(sweep(&f, &mut clock).is_empty());
        assert_eq!(clock.workspace_idle_for(&f.store).unwrap(), None);
        // A dead panel keeps its row, but nothing is live: the workspace is idle.
        f.runtime.statuses.borrow_mut().clear();
        assert!(sweep(&f, &mut clock).is_empty());
        assert!(f.store.has_active_panels().unwrap());
        assert!(clock.workspace_idle_for(&f.store).unwrap().is_some());
        // A queued delivery is work even with nothing live.
        insert_delivery(&f, DeliveryState::Pending);
        assert_eq!(clock.workspace_idle_for(&f.store).unwrap(), None);
    }

    #[test]
    fn failed_stop_keeps_the_room_tracked_for_a_retry() {
        let f = fixture();
        f.runtime
            .failing_stop_rooms
            .borrow_mut()
            .push(f.room.clone());
        let mut clock = IdleClock::immediate(Duration::ZERO);
        assert!(sweep(&f, &mut clock).is_empty());
        assert!(sweep(&f, &mut clock).is_empty());
        assert!(f.store.has_active_panels().unwrap());
        f.runtime.failing_stop_rooms.borrow_mut().clear();
        assert_eq!(sweep(&f, &mut clock), vec![f.room.clone()]);
    }

    #[test]
    fn idle_limit_reads_positive_seconds_and_otherwise_defaults() {
        assert_eq!(parse_idle_limit(Some("7")), Duration::from_secs(7));
        assert_eq!(parse_idle_limit(Some(" 90 ")), Duration::from_secs(90));
        for raw in [None, Some(""), Some("0"), Some("-5"), Some("soon")] {
            assert_eq!(
                parse_idle_limit(raw),
                Duration::from_secs(DEFAULT_IDLE_SECS),
                "{raw:?}"
            );
        }
    }

    #[test]
    fn the_dispatcher_sweeps_through_its_runtime() {
        let f = fixture();
        let runtime = MockRuntime::new();
        runtime
            .rooms
            .borrow_mut()
            .insert(f.panel.clone(), f.room.clone());
        runtime
            .statuses
            .borrow_mut()
            .insert(f.panel.clone(), PanelStatus::Idle);
        let dispatcher = Dispatcher {
            store: f.store.clone(),
            runtime,
        };
        let mut clock = IdleClock::immediate(Duration::ZERO);
        assert_eq!(
            dispatcher.release_idle(&mut clock).unwrap(),
            vec![f.room.clone()]
        );
        assert!(!f.store.has_active_panels().unwrap());
    }
}
