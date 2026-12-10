//! Best-effort mid-turn follow-up delivery to a Bot that is already working.
//! The Record and its inbox row are committed before this runs, so a terminal
//! that cannot be reached only leaves the message queued for the normal pump;
//! nothing here may fail the write.

use super::panel_name;
use super::runtime::{PanelStatus, Runtime};
use crate::core::{Task, OWNER_AUTHOR};
use crate::store::Store;
use anyhow::Result;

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

pub fn project_prompt(project: &str, bot: &str) -> String {
    format!(
        "[TEAROOM FOLLOW-UP] The owner sent a follow-up while you are working.\n\
         Read inbox: \"$TEAROOM_CLI\" project inbox --project {project} --bot {bot}\n\
         Treat it as the next instruction once your current step is safe; keep work already in flight. Reply via CLI; terminal output is not delivered.\n\
         After handling it, acknowledge the highest contiguous handled inbox_seq:\n\
         \"$TEAROOM_CLI\" project inbox ack --project {project} --bot {bot} --up-to INBOX_SEQ"
    )
}

pub fn task_prompt(direct_project: &str, task: &Task, bot: &str) -> String {
    format!(
        "[TEAROOM FOLLOW-UP] A follow-up arrived for Task #{number} while you are working.\n\
         Read inbox: \"$TEAROOM_CLI\" project inbox --project {direct_project} --bot {bot}\n\
         Inspect Task #{number} as needed: \"$TEAROOM_CLI\" task read --task {id} --tail 10\n\
         Treat it as the next instruction once your current step is safe; keep work already in flight. Reply on Task #{number} via \"$TEAROOM_CLI\" task note --task {id} --text \"...\" (never mix Task replies into Direct Chat); terminal output is not delivered.\n\
         After handling it, acknowledge the highest contiguous handled inbox_seq:\n\
         \"$TEAROOM_CLI\" project inbox ack --project {direct_project} --bot {bot} --up-to INBOX_SEQ",
        number = task.number,
        id = task.id,
    )
}

/// Nudge each addressed Bot whose Project terminal is working. Every other
/// status is left to the normal doorbell; the returned count is terminals
/// that accepted the prompt.
pub fn deliver_project(
    store: &Store,
    runtime: &impl Runtime,
    project_id: &str,
    bots: &[String],
) -> Result<usize> {
    let mut delivered = 0;
    for bot in bots {
        let panel = panel_name(store.root(), project_id, bot)?;
        if let Some((address, PanelStatus::Working)) =
            runtime.bot_terminal(&panel, project_id, bot)?
        {
            if runtime
                .submit_follow_up(&address, &project_prompt(project_id, bot))?
                .accepted
            {
                delivered += 1;
            }
        }
    }
    Ok(delivered)
}

/// Nudge each addressed Bot whose Direct Project warm session is working.
pub fn deliver_task(
    store: &Store,
    runtime: &impl Runtime,
    task: &Task,
    bots: &[String],
) -> Result<usize> {
    let mut delivered = 0;
    for bot in bots {
        let Some(direct_project) = store.bot_direct_project(bot)? else {
            continue;
        };
        let panel = panel_name(store.root(), &direct_project, bot)?;
        if let Some((address, PanelStatus::Working)) =
            runtime.bot_terminal(&panel, &direct_project, bot)?
        {
            if runtime
                .submit_follow_up(&address, &task_prompt(&direct_project, task, bot))?
                .accepted
            {
                delivered += 1;
            }
        }
    }
    Ok(delivered)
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
            Ok(SubmitResult {
                accepted: true,
                started: Some(true),
                pending: false,
            })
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
    fn working_bot_gets_a_follow_up_and_items_stay_queued() {
        let (_dir, store, project, bot) = seeded();
        let runtime = StatusRuntime {
            status: PanelStatus::Working,
            prompts: RefCell::new(Vec::new()),
        };
        let content = serde_json::json!({"text": "second", "mentions": [&bot]}).to_string();
        let targets = project_recipients(&content);
        assert_eq!(targets, std::slice::from_ref(&bot));
        assert_eq!(
            deliver_project(&store, &runtime, &project, &targets).unwrap(),
            1
        );
        let prompts = runtime.prompts.borrow();
        assert_eq!(prompts.len(), 1);
        assert!(prompts[0].starts_with("[TEAROOM FOLLOW-UP]"));
        assert!(prompts[0].contains(&format!("project inbox --project {project} --bot {bot}")));
        assert!(prompts[0].contains("--up-to INBOX_SEQ"));
        // The follow-up is a nudge, not a knock: the durable queue is untouched.
        let items = store.inbox(&project, &bot, false).unwrap();
        assert_eq!(items.len(), 1);
        assert!(items.iter().all(|item| item.acked_at.is_none()));
    }

    #[test]
    fn idle_bot_is_left_to_the_normal_doorbell() {
        let (_dir, store, project, bot) = seeded();
        let runtime = StatusRuntime {
            status: PanelStatus::Idle,
            prompts: RefCell::new(Vec::new()),
        };
        assert_eq!(
            deliver_project(&store, &runtime, &project, &[bot]).unwrap(),
            0
        );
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
        let runtime = StatusRuntime {
            status: PanelStatus::Working,
            prompts: RefCell::new(Vec::new()),
        };
        assert_eq!(
            deliver_task(&store, &runtime, &task, std::slice::from_ref(&bot)).unwrap(),
            1
        );
        let prompts = runtime.prompts.borrow();
        assert!(prompts[0].contains(&format!("Task #{}", task.number)));
        assert!(prompts[0].contains(&format!("project inbox --project {direct} --bot {bot}")));
        assert!(prompts[0].contains(&format!("task note --task {}", task.id)));
        assert!(prompts[0].contains(&format!(
            "project inbox ack --project {direct} --bot {bot} --up-to INBOX_SEQ"
        )));
    }
}
