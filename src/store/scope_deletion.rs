//! Shared deletion guards for Tasks and Projects. Scope deletion removes
//! staged messages only after all Worker terminals have been released.
use super::super::staged_queue::{delete_staged_scope_tx, QueueScope};
use anyhow::{bail, Result};
use rusqlite::Transaction;

/// Deleting a Task or its Project must not strand a Worker terminal.
pub(in crate::store) fn ensure_task_workers_released_tx(
    tx: &Transaction<'_>,
    task: &str,
) -> Result<()> {
    let live: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM workers WHERE task_id=?1
                       AND (state IN ('pending','launching','running') OR cleaned_up=0))",
        [task],
        |r| r.get(0),
    )?;
    if live {
        bail!(
            "Task {task:?} still has Workers holding terminals; stop them or close the Task first"
        );
    }
    Ok(())
}

/// Protect Worker terminals and remove queued messages before a Project cascades.
pub(in crate::store) fn prepare_project_delete_tx(
    tx: &Transaction<'_>,
    project: &str,
) -> Result<Vec<String>> {
    let mut statement = tx.prepare("SELECT id FROM tasks WHERE project_id=?1")?;
    let tasks = statement
        .query_map([project], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(statement);
    for task in &tasks {
        ensure_task_workers_released_tx(tx, task)?;
        delete_staged_scope_tx(tx, QueueScope::Task, task)?;
    }
    delete_staged_scope_tx(tx, QueueScope::Project, project)?;
    Ok(tasks)
}

#[cfg(test)]
mod tests {
    use crate::core::{WorkerState, OWNER_AUTHOR};
    use crate::store::staged_queue::{EnqueueStagedRequest, QueueScope};
    use crate::store::workers::WorkerSpawn;
    use crate::store::Store;
    use serde_json::json;

    #[test]
    fn reopening_keeps_legacy_orphans_but_excludes_them_from_delivery() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Lead", &["mock".into()]).unwrap();
        let project = store.create_project("Board", &[]).unwrap();
        let task = store.create_task(&project.id, "Legacy", "", &[]).unwrap();
        let staged = store
            .enqueue_staged(EnqueueStagedRequest {
                scope_type: QueueScope::Task,
                scope_id: &task.id,
                author: OWNER_AUTHOR,
                target_bots: std::slice::from_ref(&bot.id),
                content: &json!({"text":"Recoverable"}),
            })
            .unwrap();
        store
            .conn()
            .unwrap()
            .execute("DELETE FROM tasks WHERE id=?1", [&task.id])
            .unwrap();
        drop(store);
        let reopened = Store::open(dir.path()).unwrap();
        let saved = reopened.get_staged_message(&staged.id).unwrap().unwrap();
        assert!(saved.paused);
        assert_eq!(saved.content, staged.content);
        assert!(!reopened.has_unpaused_staged_messages().unwrap());
    }

    #[test]
    fn deleting_a_task_removes_its_queue_without_blocking_other_tasks() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Lead", &["mock".into()]).unwrap();
        let project = store.create_project("Project", &[]).unwrap();
        let first = store.create_task(&project.id, "First", "", &[]).unwrap();
        let second = store.create_task(&project.id, "Second", "", &[]).unwrap();
        for task in [&first, &second] {
            store
                .enqueue_staged(EnqueueStagedRequest {
                    scope_type: QueueScope::Task,
                    scope_id: &task.id,
                    author: OWNER_AUTHOR,
                    target_bots: std::slice::from_ref(&bot.id),
                    content: &json!({"text": "Queued"}),
                })
                .unwrap();
        }
        store.delete_task(&first.id).unwrap();
        let direct = store.bot_direct_project(&bot.id).unwrap().unwrap();
        let popped = store
            .pop_next_staged_for_bot(&direct, &bot.id)
            .unwrap()
            .unwrap();
        assert_eq!(popped.staged.scope_id, second.id);
        assert!(!store.has_unpaused_staged_messages().unwrap());
    }

    #[test]
    fn project_and_bot_deletion_protect_workers_and_remove_owned_queues() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Lead", &["mock".into()]).unwrap();
        let direct = store.bot_direct_project(&bot.id).unwrap().unwrap();
        let task = store.create_task(&direct, "Task", "", &[]).unwrap();
        let worker = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["mock".into()],
                cwd: dir.path().display().to_string(),
                prompt: "Check".into(),
                ..Default::default()
            })
            .unwrap();
        store
            .enqueue_staged(EnqueueStagedRequest {
                scope_type: QueueScope::Task,
                scope_id: &task.id,
                author: OWNER_AUTHOR,
                target_bots: std::slice::from_ref(&bot.id),
                content: &json!({"text": "Queued"}),
            })
            .unwrap();
        assert!(store.delete_bot(&bot.id, true).is_err());
        store.stop_worker(&worker.id, "Stop").unwrap();
        store
            .settle_worker(&worker.id, WorkerState::Canceled, None, None, None)
            .unwrap();
        store.mark_worker_cleaned(&worker.id).unwrap();
        store.delete_bot(&bot.id, true).unwrap();
        assert!(!store.has_unpaused_staged_messages().unwrap());
        let count: i64 = store
            .conn()
            .unwrap()
            .query_row("SELECT count(*) FROM staged_messages", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn deleting_a_project_requires_released_workers_and_removes_its_queues() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Lead", &["mock".into()]).unwrap();
        let project = store
            .create_project("Project", std::slice::from_ref(&bot.id))
            .unwrap();
        let task = store.create_task(&project.id, "Task", "", &[]).unwrap();
        let worker = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["mock".into()],
                cwd: dir.path().display().to_string(),
                prompt: "Check".into(),
                ..Default::default()
            })
            .unwrap();
        store
            .enqueue_staged(EnqueueStagedRequest {
                scope_type: QueueScope::Project,
                scope_id: &project.id,
                author: OWNER_AUTHOR,
                target_bots: std::slice::from_ref(&bot.id),
                content: &json!({"text": "Queued"}),
            })
            .unwrap();
        assert!(store.delete_project(&project.id).is_err());
        store.stop_worker(&worker.id, "Stop").unwrap();
        store
            .settle_worker(&worker.id, WorkerState::Canceled, None, None, None)
            .unwrap();
        assert!(store.delete_project(&project.id).is_err());
        store.mark_worker_cleaned(&worker.id).unwrap();
        store.delete_project(&project.id).unwrap();
        assert!(!store.has_unpaused_staged_messages().unwrap());
    }

    #[test]
    fn removing_a_project_bot_pauses_its_queue_until_membership_is_restored() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Lead", &["mock".into()]).unwrap();
        let project = store
            .create_project("Project", std::slice::from_ref(&bot.id))
            .unwrap();
        store
            .enqueue_staged(EnqueueStagedRequest {
                scope_type: QueueScope::Project,
                scope_id: &project.id,
                author: OWNER_AUTHOR,
                target_bots: std::slice::from_ref(&bot.id),
                content: &json!({"text": "Queued", "mentions": [bot.id]}),
            })
            .unwrap();
        store
            .update_project(&project.id, None, &[], std::slice::from_ref(&bot.id))
            .unwrap();
        assert!(!store.has_unpaused_staged_messages().unwrap());
        assert!(store
            .resume_staged_scope(QueueScope::Project, &project.id, None)
            .is_err());
        store
            .update_project(&project.id, None, std::slice::from_ref(&bot.id), &[])
            .unwrap();
        assert_eq!(
            store
                .resume_staged_scope(QueueScope::Project, &project.id, None)
                .unwrap(),
            1
        );
    }
}
