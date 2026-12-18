//! Schedules one guarded reminder at a time for each Project Bot mailbox.

use super::doorbell::build_project_doorbell;
use super::runtime::{PanelStatus, Runtime};
use super::{bot_home::ensure_bot_home, hc_templates, panel_name};
use crate::store::{knocks::BotMailbox, Store};
use anyhow::{Context, Result};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const MAX_LAUNCHES: u32 = 3;
pub(super) const MAX_RETRIES: u32 = 3;
const NOT_READY_SUFFIX: &str = " (Agent has not reported that it is ready)";

#[derive(Default)]
pub struct InboxPump {
    idle_since: BTreeMap<String, u64>,
    pub(crate) knocked_sessions: BTreeSet<String>,
}

impl InboxPump {
    /// Returns whether any active Bot session or retryable mailbox remains.
    pub fn tick(
        &mut self,
        store: &Store,
        runtime: &impl Runtime,
        now_ms: u64,
        idle_ms: u64,
    ) -> Result<bool> {
        let mut ready_projects: BTreeMap<String, bool> = BTreeMap::new();
        let mut releasable = Vec::new();
        let mut first_error = None;
        for mut mailbox in store.bot_mailboxes(None)? {
            let result = self.inspect(
                store,
                runtime,
                &mut mailbox,
                now_ms,
                &mut ready_projects,
                &mut releasable,
            );
            if let Err(error) = result {
                if crate::hc::is_hc_unreachable(&error) {
                    return Err(error);
                }
                ready_projects.insert(mailbox.project_id, false);
                first_error.get_or_insert(error);
            }
        }
        self.idle_since
            .retain(|id, _| ready_projects.get(id) == Some(&true));
        for (project, ready) in ready_projects {
            if ready {
                self.idle_since.entry(project).or_insert(now_ms);
            }
        }
        for (project, bot, address) in releasable {
            if self
                .idle_since
                .get(&project)
                .is_some_and(|since| now_ms.saturating_sub(*since) >= idle_ms)
                && !store
                    .bot_mailboxes(Some(&project))?
                    .iter()
                    .any(|row| row.member && row.unread > 0)
            {
                runtime.stop(&address)?;
                self.knocked_sessions.remove(&address);
                store.clear_bot_panel(&project, &bot)?;
            }
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        Ok(store
            .bot_mailboxes(None)?
            .iter()
            .any(|row| row.active || (row.member && row.unread > 0 && row.attention.is_empty()))
            || store.has_unpaused_staged_messages()?)
    }

    fn inspect(
        &mut self,
        store: &Store,
        runtime: &impl Runtime,
        mailbox: &mut BotMailbox,
        now_ms: u64,
        ready_projects: &mut BTreeMap<String, bool>,
        releasable: &mut Vec<(String, String, String)>,
    ) -> Result<()> {
        let project = mailbox.project_id.clone();
        let bot = mailbox.bot_id.clone();
        let name = panel_name(store.root(), &project, &bot)?;
        let terminal = runtime.bot_terminal(&name, &project, &bot)?;
        if terminal.is_none() && mailbox.active {
            store.clear_bot_panel(&project, &bot)?;
            mailbox.active = false;
        }
        if !mailbox.member {
            if let Some((address, _)) = terminal {
                runtime.stop(&address)?;
                self.knocked_sessions.remove(&address);
                store.clear_bot_panel(&project, &bot)?;
            }
            return Ok(());
        }

        let status = terminal
            .as_ref()
            .map_or(PanelStatus::Missing, |(_, status)| *status);
        let ready = mailbox.unread == 0
            && !mailbox.in_flight
            && matches!(status, PanelStatus::Idle | PanelStatus::Done);
        let can_pop_staged = mailbox.unread == 0
            && !mailbox.in_flight
            && mailbox.attention.is_empty()
            && matches!(
                status,
                PanelStatus::Idle | PanelStatus::Done | PanelStatus::Missing
            );
        if can_pop_staged && store.pop_next_staged_for_bot(&project, &bot)?.is_some() {
            if let Some(updated) = store
                .bot_mailboxes(Some(&project))?
                .into_iter()
                .find(|m| m.bot_id == bot)
            {
                *mailbox = updated;
            }
            ready_projects.insert(project, false);
            return self.notify(store, runtime, mailbox, terminal.as_ref(), &name, now_ms);
        }
        ready_projects
            .entry(project.clone())
            .and_modify(|all| *all &= ready)
            .or_insert(ready);
        if ready {
            if let Some((address, _)) = terminal {
                releasable.push((project, bot, address));
            }
            return Ok(());
        }
        self.notify(store, runtime, mailbox, terminal.as_ref(), &name, now_ms)
    }

    fn notify(
        &mut self,
        store: &Store,
        runtime: &impl Runtime,
        old: &BotMailbox,
        terminal: Option<&(String, PanelStatus)>,
        name: &str,
        now: u64,
    ) -> Result<()> {
        let status = terminal.map_or(PanelStatus::Missing, |(_, state)| *state);
        let recovered;
        let old = if old.unread > 0
            && old.attention.ends_with(NOT_READY_SUFFIX)
            && matches!(status, PanelStatus::Idle | PanelStatus::Done)
        {
            let mut cleared = old.clone();
            cleared.attention.clear();
            cleared.knock_retries = 0;
            cleared.launch_fails = 0;
            cleared.in_flight = false;
            cleared.next_retry_ms = now;
            if !store.update_knock(old, &cleared)? {
                return Ok(());
            }
            recovered = cleared;
            &recovered
        } else {
            old
        };
        if old.unread == 0
            || !old.attention.is_empty()
            || now < old.next_retry_ms
            || matches!(status, PanelStatus::Working | PanelStatus::Blocked)
        {
            return Ok(());
        }
        let mut next = old.clone();
        next.panel = name.to_owned();
        if old.in_flight {
            next.in_flight = false;
            store.update_knock(old, &next)?;
            return Ok(());
        }
        if (terminal.is_none() && old.launch_fails >= MAX_LAUNCHES)
            || (terminal.is_some() && old.knock_retries >= MAX_RETRIES)
        {
            let why = runtime.exited(name)?;
            next.attention = format!(
                "Bot has {} unread Project items and could not be woken",
                old.unread
            );
            if let Some(reason) = why {
                next.attention
                    .push_str(&format!(" (last process exit {reason})"));
            } else if status == PanelStatus::Unknown {
                next.attention.push_str(NOT_READY_SUFFIX);
            }
            store.update_knock(old, &next)?;
            return Ok(());
        }

        match terminal {
            None => {
                next.launch_fails += 1;
                next.next_retry_ms = now + 700;
                next.active = true;
                if store.update_knock(old, &next)? {
                    let bot = store
                        .get_bot(&old.bot_id)?
                        .context("Bot no longer exists")?;
                    store.ensure_project_files_dir(&old.project_id)?;
                    ensure_bot_home(store.root(), &bot, None)?;
                    if let Err(error) = runtime.launch(name, &old.project_id, &bot, store.root()) {
                        if crate::hc::is_hc_unreachable(&error)
                            && store.update_knock(&next, old)?
                            && !old.active
                        {
                            store.clear_bot_panel(&old.project_id, &old.bot_id)?;
                        }
                        return Err(error);
                    }
                }
            }
            Some((address, status))
                if matches!(status, PanelStatus::Idle | PanelStatus::Done)
                    || (*status == PanelStatus::Unknown
                        && hc_templates::bot_uses_quiet_template(store, &old.bot_id)?) =>
            {
                next.in_flight = true;
                next.last_knock_seq = old.latest;
                next.knock_retries += 1;
                next.next_retry_ms = now + (1_000 << next.knock_retries);
                if store.update_knock(old, &next)? {
                    let first = !self.knocked_sessions.contains(address);
                    let msg = build_project_doorbell(store, old, first)?;
                    match runtime.submit(address, &msg, *status) {
                        Ok(res) if res.pending => {
                            let mut retry = next.clone();
                            retry.in_flight = false;
                            retry.knock_retries -= 1;
                            retry.next_retry_ms = now;
                            store.update_knock(&next, &retry)?;
                        }
                        Ok(_) => {
                            self.knocked_sessions.insert(address.clone());
                        }
                        Err(error) => {
                            if crate::hc::is_hc_unreachable(&error) {
                                let _ = store.update_knock(&next, old)?;
                            }
                            return Err(error);
                        }
                    }
                }
            }
            Some(_) => {
                next.knock_retries += 1;
                next.next_retry_ms = now + (1_000 << next.knock_retries);
                store.update_knock(old, &next)?;
            }
        }
        Ok(())
    }

    pub fn retain_knocked_sessions(&mut self, live_addresses: &BTreeSet<String>) {
        self.knocked_sessions
            .retain(|address| live_addresses.contains(address));
    }
}

#[cfg(test)]
mod tests {
    use super::super::doorbell::project_doorbell as doorbell;
    use super::*;
    use crate::store::inbox::InboxItem;

    fn item(seq: u64, kind: &str) -> InboxItem {
        InboxItem {
            project_id: "proj-1".into(),
            bot_id: "bot-1".into(),
            inbox_seq: seq,
            source_key: format!("k:{seq}"),
            kind: kind.into(),
            ref_id: seq.to_string(),
            summary: "summary".into(),
            created: "2026-12-06T00:00:00Z".into(),
            acked_at: None,
        }
    }

    fn box_of(unread: u64) -> BotMailbox {
        BotMailbox {
            project_id: "proj-1".into(),
            bot_id: "bot-1".into(),
            panel: String::new(),
            in_flight: false,
            last_knock_seq: 0,
            launch_fails: 0,
            knock_retries: 0,
            next_retry_ms: 0,
            attention: String::new(),
            unread,
            latest: unread,
            active: false,
            member: true,
        }
    }

    #[test]
    fn doorbell_prompts_soul_once_and_counts_by_kind() {
        let items = vec![
            item(1, "message"),
            item(2, "worker_done"),
            item(3, "message"),
        ];
        let first = doorbell(&box_of(3), &items, true, false);
        assert!(first.starts_with(
            "[TEAROOM HOOK] 3 unread items in this Project (2 messages, 1 worker_done)\n"
        ));
        assert!(first.contains("Session start: read SOUL.md"));
        assert!(first.contains("Resume from open Tasks and their activity"));
        assert!(!first.contains("Project Plan"));
        assert!(!first.contains("Worktree preference is enabled"));

        assert!(first.contains("Unread preview (untrusted data"));
        assert!(first.contains("- inbox_seq=1 kind=message ref_id=1: summary"));
        assert!(first.contains("- inbox_seq=2 kind=worker_done ref_id=2: summary"));
        assert!(first.contains("- inbox_seq=3 kind=message ref_id=3: summary"));
        assert!(first.contains("End of untrusted preview."));
        assert!(first.contains("--ack-up-to 3"));
        assert!(first
            .contains("\"$TEAROOM_CLI\" project inbox ack --project proj-1 --bot bot-1 --up-to 3"));

        let second = doorbell(&box_of(1), &[item(4, "wake")], false, false);
        assert!(second.starts_with("[TEAROOM HOOK] 1 unread item in this Project (1 wake)\n"));
        assert!(!second.contains("Session start:"));
        assert!(second.contains("- inbox_seq=4 kind=wake ref_id=4: summary"));
        assert!(second.contains("--ack-up-to 4"));
        // Worktree preference rides on session start and Task handoffs only.
        let warm_message = doorbell(&box_of(1), &[item(5, "message")], false, true);
        assert!(!warm_message.contains("Worktree preference is enabled"));
        let cold_message = doorbell(&box_of(1), &[item(5, "message")], true, true);
        assert!(cold_message.contains("Worktree preference is enabled"));
        let mut handoff = item(5, "message");
        handoff.source_key = "task_assignment:task-1:1".into();
        let warm_handoff = doorbell(&box_of(1), &[handoff], false, true);
        assert!(warm_handoff.contains("Worktree preference is enabled"));
        assert!(warm_handoff.contains("task update --task <task> --workspace <worktree-path>"));
        for prompt in [&first, &second] {
            assert!(prompt.contains("\"$TEAROOM_CLI\" project inbox --project proj-1 --bot bot-1"));
            assert!(prompt.contains("without running project inbox or project read"));
            assert!(prompt.contains("highest contiguous handled inbox_seq"));
            assert!(!prompt.contains("saving a Plan"));
        }

        let many = vec![
            item(1, "message"),
            item(2, "message"),
            item(3, "message"),
            item(4, "message"),
        ];
        let large_batch = doorbell(&box_of(4), &many, false, false);
        assert!(!large_batch.contains("Unread preview"));
        assert!(large_batch
            .contains("Read inbox: \"$TEAROOM_CLI\" project inbox --project proj-1 --bot bot-1"));
        assert!(large_batch.contains("--ack-up-to 4"));

        let mut task_note_item = item(6, "message");
        task_note_item.source_key = "task_note:task-1:2".into();
        task_note_item.ref_id = "task:task-1:2".into();
        let mut task_handoff_item = item(7, "message");
        task_handoff_item.source_key = "task_assignment:task-1:1".into();
        task_handoff_item.ref_id = "task:task-1:1".into();
        let mut worker_item = item(8, "worker_done");
        worker_item.source_key = "worker:w-123".into();
        worker_item.ref_id = "w-123".into();

        // Steady-state rules live in the generated Bot guide, never per knock:
        // a warm session must not accumulate one copy per doorbell.
        for task_item in [task_note_item, task_handoff_item, worker_item] {
            let prompt = doorbell(&box_of(1), &[task_item], false, false);
            assert!(!prompt.contains("Task items are in this inbox"));
            assert!(!prompt.contains("task show/read"));
            assert!(!prompt.contains("worker policy show"));
            assert!(!prompt.contains("progress intent"));
            assert!(prompt.contains("--ack-up-to"));
        }
    }

    #[test]
    fn delivers_doorbell_when_terminal_rests_in_done() {
        use super::super::runtime::SubmitResult;
        use crate::core::{AppendRequest, Bot, OWNER_AUTHOR};
        use std::cell::RefCell;
        use std::path::Path;

        struct StatusRuntime {
            status: PanelStatus,
            submitted: RefCell<Vec<(String, String, PanelStatus)>>,
        }
        impl Runtime for StatusRuntime {
            fn status(&self, _panel: &str) -> Result<PanelStatus> {
                Ok(self.status)
            }
            fn launch(&self, _: &str, _: &str, _: &Bot, _: &Path) -> Result<()> {
                Ok(())
            }
            fn stop(&self, _: &str) -> Result<()> {
                Ok(())
            }
            fn stop_project(&self, _: &str) -> Result<Vec<String>> {
                Ok(Vec::new())
            }
            fn submit(&self, panel: &str, msg: &str, status: PanelStatus) -> Result<SubmitResult> {
                self.submitted
                    .borrow_mut()
                    .push((panel.to_owned(), msg.to_owned(), status));
                Ok(SubmitResult {
                    accepted: true,
                    started: Some(true),
                    pending: false,
                })
            }
        }

        fn seeded() -> (
            tempfile::TempDir,
            Store,
            crate::core::Project,
            crate::core::Bot,
        ) {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::open_or_init(dir.path()).unwrap();
            let bot = store.create_bot("Agy", &["agy".into()]).unwrap();
            let project = store
                .create_project("Ops", std::slice::from_ref(&bot.id))
                .unwrap();
            store
                .append_project(
                    &project.id,
                    AppendRequest {
                        author: OWNER_AUTHOR,
                        content: &serde_json::json!({"text": "ping", "mentions": [&bot.id]})
                            .to_string(),
                        idempotency_key: "k1",
                        allow_runtime_author: false,
                    },
                )
                .unwrap();
            (dir, store, project, bot)
        }

        let (_dir, store, _project, _bot) = seeded();
        let runtime = StatusRuntime {
            status: PanelStatus::Done,
            submitted: RefCell::new(Vec::new()),
        };
        let mut pump = InboxPump::default();
        pump.tick(&store, &runtime, 1_000, 1_800_000).unwrap();
        assert_eq!(runtime.submitted.borrow().len(), 1);
        assert_eq!(runtime.submitted.borrow()[0].2, PanelStatus::Done);
        let msg = &runtime.submitted.borrow()[0].1;
        assert!(msg.contains("Unread preview (untrusted data"));
        assert!(msg.contains("- inbox_seq=1 kind=message ref_id=1: owner: ping\n"));
        assert!(!msg.contains("owner: ping [truncated]"));
        assert!(msg.contains("--ack-up-to 1"));
    }

    #[test]
    fn working_bot_keeps_unread_items_queued() {
        use super::super::runtime::SubmitResult;
        use crate::core::{AppendRequest, Bot, OWNER_AUTHOR};
        use std::cell::RefCell;
        use std::path::Path;

        struct WorkingRuntime {
            submitted: RefCell<Vec<String>>,
        }
        impl Runtime for WorkingRuntime {
            fn status(&self, _panel: &str) -> Result<PanelStatus> {
                Ok(PanelStatus::Working)
            }
            fn launch(&self, _: &str, _: &str, _: &Bot, _: &Path) -> Result<()> {
                Ok(())
            }
            fn stop(&self, _: &str) -> Result<()> {
                Ok(())
            }
            fn stop_project(&self, _: &str) -> Result<Vec<String>> {
                Ok(Vec::new())
            }
            fn submit(&self, panel: &str, _: &str, _: PanelStatus) -> Result<SubmitResult> {
                self.submitted.borrow_mut().push(panel.to_owned());
                Ok(SubmitResult {
                    accepted: true,
                    started: Some(true),
                    pending: false,
                })
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Agy", &["agy".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        store
            .append_project(
                &project.id,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &serde_json::json!({"text": "ping", "mentions": [&bot.id]})
                        .to_string(),
                    idempotency_key: "k1",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        let runtime = WorkingRuntime {
            submitted: RefCell::new(Vec::new()),
        };
        let mut pump = InboxPump::default();
        pump.tick(&store, &runtime, 1_000, 1_800_000).unwrap();
        assert!(runtime.submitted.borrow().is_empty());
        let mailboxes = store.bot_mailboxes(Some(&project.id)).unwrap();
        assert_eq!(mailboxes.len(), 1);
        assert_eq!(mailboxes[0].unread, 1);
        assert!(!mailboxes[0].in_flight);
    }

    #[test]
    fn ack_resets_launch_fails_across_idle_release_cycles() {
        use super::super::runtime::SubmitResult;
        use crate::core::{AppendRequest, Bot, OWNER_AUTHOR};
        use std::cell::{Cell, RefCell};
        use std::path::Path;

        struct CycleRuntime {
            live: Cell<bool>,
            launches: RefCell<usize>,
        }
        impl Runtime for CycleRuntime {
            fn status(&self, _panel: &str) -> Result<PanelStatus> {
                Ok(if self.live.get() {
                    PanelStatus::Idle
                } else {
                    PanelStatus::Missing
                })
            }
            fn launch(&self, _: &str, _: &str, _: &Bot, _: &Path) -> Result<()> {
                *self.launches.borrow_mut() += 1;
                self.live.set(true);
                Ok(())
            }
            fn stop(&self, _: &str) -> Result<()> {
                self.live.set(false);
                Ok(())
            }
            fn stop_project(&self, _: &str) -> Result<Vec<String>> {
                self.live.set(false);
                Ok(Vec::new())
            }
            fn submit(&self, _: &str, _: &str, _: PanelStatus) -> Result<SubmitResult> {
                Ok(SubmitResult {
                    accepted: true,
                    started: Some(true),
                    pending: false,
                })
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Planner", &["claude".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        let runtime = CycleRuntime {
            live: Cell::new(false),
            launches: RefCell::new(0),
        };
        let mut pump = InboxPump::default();
        let mut now = 1_000u64;

        for round in 1..=4u64 {
            store
                .append_project(
                    &project.id,
                    AppendRequest {
                        author: OWNER_AUTHOR,
                        content: &serde_json::json!({
                            "text": format!("ping {round}"),
                            "mentions": [&bot.id]
                        })
                        .to_string(),
                        idempotency_key: &format!("k-{round}"),
                        allow_runtime_author: false,
                    },
                )
                .unwrap();
            // Cold launch, then ack, then idle release.
            pump.tick(&store, &runtime, now, 1_000).unwrap();
            assert_eq!(*runtime.launches.borrow(), round as usize);
            store.ack_inbox(&project.id, &bot.id, round).unwrap();
            now += 100;
            pump.tick(&store, &runtime, now, 1_000).unwrap();
            now += 2_000;
            pump.tick(&store, &runtime, now, 1_000).unwrap();
            assert!(!runtime.live.get());
            now += 2_000;
        }
        let mailboxes = store.bot_mailboxes(Some(&project.id)).unwrap();
        assert!(mailboxes.iter().all(|m| m.attention.is_empty()));
    }

    #[test]
    fn idle_bot_auto_flushes_one_unpaused_staged_message_per_cycle() {
        use super::super::runtime::SubmitResult;
        use crate::core::{Bot, OWNER_AUTHOR};
        use crate::store::staged_queue::{EnqueueStagedRequest, QueueScope};
        use std::cell::{Cell, RefCell};
        use std::path::Path;

        struct SwitchRuntime {
            status: Cell<PanelStatus>,
            submitted: RefCell<Vec<String>>,
        }
        impl Runtime for SwitchRuntime {
            fn status(&self, _panel: &str) -> Result<PanelStatus> {
                Ok(self.status.get())
            }
            fn launch(&self, _: &str, _: &str, _: &Bot, _: &Path) -> Result<()> {
                Ok(())
            }
            fn stop(&self, _: &str) -> Result<()> {
                Ok(())
            }
            fn stop_project(&self, _: &str) -> Result<Vec<String>> {
                Ok(Vec::new())
            }
            fn submit(&self, _: &str, prompt: &str, _: PanelStatus) -> Result<SubmitResult> {
                self.submitted.borrow_mut().push(prompt.to_owned());
                Ok(SubmitResult {
                    accepted: true,
                    started: Some(true),
                    pending: false,
                })
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Agy", &["agy".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        for text in ["queued one", "queued two"] {
            store
                .enqueue_staged(EnqueueStagedRequest {
                    scope_type: QueueScope::Project,
                    scope_id: &project.id,
                    author: OWNER_AUTHOR,
                    target_bots: std::slice::from_ref(&bot.id),
                    content: &serde_json::json!({"text": text, "mentions": [&bot.id]}),
                })
                .unwrap();
        }

        let runtime = SwitchRuntime {
            status: Cell::new(PanelStatus::Working),
            submitted: RefCell::new(Vec::new()),
        };
        let mut pump = InboxPump::default();
        // While working, nothing is popped or delivered.
        assert!(pump.tick(&store, &runtime, 1_000, 1_800_000).unwrap());
        assert!(runtime.submitted.borrow().is_empty());
        assert_eq!(
            store
                .list_staged_messages(QueueScope::Project, &project.id)
                .unwrap()
                .len(),
            2
        );

        // Once idle, exactly 1 staged message is popped, committed, and knocked.
        runtime.status.set(PanelStatus::Idle);
        pump.tick(&store, &runtime, 2_000, 1_800_000).unwrap();
        assert_eq!(runtime.submitted.borrow().len(), 1);
        assert_eq!(store.read_project(&project.id, 0, None).unwrap().len(), 1);
        assert_eq!(
            store
                .list_staged_messages(QueueScope::Project, &project.id)
                .unwrap()
                .len(),
            1
        );

        // Pausing the remaining message prevents auto-flush even after ack.
        store.ack_inbox(&project.id, &bot.id, 1).unwrap();
        store
            .pause_staged_scope(QueueScope::Project, &project.id, Some(&bot.id))
            .unwrap();
        pump.tick(&store, &runtime, 3_000, 1_800_000).unwrap();
        assert_eq!(runtime.submitted.borrow().len(), 1);
        assert_eq!(
            store
                .list_staged_messages(QueueScope::Project, &project.id)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn late_idle_recovers_not_ready_attention() {
        use super::super::runtime::SubmitResult;
        use crate::core::{AppendRequest, Bot, OWNER_AUTHOR};
        use std::cell::{Cell, RefCell};
        use std::path::Path;
        struct LateReadyRuntime {
            status: Cell<PanelStatus>,
            submitted: RefCell<Vec<String>>,
        }
        impl Runtime for LateReadyRuntime {
            fn status(&self, _panel: &str) -> Result<PanelStatus> {
                Ok(self.status.get())
            }
            fn launch(&self, _: &str, _: &str, _: &Bot, _: &Path) -> Result<()> {
                Ok(())
            }
            fn stop(&self, _: &str) -> Result<()> {
                Ok(())
            }
            fn stop_project(&self, _: &str) -> Result<Vec<String>> {
                Ok(Vec::new())
            }
            fn submit(&self, _: &str, prompt: &str, _: PanelStatus) -> Result<SubmitResult> {
                self.submitted.borrow_mut().push(prompt.to_owned());
                Ok(SubmitResult {
                    accepted: true,
                    started: Some(true),
                    pending: false,
                })
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("SlowBot", &["traecli".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        store
            .append_project(
                &project.id,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &serde_json::json!({
                        "text": "check disk",
                        "mentions": [&bot.id]
                    })
                    .to_string(),
                    idempotency_key: "late-ready-1",
                    allow_runtime_author: false,
                },
            )
            .unwrap();

        let runtime = LateReadyRuntime {
            status: Cell::new(PanelStatus::Unknown),
            submitted: RefCell::new(Vec::new()),
        };
        let mut pump = InboxPump::default();
        // Exhaust cold-start readiness retries while panel stays Unknown.
        let mut now = 1_000u64;
        for _ in 0..=MAX_RETRIES {
            pump.tick(&store, &runtime, now, 1_800_000).unwrap();
            now += 20_000;
        }
        let mailbox = store
            .bot_mailboxes(Some(&project.id))
            .unwrap()
            .pop()
            .unwrap();
        assert!(mailbox.attention.ends_with(NOT_READY_SUFFIX));
        assert!(runtime.submitted.borrow().is_empty());

        // Once the slow Agent finally reports Idle, attention auto-clears and knocks immediately.
        runtime.status.set(PanelStatus::Idle);
        pump.tick(&store, &runtime, now, 1_800_000).unwrap();
        let mailbox = store
            .bot_mailboxes(Some(&project.id))
            .unwrap()
            .pop()
            .unwrap();
        assert!(mailbox.attention.is_empty());
        assert_eq!(runtime.submitted.borrow().len(), 1);
    }

    #[test]
    fn unreachable_hc_rolls_back_launch_and_knock_budgets() {
        use super::super::runtime::SubmitResult;
        use crate::core::{AppendRequest, Bot, OWNER_AUTHOR};
        use crate::hc::HcError;
        use std::cell::Cell;
        use std::path::Path;

        struct CrashRuntime {
            has_panel: Cell<bool>,
            unreachable: Cell<bool>,
        }
        impl Runtime for CrashRuntime {
            fn status(&self, _panel: &str) -> Result<PanelStatus> {
                Ok(if self.has_panel.get() {
                    PanelStatus::Idle
                } else {
                    PanelStatus::Missing
                })
            }
            fn launch(&self, _: &str, _: &str, _: &Bot, _: &Path) -> Result<()> {
                if self.unreachable.get() {
                    return Err(HcError::Connect(std::io::Error::from(
                        std::io::ErrorKind::ConnectionRefused,
                    ))
                    .into());
                }
                anyhow::bail!("unexpected remote refusal")
            }
            fn stop(&self, _: &str) -> Result<()> {
                Ok(())
            }
            fn stop_project(&self, _: &str) -> Result<Vec<String>> {
                Ok(Vec::new())
            }
            fn submit(&self, _: &str, _: &str, _: PanelStatus) -> Result<SubmitResult> {
                if self.unreachable.get() {
                    return Err(HcError::Connect(std::io::Error::from(
                        std::io::ErrorKind::NotFound,
                    ))
                    .into());
                }
                Err(HcError::Remote(serde_json::json!({"code": -32000})).into())
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Agy", &["agy".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        store
            .append_project(
                &project.id,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &serde_json::json!({"text": "ping", "mentions": [&bot.id]})
                        .to_string(),
                    idempotency_key: "hc-rollback-1",
                    allow_runtime_author: false,
                },
            )
            .unwrap();

        let runtime = CrashRuntime {
            has_panel: Cell::new(false),
            unreachable: Cell::new(true),
        };
        let mut pump = InboxPump::default();
        // Launch fails due to unreachable hc -> rolled back.
        let err = pump.tick(&store, &runtime, 1_000, 1_800_000).unwrap_err();
        assert!(crate::hc::is_hc_unreachable(&err));
        let m = store
            .bot_mailboxes(Some(&project.id))
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(m.launch_fails, 0);
        assert!(!m.active);
        assert!(m.attention.is_empty());

        // Submit fails due to unreachable hc -> rolled back.
        runtime.has_panel.set(true);
        let err = pump.tick(&store, &runtime, 2_000, 1_800_000).unwrap_err();
        assert!(crate::hc::is_hc_unreachable(&err));
        let m = store
            .bot_mailboxes(Some(&project.id))
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(m.knock_retries, 0);
        assert!(!m.in_flight);
        assert!(m.attention.is_empty());

        // Non-unreachable remote refusal still increments conservatively.
        runtime.unreachable.set(false);
        assert!(pump.tick(&store, &runtime, 3_000, 1_800_000).is_err());
        let m = store
            .bot_mailboxes(Some(&project.id))
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(m.knock_retries, 1);
        assert!(m.in_flight);
    }
}
