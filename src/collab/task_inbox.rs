//! Schedules isolated `(Task, Bot)` side-thread sessions: launch, guarded
//! doorbell knocks, per-side-thread idle release, and immediate teardown when
//! a Task closes (`delivered` / `canceled`).
use super::bot_home::ensure_bot_home;
use super::doorbell::task_doorbell;
use super::inbox::{bot_uses_quiet_template, InboxPump, MAX_LAUNCHES, MAX_RETRIES};
use super::runtime::{PanelStatus, Runtime};
use super::task_panel_name;
use crate::store::{task_knocks::TaskBotMailbox, Store};
use anyhow::{bail, Context, Result};
use std::collections::BTreeSet;

/// Default idle release timeout for Task side-thread terminals (10 minutes).
pub const DEFAULT_TASK_IDLE_MS: u64 = 600_000;

impl InboxPump {
    /// Pump all Task side-thread mailboxes: tear down closed Tasks immediately,
    /// idle-release quiet side-threads after `task_idle_ms`, and knock unread ones.
    pub(super) fn tick_tasks(
        &mut self,
        store: &Store,
        runtime: &impl Runtime,
        now_ms: u64,
        task_idle_ms: u64,
    ) -> Result<bool> {
        let mut ready_keys: BTreeSet<(String, String)> = BTreeSet::new();
        let mut live_expected: BTreeSet<String> = BTreeSet::new();
        let mut releasable = Vec::new();
        let mut first_error = None;
        for mut mailbox in store.task_bot_mailboxes(None)? {
            if mailbox.task_open && mailbox.bot_exists {
                live_expected.insert(task_panel_name(
                    store.root(),
                    &mailbox.task_id,
                    &mailbox.bot_id,
                )?);
            }
            let result = self.inspect_task(
                store,
                runtime,
                &mut mailbox,
                now_ms,
                &mut ready_keys,
                &mut releasable,
            );
            if let Err(error) = result {
                ready_keys.remove(&(mailbox.task_id.clone(), mailbox.bot_id.clone()));
                first_error.get_or_insert(error);
            }
        }
        self.task_idle_since
            .retain(|key, _| ready_keys.contains(key));
        for key in ready_keys {
            self.task_idle_since.entry(key).or_insert(now_ms);
        }
        for (task_id, bot_id, address) in releasable {
            let key = (task_id.clone(), bot_id.clone());
            if self
                .task_idle_since
                .get(&key)
                .is_some_and(|since| now_ms.saturating_sub(*since) >= task_idle_ms)
                && !store
                    .task_bot_mailboxes(Some(&task_id))?
                    .iter()
                    .any(|row| row.bot_id == bot_id && row.task_open && row.unread > 0)
            {
                runtime.stop(&address)?;
                self.knocked_sessions.remove(&address);
                self.task_idle_since.remove(&key);
                store.clear_task_bot_panel(&task_id, &bot_id)?;
            }
        }
        match runtime.live_task_bot_terminals() {
            Ok(live) => {
                for (name, address) in live {
                    if !live_expected.contains(&name) {
                        match runtime.stop(&address) {
                            Ok(()) => {
                                self.knocked_sessions.remove(&address);
                            }
                            Err(error) => {
                                first_error.get_or_insert(error);
                            }
                        }
                    }
                }
            }
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        Ok(store.task_bot_mailboxes(None)?.iter().any(|row| {
            row.active
                || (row.task_open && row.bot_exists && row.unread > 0 && row.attention.is_empty())
        }))
    }

    pub fn restart_task(
        &self,
        store: &Store,
        runtime: &impl Runtime,
        task: &str,
        bot: &str,
        confirm: bool,
    ) -> Result<String> {
        let task = store.resolve_task(task)?;
        let bot = store.resolve_bot(bot)?;
        let name = task_panel_name(store.root(), &task.id, &bot.id)?;
        if let Some((address, status)) = runtime.task_bot_terminal(&name, &task.id, &bot.id)? {
            if status == PanelStatus::Working && !confirm {
                bail!("Bot session is working; repeat with --confirm to replace it");
            }
            runtime.stop(&address)?;
        }
        store.clear_task_bot_panel(&task.id, &bot.id)?;
        store.reset_task_knock(&task.id, &bot.id)?;
        Ok(name)
    }

    fn inspect_task(
        &mut self,
        store: &Store,
        runtime: &impl Runtime,
        mailbox: &mut TaskBotMailbox,
        now_ms: u64,
        ready_keys: &mut BTreeSet<(String, String)>,
        releasable: &mut Vec<(String, String, String)>,
    ) -> Result<()> {
        let task_id = &mailbox.task_id;
        let bot_id = &mailbox.bot_id;
        let name = task_panel_name(store.root(), task_id, bot_id)?;
        let terminal = runtime.task_bot_terminal(&name, task_id, bot_id)?;
        if terminal.is_none() && mailbox.active {
            store.clear_task_bot_panel(task_id, bot_id)?;
            mailbox.active = false;
        }
        if !mailbox.task_open || !mailbox.bot_exists {
            if let Some((address, _)) = terminal {
                runtime.stop(&address)?;
                self.knocked_sessions.remove(&address);
            }
            self.task_idle_since
                .remove(&(task_id.clone(), bot_id.clone()));
            if mailbox.active {
                store.clear_task_bot_panel(task_id, bot_id)?;
            }
            if mailbox.unread > 0 && mailbox.bot_exists {
                let _ = store.ack_task_inbox(task_id, bot_id, mailbox.latest);
            }
            return Ok(());
        }

        let status = terminal
            .as_ref()
            .map_or(PanelStatus::Missing, |(_, status)| *status);
        let ready = mailbox.unread == 0
            && !mailbox.in_flight
            && matches!(status, PanelStatus::Idle | PanelStatus::Done);
        if ready {
            if let Some((address, _)) = terminal {
                ready_keys.insert((task_id.clone(), bot_id.clone()));
                releasable.push((task_id.clone(), bot_id.clone(), address));
            }
            return Ok(());
        }
        self.notify_task(store, runtime, mailbox, terminal.as_ref(), &name, now_ms)
    }

    fn notify_task(
        &mut self,
        store: &Store,
        runtime: &impl Runtime,
        old: &TaskBotMailbox,
        terminal: Option<&(String, PanelStatus)>,
        name: &str,
        now: u64,
    ) -> Result<()> {
        let status = terminal.map_or(PanelStatus::Missing, |(_, state)| *state);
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
            store.update_task_knock(old, &next)?;
            return Ok(());
        }
        if (terminal.is_none() && old.launch_fails >= MAX_LAUNCHES)
            || (terminal.is_some() && old.knock_retries >= MAX_RETRIES)
        {
            let why = runtime.exited(name)?;
            next.attention = format!(
                "Bot has {} unread Task #{} items and could not be woken",
                old.unread, old.task_number
            );
            if let Some(reason) = why {
                next.attention
                    .push_str(&format!(" (last process exit {reason})"));
            } else if status == PanelStatus::Unknown {
                next.attention
                    .push_str(" (Agent has not reported that it is ready)");
            }
            store.update_task_knock(old, &next)?;
            return Ok(());
        }

        match terminal {
            None => {
                next.launch_fails += 1;
                next.next_retry_ms = now + 700;
                next.active = true;
                if store.update_task_knock(old, &next)? {
                    let bot = store
                        .get_bot(&old.bot_id)?
                        .context("Bot no longer exists")?;
                    store.ensure_task_files_dir(&old.task_id)?;
                    store.ensure_project_files_dir(&old.project_id)?;
                    ensure_bot_home(store.root(), &bot, None)?;
                    runtime.launch_task(name, &old.task_id, &old.project_id, &bot, store.root())?;
                }
            }
            Some((address, status))
                if matches!(status, PanelStatus::Idle | PanelStatus::Done)
                    || (*status == PanelStatus::Unknown
                        && bot_uses_quiet_template(store, &old.bot_id)?) =>
            {
                next.in_flight = true;
                next.last_knock_seq = old.latest;
                next.knock_retries += 1;
                next.next_retry_ms = now + (1_000 << next.knock_retries);
                if store.update_task_knock(old, &next)? {
                    let first = !self.knocked_sessions.contains(address);
                    let items = store.task_inbox(&old.task_id, &old.bot_id, false)?;
                    let worktree_prompt = store.worker_policy().is_ok_and(|p| p.worktree_prompt);
                    let msg = task_doorbell(old, &items, first, worktree_prompt);
                    if runtime.submit(address, &msg, *status)?.pending {
                        let mut retry = next.clone();
                        retry.in_flight = false;
                        retry.knock_retries -= 1;
                        retry.next_retry_ms = now;
                        store.update_task_knock(&next, &retry)?;
                    } else {
                        self.knocked_sessions.insert(address.clone());
                    }
                }
            }
            Some(_) => {
                next.knock_retries += 1;
                next.next_retry_ms = now + (1_000 << next.knock_retries);
                store.update_task_knock(old, &next)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collab::panel_name;
    use crate::collab::runtime::SubmitResult;
    use crate::core::{AppendRequest, Bot, TaskStatus, OWNER_AUTHOR};
    use crate::store::task_mail::TaskInboxItem;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::path::Path;

    #[derive(Default)]
    struct FakeRuntime {
        panels: RefCell<BTreeMap<String, PanelStatus>>,
        launched_tasks: RefCell<Vec<(String, String, String)>>,
        stopped: RefCell<Vec<String>>,
        submitted: RefCell<Vec<(String, String)>>,
    }

    impl Runtime for FakeRuntime {
        fn status(&self, panel: &str) -> Result<PanelStatus> {
            Ok(*self
                .panels
                .borrow()
                .get(panel)
                .unwrap_or(&PanelStatus::Missing))
        }
        fn launch(&self, panel: &str, _: &str, _: &Bot, _: &Path) -> Result<()> {
            self.panels
                .borrow_mut()
                .insert(panel.to_owned(), PanelStatus::Idle);
            Ok(())
        }
        fn launch_task(
            &self,
            panel: &str,
            task_id: &str,
            project_id: &str,
            _: &Bot,
            _: &Path,
        ) -> Result<()> {
            self.panels
                .borrow_mut()
                .insert(panel.to_owned(), PanelStatus::Idle);
            self.launched_tasks.borrow_mut().push((
                panel.to_owned(),
                task_id.to_owned(),
                project_id.to_owned(),
            ));
            Ok(())
        }
        fn stop(&self, panel: &str) -> Result<()> {
            self.panels.borrow_mut().remove(panel);
            self.stopped.borrow_mut().push(panel.to_owned());
            Ok(())
        }
        fn stop_project(&self, _: &str) -> Result<Vec<String>> {
            Ok(Vec::new())
        }
        fn live_task_bot_terminals(&self) -> Result<Vec<(String, String)>> {
            Ok(self
                .panels
                .borrow()
                .keys()
                .filter(|name| name.starts_with("tr-t-"))
                .map(|name| (name.clone(), name.clone()))
                .collect())
        }
        fn submit(&self, panel: &str, msg: &str, _: PanelStatus) -> Result<SubmitResult> {
            self.submitted
                .borrow_mut()
                .push((panel.to_owned(), msg.to_owned()));
            Ok(SubmitResult {
                accepted: true,
                started: Some(true),
                pending: false,
            })
        }
    }

    #[test]
    fn task_doorbell_mentions_task_number_cli_commands_and_isolation() {
        let mailbox = TaskBotMailbox {
            task_id: "task-1".into(),
            task_number: 42,
            project_id: "proj-1".into(),
            bot_id: "bot-1".into(),
            panel: "tr-t-abc".into(),
            in_flight: false,
            last_knock_seq: 0,
            launch_fails: 0,
            knock_retries: 0,
            next_retry_ms: 0,
            attention: String::new(),
            unread: 1,
            latest: 1,
            active: true,
            task_open: true,
            bot_exists: true,
        };
        let item = TaskInboxItem {
            task_id: "task-1".into(),
            bot_id: "bot-1".into(),
            inbox_seq: 1,
            source_key: "task_note:task-1:2".into(),
            kind: "message".into(),
            ref_id: "task:task-1:2".into(),
            summary: "hello".into(),
            created: "2026-12-09T00:00:00Z".into(),
            acked_at: None,
        };
        let prompt = task_doorbell(&mailbox, std::slice::from_ref(&item), true, false);
        assert!(prompt.contains("Task #42 side-thread"));
        assert!(prompt.contains("task inbox --task task-1 --bot bot-1"));
        assert!(prompt.contains("task read --task task-1"));
        assert!(prompt.contains("task note --task task-1"));
        assert!(prompt.contains("task inbox ack --task task-1 --bot bot-1 --up-to INBOX_SEQ"));
        assert!(prompt.contains("Never mix in unrelated Tasks"));
        assert!(prompt.contains("\"$TEAROOM_CLI\" worker policy show"));
        assert!(prompt.contains("Leave this Task in To do only when the owner explicitly asks"));
        assert!(!prompt.contains("Worktree preference is enabled"));

        let guided = task_doorbell(&mailbox, &[item], false, true);
        assert!(guided.contains("Worktree preference is enabled"));
        assert!(guided.contains("task update --task task-1 --workspace <worktree-path>"));
    }

    #[test]
    fn task_side_thread_idle_releases_before_direct_chat_and_tears_down_on_task_close() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("lead", &["echo".into()]).unwrap();
        let direct = store.bot_direct_project(&bot.id).unwrap().unwrap();
        let project = store.create_project("Board", &[]).unwrap();
        let t1 = store.create_task(&project.id, "First", "", &[]).unwrap();
        let t2 = store.create_task(&project.id, "Second", "", &[]).unwrap();

        // Wake Direct Chat, Task #1, and Task #2.
        store
            .append_project(
                &direct,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &serde_json::json!({"text": "hi direct", "mentions": [&bot.id]})
                        .to_string(),
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        for task_id in [&t1.id, &t2.id] {
            store
                .append_task_comment(
                    task_id,
                    AppendRequest {
                        author: OWNER_AUTHOR,
                        content: &serde_json::json!({"text": "start"}).to_string(),
                        idempotency_key: "",
                        allow_runtime_author: false,
                    },
                    std::slice::from_ref(&bot.id),
                )
                .unwrap();
        }

        let rt = FakeRuntime::default();
        let mut pump = InboxPump::default();
        // Tick 1 launches all three panels.
        pump.tick_with_task_idle(&store, &rt, 1_000, 1_800_000, 600_000)
            .unwrap();
        let direct_panel = panel_name(store.root(), &direct, &bot.id).unwrap();
        let t1_panel = task_panel_name(store.root(), &t1.id, &bot.id).unwrap();
        let t2_panel = task_panel_name(store.root(), &t2.id, &bot.id).unwrap();
        assert_ne!(direct_panel, t1_panel);
        assert_ne!(t1_panel, t2_panel);
        assert_eq!(rt.status(&direct_panel).unwrap(), PanelStatus::Idle);
        assert_eq!(rt.status(&t1_panel).unwrap(), PanelStatus::Idle);
        assert_eq!(rt.status(&t2_panel).unwrap(), PanelStatus::Idle);

        // Tick 2 knocks all three, then Bot acks all three.
        pump.tick_with_task_idle(&store, &rt, 2_000, 1_800_000, 600_000)
            .unwrap();
        assert_eq!(rt.submitted.borrow().len(), 3);
        store.ack_inbox(&direct, &bot.id, 1).unwrap();
        store.ack_task_inbox(&t1.id, &bot.id, 1).unwrap();
        store.ack_task_inbox(&t2.id, &bot.id, 1).unwrap();

        // Start idle clocks at t = 10_000.
        pump.tick_with_task_idle(&store, &rt, 10_000, 1_800_000, 600_000)
            .unwrap();

        // Close Task #1 immediately at t = 11_000 -> Task #1 panel stops while Task #2 & Direct Chat stay live!
        store
            .transition_task(&t1.id, TaskStatus::Delivered, "Done", OWNER_AUTHOR, "")
            .unwrap();
        pump.tick_with_task_idle(&store, &rt, 11_000, 1_800_000, 600_000)
            .unwrap();
        assert_eq!(rt.status(&t1_panel).unwrap(), PanelStatus::Missing);
        assert_eq!(rt.status(&t2_panel).unwrap(), PanelStatus::Idle);
        assert_eq!(rt.status(&direct_panel).unwrap(), PanelStatus::Idle);

        // At t = 610_000 (600s idle): Task #2 idle-releases, Direct Chat (1800s) stays live!
        pump.tick_with_task_idle(&store, &rt, 610_000, 1_800_000, 600_000)
            .unwrap();
        assert_eq!(rt.status(&t2_panel).unwrap(), PanelStatus::Missing);
        assert_eq!(rt.status(&direct_panel).unwrap(), PanelStatus::Idle);
    }

    #[test]
    fn deleting_task_or_bot_stops_orphan_task_side_thread_terminals() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let b1 = store.create_bot("lead", &["echo".into()]).unwrap();
        let b2 = store.create_bot("helper", &["echo".into()]).unwrap();
        let project = store.create_project("Board", &[]).unwrap();
        let t1 = store.create_task(&project.id, "First", "", &[]).unwrap();
        let t2 = store.create_task(&project.id, "Second", "", &[]).unwrap();

        for (task_id, bot_id) in [(&t1.id, &b1.id), (&t2.id, &b1.id), (&t2.id, &b2.id)] {
            store
                .append_task_comment(
                    task_id,
                    AppendRequest {
                        author: OWNER_AUTHOR,
                        content: &serde_json::json!({"text": "start"}).to_string(),
                        idempotency_key: "",
                        allow_runtime_author: false,
                    },
                    std::slice::from_ref(bot_id),
                )
                .unwrap();
        }

        let rt = FakeRuntime::default();
        let mut pump = InboxPump::default();
        pump.tick_with_task_idle(&store, &rt, 1_000, 1_800_000, 600_000)
            .unwrap();
        let t1_b1 = task_panel_name(store.root(), &t1.id, &b1.id).unwrap();
        let t2_b1 = task_panel_name(store.root(), &t2.id, &b1.id).unwrap();
        let t2_b2 = task_panel_name(store.root(), &t2.id, &b2.id).unwrap();
        assert_eq!(rt.status(&t1_b1).unwrap(), PanelStatus::Idle);
        assert_eq!(rt.status(&t2_b1).unwrap(), PanelStatus::Idle);
        assert_eq!(rt.status(&t2_b2).unwrap(), PanelStatus::Idle);

        // Deleting an open Task cascades its DB rows; next tick stops its orphan terminal.
        store.delete_task(&t1.id).unwrap();
        pump.tick_with_task_idle(&store, &rt, 2_000, 1_800_000, 600_000)
            .unwrap();
        assert_eq!(rt.status(&t1_b1).unwrap(), PanelStatus::Missing);
        assert_eq!(rt.status(&t2_b1).unwrap(), PanelStatus::Idle);
        assert_eq!(rt.status(&t2_b2).unwrap(), PanelStatus::Idle);

        // Deleting a Bot cascades its DB rows; next tick stops its orphan terminal.
        store.delete_bot(&b2.id, true).unwrap();
        pump.tick_with_task_idle(&store, &rt, 3_000, 1_800_000, 600_000)
            .unwrap();
        assert_eq!(rt.status(&t2_b2).unwrap(), PanelStatus::Missing);
        assert_eq!(rt.status(&t2_b1).unwrap(), PanelStatus::Idle);
    }
}
