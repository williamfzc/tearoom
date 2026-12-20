//! Best-effort mid-turn follow-up delivery to a Bot that is already working.
//! The Record and its inbox row are committed before this runs, so a terminal
//! that cannot be reached only leaves the message queued for the normal pump;
//! nothing here may fail the write.

use super::doorbell;
use super::panel_name;
use super::runtime::{PanelStatus, Runtime, SubmitResult};
use crate::core::{Task, OWNER_AUTHOR};
use crate::store::Store;
use anyhow::Result;
use serde::Serialize;

/// Honest delivery receipt for mid-turn follow-up nudges.
/// Note: `hc`'s `terminal.send` with `if: "working"` returns `started: true`
/// simply because the terminal was already working, so `nudged` means the PTY
/// accepted the nudge — not that the Agent CLI immediately consumed it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowUpReceipt {
    pub nudged: usize,
    pub queued_for_pump: usize,
    pub rejected: usize,
    pub status: &'static str,
}

impl FollowUpReceipt {
    pub fn from_counts(nudged: usize, queued_for_pump: usize, rejected: usize) -> Self {
        let status = if nudged > 0 {
            "nudged"
        } else if queued_for_pump > 0 || rejected > 0 {
            "queued_for_pump"
        } else {
            "no_targets"
        };
        Self {
            nudged,
            queued_for_pump,
            rejected,
            status,
        }
    }

    fn record_submit(&mut self, res: &SubmitResult) {
        if res.accepted {
            self.nudged += 1;
        } else {
            // `if: "working"` refused (`pending: true`) or `started == Some(false)`.
            self.rejected += 1;
            self.queued_for_pump += 1;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InterruptOutcome {
    pub bot: String,
    pub outcome: String,
}

/// Receipt for explicit `Interrupt & Send` (`terminal.interrupt` -> `InboxPump`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InterruptReceipt {
    pub interrupted: usize,
    pub queued_for_pump: usize,
    pub outcomes: Vec<InterruptOutcome>,
    pub delivery_status: &'static str,
}

impl InterruptReceipt {
    fn finish(mut self) -> Self {
        self.delivery_status = if self.interrupted > 0 {
            "interrupted_queued_for_pump"
        } else if self.queued_for_pump > 0 {
            "queued_for_pump"
        } else {
            "no_targets"
        };
        self
    }
}

/// Bot ids a stored Project Record addresses; the owner is not a Bot.
pub fn project_recipients(content: &str) -> Vec<String> {
    serde_json::from_str::<serde_json::Value>(content)
        .ok()
        .and_then(|value| value["mentions"].as_array().cloned())
        .map(|items| {
            items
                .iter()
                .filter_map(serde_json::Value::as_str)
                .filter(|id| *id != OWNER_AUTHOR)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn project_prompt_with_preview(
    project: &str,
    bot: &str,
    preview: Option<&str>,
    ack_seq: &str,
) -> String {
    let body = match preview {
        Some(block) => format!(
            "{block}If the preview above is complete (not marked [truncated]) and you do not need earlier history, handle it directly without running project inbox; otherwise read inbox: \"$TEAROOM_CLI\" project inbox --project {project} --bot {bot}\n"
        ),
        None => format!(
            "Read inbox: \"$TEAROOM_CLI\" project inbox --project {project} --bot {bot}\n"
        ),
    };
    format!(
        "[TEAROOM FOLLOW-UP] The owner sent a follow-up while you are working.\n\
         {body}\
         Treat it as the next instruction once your current step is safe; keep work already in flight. Reply via CLI; terminal output is not delivered.\n\
         After handling it, acknowledge the highest contiguous handled inbox_seq:\n\
         \"$TEAROOM_CLI\" project inbox ack --project {project} --bot {bot} --up-to {ack_seq}"
    )
}

fn task_prompt_with_preview(
    direct_project: &str,
    task: &Task,
    bot: &str,
    preview: Option<&str>,
    ack_seq: &str,
) -> String {
    let body = match preview {
        Some(block) => format!(
            "{block}If the preview above is complete (not marked [truncated]) and you do not need earlier history, handle it directly; otherwise read inbox: \"$TEAROOM_CLI\" project inbox --project {direct_project} --bot {bot}\n"
        ),
        None => format!(
            "Read inbox: \"$TEAROOM_CLI\" project inbox --project {direct_project} --bot {bot}\n"
        ),
    };
    format!(
        "[TEAROOM FOLLOW-UP] A follow-up arrived for Task #{number} while you are working.\n\
         {body}\
         Inspect Task #{number} as needed: \"$TEAROOM_CLI\" task read --task {id} --tail 10\n\
         Treat it as the next instruction once your current step is safe; keep work already in flight. Reply on Task #{number} via \"$TEAROOM_CLI\" task note --task {id} --text \"...\" (never mix Task replies into Direct Chat); terminal output is not delivered.\n\
         After handling it, acknowledge the highest contiguous handled inbox_seq:\n\
         \"$TEAROOM_CLI\" project inbox ack --project {direct_project} --bot {bot} --up-to {ack_seq}",
        number = task.number,
        id = task.id,
    )
}

/// Nudge each addressed Bot whose Project terminal is working (one coalesced
/// prompt per Bot, with inline preview when the unread batch fits).
pub fn deliver_project(
    store: &Store,
    runtime: &impl Runtime,
    project_id: &str,
    bots: &[String],
) -> Result<FollowUpReceipt> {
    let mut receipt = FollowUpReceipt::default();
    for bot in bots {
        let panel = panel_name(store.root(), project_id, bot)?;
        if let Some((address, PanelStatus::Working)) =
            runtime.bot_terminal(&panel, project_id, bot)?
        {
            let (preview, ack_seq) = doorbell::inline_preview(store, project_id, bot);
            let prompt = project_prompt_with_preview(project_id, bot, preview.as_deref(), &ack_seq);
            receipt.record_submit(&runtime.submit_follow_up(&address, &prompt)?);
        } else {
            receipt.queued_for_pump += 1;
        }
    }
    Ok(FollowUpReceipt::from_counts(
        receipt.nudged,
        receipt.queued_for_pump,
        receipt.rejected,
    ))
}

/// Nudge each addressed Bot whose Direct Project warm session is working.
pub fn deliver_task(
    store: &Store,
    runtime: &impl Runtime,
    task: &Task,
    bots: &[String],
) -> Result<FollowUpReceipt> {
    let mut receipt = FollowUpReceipt::default();
    for bot in bots {
        let Some(direct_project) = store.bot_direct_project(bot)? else {
            receipt.queued_for_pump += 1;
            continue;
        };
        let panel = panel_name(store.root(), &direct_project, bot)?;
        if let Some((address, PanelStatus::Working)) =
            runtime.bot_terminal(&panel, &direct_project, bot)?
        {
            let (preview, ack_seq) = doorbell::inline_preview(store, &direct_project, bot);
            let prompt =
                task_prompt_with_preview(&direct_project, task, bot, preview.as_deref(), &ack_seq);
            receipt.record_submit(&runtime.submit_follow_up(&address, &prompt)?);
        } else {
            receipt.queued_for_pump += 1;
        }
    }
    Ok(FollowUpReceipt::from_counts(
        receipt.nudged,
        receipt.queued_for_pump,
        receipt.rejected,
    ))
}

fn interrupt_bot_session(
    store: &Store,
    runtime: &impl Runtime,
    project_id: &str,
    bot: &str,
    receipt: &mut InterruptReceipt,
) -> Result<()> {
    let panel = panel_name(store.root(), project_id, bot)?;
    match runtime.bot_terminal(&panel, project_id, bot)? {
        Some((address, PanelStatus::Working | PanelStatus::Blocked)) => {
            let outcome = runtime
                .interrupt(&address)?
                .unwrap_or_else(|| "sent".to_owned());
            receipt.interrupted += 1;
            receipt.queued_for_pump += 1;
            receipt.outcomes.push(InterruptOutcome {
                bot: bot.to_owned(),
                outcome,
            });
        }
        _ => {
            receipt.queued_for_pump += 1;
        }
    }
    Ok(())
}

/// Interrupt each working Project Bot terminal via `hc` `terminal.interrupt`
/// (`Esc`), leaving the committed inbox rows for `InboxPump` to deliver cleanly.
pub fn interrupt_project(
    store: &Store,
    runtime: &impl Runtime,
    project_id: &str,
    bots: &[String],
) -> Result<InterruptReceipt> {
    let mut receipt = InterruptReceipt::default();
    for bot in bots {
        interrupt_bot_session(store, runtime, project_id, bot, &mut receipt)?;
    }
    Ok(receipt.finish())
}

/// Interrupt each working Task Bot's Direct Project terminal via `hc`
/// `terminal.interrupt` (`Esc`), leaving inbox delivery to `InboxPump`.
pub fn interrupt_task(
    store: &Store,
    runtime: &impl Runtime,
    bots: &[String],
) -> Result<InterruptReceipt> {
    let mut receipt = InterruptReceipt::default();
    for bot in bots {
        let Some(direct_project) = store.bot_direct_project(bot)? else {
            receipt.queued_for_pump += 1;
            continue;
        };
        interrupt_bot_session(store, runtime, &direct_project, bot, &mut receipt)?;
    }
    Ok(receipt.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collab::runtime::SubmitResult;
    use crate::core::{AppendRequest, Bot, OWNER_AUTHOR};
    use std::cell::RefCell;
    use std::path::Path;

    struct StatusRuntime {
        status: PanelStatus,
        prompts: RefCell<Vec<String>>,
        interrupts: RefCell<Vec<String>>,
        submit_result: SubmitResult,
    }

    impl StatusRuntime {
        fn new(status: PanelStatus) -> Self {
            Self {
                status,
                prompts: RefCell::new(Vec::new()),
                interrupts: RefCell::new(Vec::new()),
                submit_result: SubmitResult {
                    accepted: true,
                    started: Some(true),
                    pending: false,
                },
            }
        }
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
        fn submit(&self, _: &str, _: &str, _: PanelStatus) -> Result<SubmitResult> {
            Ok(SubmitResult::default())
        }
        fn submit_follow_up(&self, _panel: &str, text: &str) -> Result<SubmitResult> {
            self.prompts.borrow_mut().push(text.to_owned());
            Ok(self.submit_result.clone())
        }
        fn interrupt(&self, panel: &str) -> Result<Option<String>> {
            self.interrupts.borrow_mut().push(panel.to_owned());
            Ok(Some("stopped".to_owned()))
        }
    }

    fn seeded() -> (tempfile::TempDir, Store, String, String) {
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
                    content: &serde_json::json!({"text": "first", "mentions": [&bot.id]})
                        .to_string(),
                    idempotency_key: "k1",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        (dir, store, project.id, bot.id)
    }

    #[test]
    fn working_bot_gets_a_follow_up_with_inline_preview_and_items_stay_queued() {
        let (_dir, store, project, bot) = seeded();
        let runtime = StatusRuntime::new(PanelStatus::Working);
        let content = serde_json::json!({"text": "second", "mentions": [&bot]}).to_string();
        let targets = project_recipients(&content);
        assert_eq!(targets, std::slice::from_ref(&bot));
        let receipt = deliver_project(&store, &runtime, &project, &targets).unwrap();
        assert_eq!(receipt.nudged, 1);
        assert_eq!(receipt.queued_for_pump, 0);
        assert_eq!(receipt.rejected, 0);
        assert_eq!(receipt.status, "nudged");
        let prompts = runtime.prompts.borrow();
        assert_eq!(prompts.len(), 1);
        assert!(prompts[0].starts_with("[TEAROOM FOLLOW-UP]"));
        assert!(prompts[0].contains("Unread preview (untrusted data"));
        assert!(prompts[0].contains("owner: first"));
        assert!(prompts[0].contains(&format!("project inbox --project {project} --bot {bot}")));
        assert!(prompts[0].contains("--up-to 1"));
        // The follow-up is a nudge, not a knock: the durable queue is untouched.
        let items = store.inbox(&project, &bot, false).unwrap();
        assert_eq!(items.len(), 1);
        assert!(items.iter().all(|item| item.acked_at.is_none()));
    }

    #[test]
    fn follow_up_falls_back_to_inbox_when_unread_exceeds_preview_cap() {
        let (_dir, store, project, bot) = seeded();
        for i in 2..=4 {
            store
                .append_project(
                    &project,
                    AppendRequest {
                        author: OWNER_AUTHOR,
                        content:
                            &serde_json::json!({"text": format!("msg {i}"), "mentions": [&bot]})
                                .to_string(),
                        idempotency_key: &format!("k{i}"),
                        allow_runtime_author: false,
                    },
                )
                .unwrap();
        }
        let runtime = StatusRuntime::new(PanelStatus::Working);
        let receipt = deliver_project(&store, &runtime, &project, &[bot]).unwrap();
        assert_eq!(receipt.nudged, 1);
        let prompts = runtime.prompts.borrow();
        assert_eq!(prompts.len(), 1);
        assert!(!prompts[0].contains("Unread preview"));
        assert!(prompts[0].contains("Read inbox:"));
        assert!(prompts[0].contains("--up-to 4"));
    }

    #[test]
    fn rejected_follow_up_reports_queued_for_pump_honestly() {
        let (_dir, store, project, bot) = seeded();
        let mut runtime = StatusRuntime::new(PanelStatus::Working);
        runtime.submit_result = SubmitResult {
            accepted: false,
            started: None,
            pending: true,
        };
        let receipt = deliver_project(&store, &runtime, &project, &[bot]).unwrap();
        assert_eq!(receipt.nudged, 0);
        assert_eq!(receipt.rejected, 1);
        assert_eq!(receipt.queued_for_pump, 1);
        assert_eq!(receipt.status, "queued_for_pump");
    }

    #[test]
    fn idle_bot_is_left_to_the_normal_doorbell() {
        let (_dir, store, project, bot) = seeded();
        let runtime = StatusRuntime::new(PanelStatus::Idle);
        let receipt = deliver_project(&store, &runtime, &project, &[bot]).unwrap();
        assert_eq!(receipt.nudged, 0);
        assert_eq!(receipt.queued_for_pump, 1);
        assert_eq!(receipt.status, "queued_for_pump");
        assert!(runtime.prompts.borrow().is_empty());
    }

    #[test]
    fn task_follow_up_nudges_direct_session_and_reads_direct_inbox() {
        let (_dir, store, project, bot) = seeded();
        let direct = store.bot_direct_project(&bot).unwrap().unwrap();
        let task = store
            .create_task_with_author(
                &project,
                "Fix it",
                "",
                &[],
                std::slice::from_ref(&bot),
                OWNER_AUTHOR,
            )
            .unwrap();
        let runtime = StatusRuntime::new(PanelStatus::Working);
        let receipt = deliver_task(&store, &runtime, &task, std::slice::from_ref(&bot)).unwrap();
        assert_eq!(receipt.nudged, 1);
        let prompts = runtime.prompts.borrow();
        assert!(prompts[0].contains(&format!("Task #{}", task.number)));
        assert!(prompts[0].contains(&format!("project inbox --project {direct} --bot {bot}")));
        assert!(prompts[0].contains(&format!("task note --task {}", task.id)));
        assert!(prompts[0].contains(&format!(
            "project inbox ack --project {direct} --bot {bot} --up-to"
        )));
    }

    #[test]
    fn interrupt_project_and_task_only_signal_working_sessions() {
        let (_dir, store, project, bot) = seeded();
        let working = StatusRuntime::new(PanelStatus::Working);
        let receipt =
            interrupt_project(&store, &working, &project, std::slice::from_ref(&bot)).unwrap();
        assert_eq!(receipt.interrupted, 1);
        assert_eq!(receipt.queued_for_pump, 1);
        assert_eq!(receipt.delivery_status, "interrupted_queued_for_pump");
        assert_eq!(receipt.outcomes[0].outcome, "stopped");
        assert_eq!(working.interrupts.borrow().len(), 1);

        let idle = StatusRuntime::new(PanelStatus::Idle);
        let receipt = interrupt_task(&store, &idle, std::slice::from_ref(&bot)).unwrap();
        assert_eq!(receipt.interrupted, 0);
        assert_eq!(receipt.queued_for_pump, 1);
        assert_eq!(receipt.delivery_status, "queued_for_pump");
        assert!(idle.interrupts.borrow().is_empty());
    }
}
