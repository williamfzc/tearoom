//! Schedules one guarded reminder at a time for each Project Bot mailbox.

use super::runtime::{PanelStatus, Runtime};
use super::{bot_home::ensure_bot_home, panel_name};
use crate::store::{knocks::BotMailbox, Store};
use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;

const MAX_LAUNCHES: u32 = 3;
const MAX_RETRIES: u32 = 3;

#[derive(Default)]
pub struct InboxPump {
    idle_since: BTreeMap<String, u64>,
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
        _: bool,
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
            if status == PanelStatus::Working {
                bail!("Bot session is working");
            }
            runtime.stop(&address)?;
        }
        store.clear_bot_panel(project, bot)?;
        store.reset_knock(project, bot)?;
        Ok(name)
    }

    fn inspect(
        &self,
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
        &self,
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
            let why = if terminal.is_none() {
                runtime.exited(name)?
            } else {
                None
            };
            next.attention = format!(
                "Bot has {} unread Project items and could not be woken",
                old.unread
            );
            if let Some(reason) = why {
                next.attention
                    .push_str(&format!(" (last process exit {reason})"));
            } else if status == PanelStatus::Done {
                next.attention
                    .push_str(" (terminal reports done; guarded input requires idle)");
            } else if status == PanelStatus::Unknown {
                next.attention
                    .push_str(" (terminal readiness is unknown; inspect its screen)");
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
                    ensure_bot_home(store.root(), &bot, None)?;
                    runtime.launch(name, &old.project_id, &bot, store.root())?;
                }
            }
            Some((address, PanelStatus::Idle)) => {
                next.in_flight = true;
                next.last_knock_seq = old.latest;
                next.knock_retries += 1;
                next.next_retry_ms = now + (1_000 << next.knock_retries);
                if store.update_knock(old, &next)? {
                    let result =
                        runtime.submit(address, &doorbell(old.unread), PanelStatus::Idle)?;
                    if result.pending {
                        let mut retry = next.clone();
                        retry.in_flight = false;
                        retry.knock_retries -= 1;
                        retry.next_retry_ms = now;
                        store.update_knock(&next, &retry)?;
                    }
                }
            }
            Some(_) => {
                // The pinned hc only supports an atomic idle guard. A Bot
                // staying in done or unreported state needs operator attention.
                next.knock_retries += 1;
                next.next_retry_ms = now + (1_000 << next.knock_retries);
                store.update_knock(old, &next)?;
            }
        }
        Ok(())
    }
}

fn doorbell(unread: u64) -> String {
    format!(
        "[TEAROOM HOOK] {unread} unread items in this Project\n\
Use \"$TEAROOM_CLI\" for all Tearoom commands so your shell uses this workspace's CLI.\n\
First action: \"$TEAROOM_CLI\" project inbox --project \"$TEAROOM_PROJECT\"\n\
Read source Records before acting on an inbox summary.\n\
After handling (or saving your Plan): \"$TEAROOM_CLI\" project inbox ack --project \"$TEAROOM_PROJECT\" --up-to <last inbox_seq returned by that read>\n\
(Nobody reads this terminal; act via CLI and end your turn.)"
    )
}
