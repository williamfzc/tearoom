//! Legacy `(Task, Bot)` panel cleanup helper. Under Model B (Unified Bot
//! Hot-Session Inbox), no new `tr-t-*` Task side-thread panels are launched:
//! all Task comments, handoffs, wakes, and Worker callbacks route into each
//! Bot's single Direct Project warm session.
use super::inbox::InboxPump;
use super::runtime::{PanelStatus, Runtime};
use super::{panel_name, task_panel_name};
use crate::store::Store;
use anyhow::{bail, Result};

impl InboxPump {
    /// Stop a `(Project, Bot)` terminal if live and clear its knock/panel rows.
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

    /// Stop a legacy `(Task, Bot)` terminal if one is still live and clear its
    /// legacy knock/panel rows without touching the Bot's shared Direct Chat.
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collab::panel_name;
    use crate::collab::runtime::SubmitResult;
    use crate::core::{AppendRequest, Bot, TaskStatus, OWNER_AUTHOR};
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::path::Path;

    #[derive(Default)]
    struct FakeRuntime {
        panels: RefCell<BTreeMap<String, PanelStatus>>,
        launched: RefCell<Vec<String>>,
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
            self.launched.borrow_mut().push(panel.to_owned());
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
    fn task_events_share_single_warm_direct_session_and_never_spawn_tr_t_panels() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("lead", &["echo".into()]).unwrap();
        let direct = store.bot_direct_project(&bot.id).unwrap().unwrap();
        let project = store.create_project("Board", &[]).unwrap();
        let t1 = store.create_task(&project.id, "First", "", &[]).unwrap();
        let t2 = store.create_task(&project.id, "Second", "", &[]).unwrap();

        // Direct Chat + Task #1 + Task #2 all enqueue into the Bot's Direct Project inbox.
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
        // Tick 1 launches ONLY the Bot's Direct Project panel.
        pump.tick(&store, &rt, 1_000, 1_800_000).unwrap();
        let direct_panel = panel_name(store.root(), &direct, &bot.id).unwrap();
        let t1_panel = task_panel_name(store.root(), &t1.id, &bot.id).unwrap();
        let t2_panel = task_panel_name(store.root(), &t2.id, &bot.id).unwrap();
        assert_eq!(
            rt.launched.borrow().as_slice(),
            std::slice::from_ref(&direct_panel)
        );
        assert_eq!(rt.status(&direct_panel).unwrap(), PanelStatus::Idle);
        assert_eq!(rt.status(&t1_panel).unwrap(), PanelStatus::Missing);
        assert_eq!(rt.status(&t2_panel).unwrap(), PanelStatus::Missing);

        // Tick 2 knocks the single warm Direct panel with the Task items inline.
        pump.tick(&store, &rt, 2_000, 1_800_000).unwrap();
        assert_eq!(rt.submitted.borrow().len(), 1);
        assert_eq!(rt.submitted.borrow()[0].0, direct_panel);
        assert!(rt.submitted.borrow()[0].1.contains("ref_id=task:"));
        store.ack_inbox(&direct, &bot.id, 3).unwrap();

        // Closing Task #1 and deleting Task #2 leave the Bot's shared Direct Chat warm terminal live.
        store
            .transition_task(&t1.id, TaskStatus::Delivered, "Done", OWNER_AUTHOR, "")
            .unwrap();
        store.delete_task(&t2.id).unwrap();
        pump.tick(&store, &rt, 11_000, 1_800_000).unwrap();
        assert_eq!(rt.status(&direct_panel).unwrap(), PanelStatus::Idle);
        assert!(rt.stopped.borrow().is_empty());
    }
}
