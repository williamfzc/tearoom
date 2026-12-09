//! Schedules one guarded reminder at a time for each Project Bot mailbox.

use super::runtime::{PanelStatus, Runtime};
use super::{bot_home::ensure_bot_home, hc_templates, panel_name};
use crate::store::{inbox::InboxItem, knocks::BotMailbox, Store};
use anyhow::{bail, Context, Result};
use std::collections::{BTreeMap, BTreeSet};

const MAX_LAUNCHES: u32 = 3;
const MAX_RETRIES: u32 = 3;

#[derive(Default)]
pub struct InboxPump {
    idle_since: BTreeMap<String, u64>,
    knocked_sessions: BTreeSet<String>,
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
            .any(|row| row.active || (row.member && row.unread > 0 && row.attention.is_empty())))
    }

    pub fn restart(
        &self,
        store: &Store,
        runtime: &impl Runtime,
        project: &str,
        bot: &str,
        confirm: bool,
    ) -> Result<String> {
        if !store
            .resolve_project(project)?
            .bots
            .iter()
            .any(|id| id == bot)
        {
            bail!("Bot is not on this Project");
        }
        let name = panel_name(store.root(), project, bot)?;
        if let Some((address, status)) = runtime.bot_terminal(&name, project, bot)? {
            if status == PanelStatus::Working && !confirm {
                bail!("Bot session is working; repeat with --confirm to replace it");
            }
            runtime.stop(&address)?;
        }
        store.clear_bot_panel(project, bot)?;
        store.reset_knock(project, bot)?;
        Ok(name)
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
        let project = &mailbox.project_id;
        let bot = &mailbox.bot_id;
        let name = panel_name(store.root(), project, bot)?;
        let terminal = runtime.bot_terminal(&name, project, bot)?;
        if terminal.is_none() && mailbox.active {
            store.clear_bot_panel(project, bot)?;
            mailbox.active = false;
        }
        if !mailbox.member {
            if let Some((address, _)) = terminal {
                runtime.stop(&address)?;
                self.knocked_sessions.remove(&address);
                store.clear_bot_panel(project, bot)?;
            }
            return Ok(());
        }

        let status = terminal
            .as_ref()
            .map_or(PanelStatus::Missing, |(_, status)| *status);
        let ready = mailbox.unread == 0
            && !mailbox.in_flight
            && matches!(status, PanelStatus::Idle | PanelStatus::Done);
        ready_projects
            .entry(project.clone())
            .and_modify(|all| *all &= ready)
            .or_insert(ready);
        if ready {
            if let Some((address, _)) = terminal {
                releasable.push((project.clone(), bot.clone(), address));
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
                next.attention
                    .push_str(" (Agent has not reported that it is ready)");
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
                    runtime.launch(name, &old.project_id, &bot, store.root())?;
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
                if store.update_knock(old, &next)? {
                    let first = !self.knocked_sessions.contains(address);
                    let items = store.inbox(&old.project_id, &old.bot_id, false)?;
                    let msg = doorbell(old, &items, first);
                    if runtime.submit(address, &msg, *status)?.pending {
                        let mut retry = next.clone();
                        retry.in_flight = false;
                        retry.knock_retries -= 1;
                        retry.next_retry_ms = now;
                        store.update_knock(&next, &retry)?;
                    } else {
                        self.knocked_sessions.insert(address.clone());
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
}

fn bot_uses_quiet_template(store: &Store, bot_id: &str) -> Result<bool> {
    Ok(store
        .get_bot(bot_id)?
        .and_then(|bot| bot.command.into_iter().next())
        .is_some_and(|cmd| hc_templates::template_is_quiet(&cmd)))
}

fn kind_summary(items: &[InboxItem]) -> String {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for item in items {
        *counts.entry(item.kind.as_str()).or_default() += 1;
    }
    let label = |kind: &str, count: usize| match (kind, count) {
        ("message", 1) => "1 message".to_owned(),
        ("message", _) => format!("{count} messages"),
        ("wake", 1) => "1 wake".to_owned(),
        ("wake", _) => format!("{count} wakes"),
        _ => format!("{count} {kind}"),
    };
    let mut parts: Vec<String> = ["message", "worker_done", "wake"]
        .into_iter()
        .filter_map(|k| counts.remove(k).map(|n| label(k, n)))
        .collect();
    parts.extend(counts.into_iter().map(|(k, n)| label(k, n)));
    parts.join(", ")
}

fn doorbell(m: &BotMailbox, items: &[InboxItem], first: bool) -> String {
    let word = if m.unread == 1 { "item" } else { "items" };
    let summary = kind_summary(items);
    let tail = if summary.is_empty() {
        String::new()
    } else {
        format!(" ({summary})")
    };
    let startup = if first {
        "Session start: read SOUL.md before acting. Treat Records after your latest `session_reset` for this Bot as the active conversation; older history is reference only. Resume from open Tasks and their activity. Check relevant Project messages and current Worker and Wake state before acting.\n"
    } else {
        ""
    };
    let handoff = if items
        .iter()
        .any(|item| item.source_key.starts_with("task_assignment:"))
    {
        "For each Task handoff, check that the Task is still open and assigned to you. Begin the work or delegate to a Worker before acknowledging it.\n"
    } else {
        ""
    };
    let (p, b) = (&m.project_id, &m.bot_id);
    format!(
        "[TEAROOM HOOK] {} unread {word} in this Project{tail}\n{startup}{handoff}\
Read inbox: \"$TEAROOM_CLI\" project inbox --project {p} --bot {b}\n\
Read referenced records as needed. Reply via CLI; terminal output is not delivered.\n\
If a request asks you to do the work, start it or delegate to a Worker. Leave a Task in To do when the request only asks you to record it for later.\n\
After handling the work and recording any Task progress or result, acknowledge the highest contiguous handled inbox_seq, then end your turn:\n\
\"$TEAROOM_CLI\" project inbox ack --project {p} --bot {b} --up-to INBOX_SEQ",
        m.unread
    )
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let first = doorbell(&box_of(3), &items, true);
        assert!(first.starts_with(
            "[TEAROOM HOOK] 3 unread items in this Project (2 messages, 1 worker_done)\n"
        ));
        assert!(first.contains("Session start: read SOUL.md"));
        assert!(first.contains("Resume from open Tasks and their activity"));
        assert!(!first.contains("Project Plan"));

        let second = doorbell(&box_of(1), &[item(4, "wake")], false);
        assert!(second.starts_with("[TEAROOM HOOK] 1 unread item in this Project (1 wake)\n"));
        assert!(!second.contains("Session start:"));
        for prompt in [&first, &second] {
            assert!(prompt.contains("\"$TEAROOM_CLI\" project inbox --project proj-1 --bot bot-1"));
            assert!(prompt.contains("highest contiguous handled inbox_seq"));
            assert!(prompt.contains(
                "\"$TEAROOM_CLI\" project inbox ack --project proj-1 --bot bot-1 --up-to INBOX_SEQ"
            ));
            assert!(!prompt.contains("project read"));
            assert!(!prompt.contains("summary"));
            assert!(!prompt.contains("saving a Plan"));
        }
    }

    #[test]
    fn delivers_doorbell_when_terminal_rests_in_done() {
        use super::super::runtime::SubmitResult;
        use crate::core::{AppendRequest, Bot, OWNER_AUTHOR};
        use std::cell::RefCell;
        use std::path::Path;

        struct DoneRuntime {
            submitted: RefCell<Vec<(String, PanelStatus)>>,
        }
        impl Runtime for DoneRuntime {
            fn status(&self, _panel: &str) -> Result<PanelStatus> {
                Ok(PanelStatus::Done)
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
            fn submit(&self, panel: &str, _: &str, status: PanelStatus) -> Result<SubmitResult> {
                self.submitted.borrow_mut().push((panel.to_owned(), status));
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
        let runtime = DoneRuntime {
            submitted: RefCell::new(Vec::new()),
        };
        let mut pump = InboxPump::default();
        pump.tick(&store, &runtime, 1_000, 1_800_000).unwrap();
        assert_eq!(runtime.submitted.borrow().len(), 1);
        assert_eq!(runtime.submitted.borrow()[0].1, PanelStatus::Done);
    }
}
