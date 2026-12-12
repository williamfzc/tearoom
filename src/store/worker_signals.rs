//! Store persistence for live Worker terminal signals (`worker_blocked`) and
//! interactive terminal interventions (`worker_input`).
use super::super::inbox::{enqueue_bot_direct_tx, enqueue_tx, Source};
use super::super::streams::{append_tx, used_key_tx, Stream};
use super::super::task_events::{append_worker_input_tx, worker_blocked_json};
use super::super::worker_launch::{load_worker_tx, spawn_notify_policy_tx};
use super::super::worker_policy::record_cooldown_from_text_tx;
use super::super::Store;
use crate::core::{AppendRequest, Worker, WorkerState, RUNTIME_AUTHOR};
use anyhow::Result;
use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::Value;

/// Deliver a Worker event (`worker_done` or `worker_blocked`) to its caller Bot's
/// Direct Project or invoking Project mailbox when still reachable and permitted.
pub(super) fn deliver_worker_inbox_tx<'a>(
    tx: &Transaction<'_>,
    worker: &Worker,
    source: Source<'_>,
    summary: &str,
    policy_allows: bool,
    notify_policy: Option<&'a str>,
) -> Result<(Vec<String>, Option<&'a str>)> {
    let mut woke = Vec::new();
    let mut suppressed = None;
    if let (Some(task), Some(bot)) = (&worker.caller_task_id, &worker.caller_bot_id) {
        let open_task: Option<i64> = tx
            .query_row(
                "SELECT number FROM tasks WHERE id=?1 AND status NOT IN ('delivered','canceled')",
                [task],
                |r| r.get(0),
            )
            .ok();
        let bot_exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM bots WHERE id=?1)",
            [bot],
            |r| r.get(0),
        )?;
        if let (Some(task_number), true) = (open_task, bot_exists) {
            if policy_allows {
                let task_summary = format!("Task #{task_number}: {summary}");
                if enqueue_bot_direct_tx(tx, bot, source, &task_summary)? {
                    woke.push(bot.clone());
                }
            } else {
                suppressed = notify_policy;
            }
        }
    } else if let (Some(project), Some(bot)) = (&worker.caller_project_id, &worker.caller_bot_id) {
        let member: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM project_bots WHERE project_id=?1 AND bot_id=?2)",
            params![project, bot],
            |r| r.get(0),
        )?;
        if member {
            if policy_allows {
                enqueue_tx(tx, project, bot, source, summary)?;
                woke.push(bot.clone());
            } else {
                suppressed = notify_policy;
            }
        }
    }
    Ok((woke, suppressed))
}

pub(super) fn deliver_worker_callback_tx<'a>(
    tx: &Transaction<'_>,
    worker: &Worker,
    ending: WorkerState,
    text: &str,
    notify_policy: Option<&'a str>,
    cooldown_note: Option<&str>,
) -> Result<(Vec<String>, Option<&'a str>)> {
    if ending == WorkerState::Canceled {
        if let Some(bot) = worker.caller_bot_id.as_deref() {
            if worker_stop_author_tx(tx, &worker.task_id, &worker.id)?.as_deref() == Some(bot) {
                return Ok((Vec::new(), Some("self_canceled")));
            }
        }
    }
    let allows = !matches!(notify_policy, Some("never"))
        && (notify_policy != Some("on_failure") || ending != WorkerState::Done);
    let base = if text.is_empty() {
        ending.as_str()
    } else {
        text
    };
    let summary = match cooldown_note {
        Some(note) => format!("{base} [{note}]"),
        None => base.to_owned(),
    };
    deliver_worker_inbox_tx(
        tx,
        worker,
        Source::Worker(&worker.id),
        &summary,
        allows,
        notify_policy,
    )
}

fn worker_stop_author_tx(
    tx: &Transaction<'_>,
    task_id: &str,
    worker_id: &str,
) -> Result<Option<String>> {
    let author: Option<String> = tx
        .query_row(
            "SELECT author FROM task_records
             WHERE task_id=?1
               AND json_extract(content, '$.type')='worker_stop_requested'
               AND json_extract(content, '$.worker_id')=?2
             ORDER BY seq DESC LIMIT 1",
            params![task_id, worker_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(author)
}

impl Store {
    /// Record and deliver at most one nonterminal startup warning per Worker.
    pub fn record_worker_startup_stall(&self, id: &str, address: &str) -> Result<bool> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let worker = load_worker_tx(&tx, id)?;
        if !worker.state.active()
            || worker.stop_requested
            || worker.hc_address.as_deref() != Some(address)
        {
            return Ok(false);
        }
        let key = format!("worker-startup-stall:{id}");
        if used_key_tx(&tx, Stream::Task, &worker.task_id, RUNTIME_AUTHOR, &key)?.is_some() {
            return Ok(false);
        }
        let content =
            serde_json::json!({"type":"worker_startup_stall", "worker_id":id, "address":address,
            "message":"Startup remains unknown; inspect this Worker terminal before retrying."})
            .to_string();
        let appended = append_tx(
            &tx,
            Stream::Task,
            &worker.task_id,
            AppendRequest {
                author: RUNTIME_AUTHOR,
                content: &content,
                idempotency_key: &key,
                allow_runtime_author: true,
            },
        )?;
        let policy = spawn_notify_policy_tx(&tx, &worker)?;
        let summary =
            format!("Worker {id} startup-stall: inspect Task record and terminal before retrying");
        deliver_worker_inbox_tx(
            &tx,
            &worker,
            Source::TaskComment {
                task: &worker.task_id,
                seq: appended.record.seq,
            },
            &summary,
            policy.as_deref() != Some("never"),
            policy.as_deref(),
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Record a live Worker `blocked`/`error` episode once per `(worker, turn, state)`
    /// and notify its caller Bot's mailbox in the same transaction.
    pub fn record_worker_blocked(
        &self,
        id: &str,
        state: &str,
        turn: u64,
        activity: Option<&str>,
        diagnostic: Option<&str>,
    ) -> Result<bool> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let worker = load_worker_tx(&tx, id)?;
        if !worker.state.active() || worker.stop_requested {
            return Ok(false);
        }
        let key = format!("worker-blocked:{id}:{turn}:{state}");
        if used_key_tx(&tx, Stream::Task, &worker.task_id, RUNTIME_AUTHOR, &key)?.is_some() {
            return Ok(false);
        }
        let policy = spawn_notify_policy_tx(&tx, &worker)?;
        let cooldown =
            record_cooldown_from_text_tx(&tx, &worker.command, &worker.id, activity)?.or(
                record_cooldown_from_text_tx(&tx, &worker.command, &worker.id, diagnostic)?,
            );
        let detail = activity
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                diagnostic.and_then(|t| t.lines().rev().map(str::trim).find(|l| !l.is_empty()))
            })
            .unwrap_or("needs attention");
        let summary = match cooldown {
            Some((agent, entry)) => format!(
                "Worker {id} {state}: {detail} [quota cooldown: {agent} until {}]",
                entry.until
            ),
            None => format!("Worker {id} {state}: {detail}"),
        };
        let source = Source::WorkerBlocked { id, turn, state };
        let (woke, suppressed) = deliver_worker_inbox_tx(
            &tx,
            &worker,
            source,
            &summary,
            policy.as_deref() != Some("never"),
            policy.as_deref(),
        )?;
        let content = worker_blocked_json(
            &worker,
            state,
            turn,
            activity,
            diagnostic,
            &woke,
            policy.as_deref(),
            suppressed,
        );
        append_tx(
            &tx,
            Stream::Task,
            &worker.task_id,
            AppendRequest {
                author: RUNTIME_AUTHOR,
                content: &content,
                idempotency_key: &key,
                allow_runtime_author: true,
            },
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Audit an interactive input (`text`, `keys`, or `interrupt`) sent to a live Worker.
    pub fn record_worker_input(
        &self,
        id: &str,
        author: &str,
        action: &str,
        detail: Value,
        before_state: &str,
        reason: &str,
    ) -> Result<u64> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let worker = load_worker_tx(&tx, id)?;
        let seq =
            append_worker_input_tx(&tx, &worker, author, action, detail, before_state, reason)?;
        tx.commit()?;
        Ok(seq)
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{workers::WorkerSpawn, Store};
    use crate::core::WorkerState;
    use rusqlite::Connection;
    use serde_json::{json, Value};

    #[test]
    fn startup_stall_is_nonterminal_and_durable_once_per_worker() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        store.allow_all_worker_commands_for_tests();
        let bot = store.create_bot("Lead", &["mock".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        let task = store.create_task(&project.id, "Run", "", &[]).unwrap();
        let worker = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["mock".into()],
                cwd: dir.path().display().to_string(),
                prompt: "run".into(),
                caller_project_id: Some(project.id.clone()),
                caller_task_id: None,
                caller_bot_id: Some(bot.id.clone()),
                idempotency_key: "stall".into(),
            })
            .unwrap();
        assert!(store.claim_worker_launch(&worker.id).unwrap());
        store.bind_worker_launch(&worker.id, "t1", None).unwrap();
        assert!(!store
            .record_worker_startup_stall(&worker.id, "wrong")
            .unwrap());
        assert!(store.record_worker_startup_stall(&worker.id, "t1").unwrap());
        let reopened = Store::open_or_init(dir.path()).unwrap();
        assert!(!reopened
            .record_worker_startup_stall(&worker.id, "t1")
            .unwrap());
        assert_eq!(
            reopened.get_worker(&worker.id).unwrap().unwrap().state,
            WorkerState::Launching
        );
        let inbox = reopened.inbox(&project.id, &bot.id, false).unwrap();
        assert_eq!(inbox.len(), 1);
        assert_eq!(inbox[0].kind, "message");
        assert!(inbox[0].summary.contains("startup-stall"));
        let records = reopened.read_task(&task.id, 0, None).unwrap();
        assert_eq!(
            records
                .iter()
                .filter(|r| r.content.get().contains("worker_startup_stall"))
                .count(),
            1
        );
    }

    #[test]
    fn worker_blocked_notifies_caller_once_per_turn_and_re_notifies_on_new_turn() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        store.allow_all_worker_commands_for_tests();
        let bot = store.create_bot("Lead", &["mock".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        let task = store.create_task(&project.id, "Deploy", "", &[]).unwrap();
        let worker = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["mock".into()],
                cwd: dir.path().display().to_string(),
                prompt: "run deploy".into(),
                caller_project_id: Some(project.id.clone()),
                caller_task_id: None,
                caller_bot_id: Some(bot.id.clone()),
                idempotency_key: "blk-1".into(),
            })
            .unwrap();
        assert!(store.claim_worker_launch(&worker.id).unwrap());
        store
            .set_worker_running(&worker.id, Some("t-1"), Some(0), 1_000)
            .unwrap();

        assert!(store
            .record_worker_blocked(
                &worker.id,
                "blocked",
                1,
                Some("Trust this folder?"),
                Some("Trust /repo? [y/n]"),
            )
            .unwrap());
        // Same (worker, turn, state) is a no-op.
        assert!(!store
            .record_worker_blocked(
                &worker.id,
                "blocked",
                1,
                Some("Trust this folder?"),
                Some("Trust /repo? [y/n]"),
            )
            .unwrap());
        // New turn triggers a fresh notification.
        assert!(store
            .record_worker_blocked(&worker.id, "error", 2, None, Some("auth expired"))
            .unwrap());

        let inbox = store.inbox(&project.id, &bot.id, false).unwrap();
        assert_eq!(inbox.len(), 2);
        assert_eq!(inbox[0].kind, "worker_blocked");
        assert_eq!(inbox[0].ref_id, worker.id);
        assert!(inbox[0].summary.contains("Trust this folder?"));
        assert_eq!(inbox[1].kind, "worker_blocked");
        assert!(inbox[1].summary.contains("auth expired"));

        let seq = store
            .record_worker_input(
                &worker.id,
                &bot.id,
                "keys",
                json!(["y", "enter"]),
                "blocked",
                "approve workspace trust",
            )
            .unwrap();
        let records = store.read_task(&task.id, 0, None).unwrap();
        let blocked_events: Vec<Value> = records
            .iter()
            .filter_map(|r| serde_json::from_str::<Value>(r.content.get()).ok())
            .filter(|v| v["type"] == "worker_blocked")
            .collect();
        assert_eq!(blocked_events.len(), 2);
        assert_eq!(blocked_events[0]["woke"], json!([bot.id]));

        let input_rec = records.iter().find(|r| r.seq == seq).unwrap();
        let input_val: Value = serde_json::from_str(input_rec.content.get()).unwrap();
        assert_eq!(input_rec.author, bot.id);
        assert_eq!(input_val["type"], "worker_input");
        assert_eq!(input_val["action"], "keys");
        assert_eq!(input_val["detail"], json!(["y", "enter"]));
        assert_eq!(input_val["before_state"], "blocked");
        assert_eq!(input_val["reason"], "approve workspace trust");

        // Settled workers do not emit blocked records.
        store
            .settle_worker(&worker.id, WorkerState::Done, Some(0), None, None)
            .unwrap();
        assert!(!store
            .record_worker_blocked(&worker.id, "blocked", 3, None, None)
            .unwrap());
    }

    #[test]
    fn legacy_bot_inbox_check_constraint_migrates_to_accept_worker_blocked() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Lead", &["mock".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        drop(store);

        // Simulate an existing Format-6 DB whose bot_inbox CHECK lacks 'worker_blocked'.
        let db_path = dir.path().join("tearoom.sqlite");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "DROP TABLE bot_inbox;
             CREATE TABLE bot_inbox (project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
               bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, inbox_seq INTEGER NOT NULL,
               source_key TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('message','worker_done','wake')),
               ref_id TEXT NOT NULL, summary TEXT NOT NULL DEFAULT '', created TEXT NOT NULL, acked_at TEXT NULL,
               PRIMARY KEY(project_id, bot_id, inbox_seq), UNIQUE(project_id, bot_id, source_key));
             CREATE INDEX idx_bot_inbox_unread ON bot_inbox(project_id, bot_id, inbox_seq) WHERE acked_at IS NULL;",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO bot_inbox (project_id,bot_id,inbox_seq,source_key,kind,ref_id,summary,created)
             VALUES (?1,?2,1,'msg:legacy:1','message','1','existing row','2026-12-10T00:00:00Z')",
            rusqlite::params![project.id, bot.id],
        )
        .unwrap();
        drop(conn);

        let reopened = Store::open_or_init(dir.path()).unwrap();
        reopened.allow_all_worker_commands_for_tests();
        let task = reopened.create_task(&project.id, "Fix", "", &[]).unwrap();
        let worker = reopened
            .spawn_worker(&WorkerSpawn {
                task: task.id,
                command: vec!["mock".into()],
                cwd: dir.path().display().to_string(),
                prompt: "check".into(),
                caller_project_id: Some(project.id.clone()),
                caller_task_id: None,
                caller_bot_id: Some(bot.id.clone()),
                idempotency_key: "mig-1".into(),
            })
            .unwrap();
        assert!(reopened.claim_worker_launch(&worker.id).unwrap());
        reopened
            .set_worker_running(&worker.id, Some("t-mig"), Some(0), 1_000)
            .unwrap();
        assert!(reopened
            .record_worker_blocked(&worker.id, "blocked", 1, Some("approval"), None)
            .unwrap());

        let items = reopened.inbox(&project.id, &bot.id, false).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].summary, "existing row");
        assert_eq!(items[1].kind, "worker_blocked");
    }
}
