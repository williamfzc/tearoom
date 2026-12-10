//! Per-(Task, Bot) side-thread mailbox: durable enqueue, read, explicit ack,
//! session reset, and Task-close drain. Mirrors `inbox.rs` for Task scope.
use super::bots::resolve_bot_tx;
use super::inbox::{concise, Source};
use super::streams::{append_tx, Stream};
use super::task_knocks::reset_task_knock_tx;
use super::tasks::resolve_task_tx;
use super::Store;
use crate::core::{AppendRequest, Record, OWNER_AUTHOR};
use anyhow::Result;
use chrono::Utc;
use rusqlite::{params, Transaction, TransactionBehavior};
use serde::Serialize;
use serde_json::json;

#[derive(Clone, Debug, Serialize)]
pub struct TaskInboxItem {
    pub task_id: String,
    pub bot_id: String,
    pub inbox_seq: u64,
    pub source_key: String,
    pub kind: String,
    pub ref_id: String,
    pub summary: String,
    pub created: String,
    pub acked_at: Option<String>,
}

/// Insert one unread item into a `(Task, Bot)` side-thread mailbox unless its
/// source already landed. Runs inside the originating event's transaction.
pub(super) fn enqueue_task_tx(
    tx: &Transaction<'_>,
    task_id: &str,
    bot_id: &str,
    source: Source<'_>,
    summary: &str,
) -> Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO task_bot_inbox
           (task_id,bot_id,inbox_seq,source_key,kind,ref_id,summary,created)
         VALUES (?1,?2,(SELECT COALESCE(MAX(inbox_seq),0)+1 FROM task_bot_inbox
                        WHERE task_id=?1 AND bot_id=?2),?3,?4,?5,?6,?7)",
        params![
            task_id,
            bot_id,
            source.key(),
            source.kind(),
            source.reference(),
            concise(summary),
            Utc::now().to_rfc3339(),
        ],
    )?;
    Ok(())
}

/// Acknowledge all pending Task side-thread mail and clear knock state when a
/// Task closes (`delivered` or `canceled`). Live panel rows remain so the pump
/// stops their terminals on its next tick.
pub(super) fn close_task_mailboxes_tx(tx: &Transaction<'_>, task_id: &str) -> Result<()> {
    let now = Utc::now().to_rfc3339();
    tx.execute(
        "UPDATE task_bot_inbox SET acked_at=?2 WHERE task_id=?1 AND acked_at IS NULL",
        params![task_id, now],
    )?;
    tx.execute(
        "UPDATE task_bot_knocks
         SET in_flight=0,launch_fails=0,knock_retries=0,next_retry_ms=0,attention=''
         WHERE task_id=?1",
        [task_id],
    )?;
    Ok(())
}

impl Store {
    /// Unacknowledged items for one Bot on one Task, oldest first; `all`
    /// includes acknowledged items.
    pub fn task_inbox(
        &self,
        task_ref: &str,
        bot_ref: &str,
        all: bool,
    ) -> Result<Vec<TaskInboxItem>> {
        let (task, bot) = {
            let conn = self.conn()?;
            (
                resolve_task_tx(&conn, task_ref)?,
                resolve_bot_tx(&conn, bot_ref)?,
            )
        };
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT task_id,bot_id,inbox_seq,source_key,kind,ref_id,summary,created,acked_at
             FROM task_bot_inbox WHERE task_id=?1 AND bot_id=?2 AND (?3 OR acked_at IS NULL)
             ORDER BY inbox_seq",
        )?;
        let items = stmt
            .query_map(params![task.id, bot.id, all], read_item)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(items)
    }

    /// Acknowledge Task side-thread items up to `up_to` and clear retry state.
    pub fn ack_task_inbox(&self, task_ref: &str, bot_ref: &str, up_to: u64) -> Result<u64> {
        let (task, bot) = {
            let conn = self.conn()?;
            (
                resolve_task_tx(&conn, task_ref)?,
                resolve_bot_tx(&conn, bot_ref)?,
            )
        };
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let acked = tx.execute(
            "UPDATE task_bot_inbox SET acked_at=?4
             WHERE task_id=?1 AND bot_id=?2 AND inbox_seq<=?3 AND acked_at IS NULL",
            params![task.id, bot.id, up_to as i64, Utc::now().to_rfc3339()],
        )?;
        if acked > 0 {
            tx.execute(
                "UPDATE task_bot_knocks
                 SET in_flight=0,knock_retries=0,next_retry_ms=0,attention=''
                 WHERE task_id=?1 AND bot_id=?2",
                params![task.id, bot.id],
            )?;
        }
        tx.commit()?;
        Ok(acked as u64)
    }

    /// Start a fresh Task side-thread session: append a `session_reset` Task
    /// Record, ack pre-existing unread Task mail, and clear knock backoff.
    pub fn start_new_task_session(&self, task_ref: &str, bot_ref: &str) -> Result<(Record, u64)> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = resolve_task_tx(&tx, task_ref)?;
        let bot = resolve_bot_tx(&tx, bot_ref)?;
        let inbox_through: i64 = tx.query_row(
            "SELECT COALESCE(MAX(inbox_seq),0) FROM task_bot_inbox WHERE task_id=?1 AND bot_id=?2",
            params![task.id, bot.id],
            |row| row.get(0),
        )?;
        let content = json!({
            "type": "session_reset",
            "bot": bot.id,
            "text": "Started a new task session",
            "inbox_through": inbox_through,
        })
        .to_string();
        let record = append_tx(
            &tx,
            Stream::Task,
            &task.id,
            AppendRequest {
                author: OWNER_AUTHOR,
                content: &content,
                idempotency_key: "",
                allow_runtime_author: false,
            },
        )?
        .record;
        let acked = tx.execute(
            "UPDATE task_bot_inbox SET acked_at=?3
             WHERE task_id=?1 AND bot_id=?2 AND acked_at IS NULL",
            params![task.id, bot.id, Utc::now().to_rfc3339()],
        )? as u64;
        reset_task_knock_tx(&tx, &task.id, &bot.id)?;
        tx.commit()?;
        Ok((record, acked))
    }
}

fn read_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<TaskInboxItem> {
    Ok(TaskInboxItem {
        task_id: row.get(0)?,
        bot_id: row.get(1)?,
        inbox_seq: row.get::<_, i64>(2)? as u64,
        source_key: row.get(3)?,
        kind: row.get(4)?,
        ref_id: row.get(5)?,
        summary: row.get(6)?,
        created: row.get(7)?,
        acked_at: row.get(8)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{TaskStatus, WorkerState};
    use crate::store::workers::WorkerSpawn;

    #[test]
    fn format6_schema_extension_upgrades_existing_db_without_data_loss() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("tearoom.sqlite");
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        // Pre-Step-2 Format-6 schema without task_bot_* tables or workers.caller_task_id.
        conn.execute_batch(
            "PRAGMA user_version = 6;
             CREATE TABLE bots (id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, command_json TEXT NOT NULL, created TEXT NOT NULL);
             CREATE TABLE counters (name TEXT PRIMARY KEY, value INTEGER NOT NULL);
             CREATE TABLE projects (id TEXT PRIMARY KEY, number INTEGER NOT NULL UNIQUE, title TEXT NOT NULL, created TEXT NOT NULL);
             CREATE TABLE project_bots (project_id TEXT NOT NULL, bot_id TEXT NOT NULL, position INTEGER NOT NULL, PRIMARY KEY(project_id, bot_id));
             CREATE TABLE tasks (id TEXT PRIMARY KEY, number INTEGER NOT NULL UNIQUE, project_id TEXT NOT NULL, title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '', status TEXT NOT NULL DEFAULT 'todo', status_note TEXT NOT NULL DEFAULT '', waiting_wake_seq INTEGER NULL, created TEXT NOT NULL, updated TEXT NOT NULL);
             CREATE TABLE task_tags (task_id TEXT NOT NULL, tag TEXT NOT NULL, PRIMARY KEY(task_id, tag));
             CREATE TABLE project_records (project_id TEXT NOT NULL, seq INTEGER NOT NULL, author TEXT NOT NULL, at TEXT NOT NULL, content TEXT NOT NULL, PRIMARY KEY(project_id, seq));
             CREATE TABLE task_records (task_id TEXT NOT NULL, seq INTEGER NOT NULL, author TEXT NOT NULL, at TEXT NOT NULL, content TEXT NOT NULL, PRIMARY KEY(task_id, seq));
             CREATE TABLE idempotency (scope_type TEXT NOT NULL, scope_id TEXT NOT NULL, author TEXT NOT NULL, key TEXT NOT NULL, fingerprint TEXT NOT NULL, seq INTEGER NOT NULL, PRIMARY KEY(scope_type, scope_id, author, key));
             CREATE TABLE bot_inbox (project_id TEXT NOT NULL, bot_id TEXT NOT NULL, inbox_seq INTEGER NOT NULL, source_key TEXT NOT NULL, kind TEXT NOT NULL, ref_id TEXT NOT NULL, summary TEXT NOT NULL DEFAULT '', created TEXT NOT NULL, acked_at TEXT NULL, PRIMARY KEY(project_id, bot_id, inbox_seq), UNIQUE(project_id, bot_id, source_key));
             CREATE TABLE bot_knocks (project_id TEXT NOT NULL, bot_id TEXT NOT NULL, panel TEXT NOT NULL, in_flight INTEGER NOT NULL DEFAULT 0, last_knock_seq INTEGER NOT NULL DEFAULT 0, launch_fails INTEGER NOT NULL DEFAULT 0, knock_retries INTEGER NOT NULL DEFAULT 0, next_retry_ms INTEGER NOT NULL DEFAULT 0, attention TEXT NOT NULL DEFAULT '', PRIMARY KEY(project_id, bot_id));
             CREATE TABLE active_bot_panels (project_id TEXT NOT NULL, bot_id TEXT NOT NULL, PRIMARY KEY(project_id, bot_id));
             CREATE TABLE workers (id TEXT PRIMARY KEY, task_id TEXT NOT NULL, caller_project_id TEXT NULL, caller_bot_id TEXT NULL, command_json TEXT NOT NULL, cwd TEXT NOT NULL, panel TEXT NOT NULL, hc_address TEXT NULL, baseline_turn INTEGER NULL, state TEXT NOT NULL, stop_requested INTEGER NOT NULL DEFAULT 0, prompt_seq INTEGER NOT NULL, result_seq INTEGER NULL, diagnostic_tail TEXT NULL, exit_code INTEGER NULL, signal INTEGER NULL, error TEXT NOT NULL DEFAULT '', created TEXT NOT NULL, started_ms INTEGER NULL, finished_ms INTEGER NULL, cleaned_up INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE wake_runs (project_id TEXT NOT NULL, wake_seq INTEGER NOT NULL, occurrence INTEGER NOT NULL, name TEXT NOT NULL, started_ms INTEGER NOT NULL, finished_ms INTEGER NULL, exit_code INTEGER NULL, signal INTEGER NULL, timed_out INTEGER NOT NULL DEFAULT 0, settled TEXT NULL, refusal TEXT NULL, PRIMARY KEY(project_id, wake_seq, occurrence));
             CREATE TABLE wake_progress (project_id TEXT NOT NULL, wake_seq INTEGER NOT NULL, attempted INTEGER NOT NULL, PRIMARY KEY(project_id, wake_seq));
             INSERT INTO bots(id,name,command_json,created) VALUES('bot-old','alpha','[\"echo\"]','2026-01-01T00:00:00Z');
             INSERT INTO projects(id,number,title,created) VALUES('proj-old',1,'Legacy','2026-01-01T00:00:00Z');
             INSERT INTO tasks(id,number,project_id,title,created,updated) VALUES('task-old',1,'proj-old','Keep me','2026-01-01T00:00:00Z','2026-01-01T00:00:00Z');",
        )
        .unwrap();
        drop(conn);

        let store = Store::open(dir.path()).unwrap();
        assert_eq!(store.resolve_bot("bot-old").unwrap().name, "alpha");
        assert!(store.bot_direct_project("bot-old").unwrap().is_some());
        assert_eq!(store.resolve_task("task-old").unwrap().title, "Keep me");
        assert!(store
            .task_inbox("task-old", "bot-old", false)
            .unwrap()
            .is_empty());
        store
            .append_task_comment(
                "task-old",
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &json!({"text": "migrated hello"}).to_string(),
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
                &["bot-old".into()],
            )
            .unwrap();
        assert_eq!(
            store
                .task_inbox("task-old", "bot-old", false)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn task_routing_worker_callback_and_close_teardown_stay_isolated() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        store.allow_all_worker_commands_for_tests();
        let bot = store.create_bot("lead", &["echo".into()]).unwrap();
        let direct = store.bot_direct_project(&bot.id).unwrap().unwrap();
        let project = store.create_project("Board", &[]).unwrap();
        let t1 = store
            .create_task_with_handoff(
                &project.id,
                "First",
                "",
                None,
                &[],
                std::slice::from_ref(&bot.id),
                OWNER_AUTHOR,
                true,
            )
            .unwrap();
        let t2 = store
            .create_task_with_handoff(
                &project.id,
                "Second",
                "",
                None,
                &[],
                std::slice::from_ref(&bot.id),
                OWNER_AUTHOR,
                true,
            )
            .unwrap();

        // Direct Chat stays empty; each Task has only its own assignment item.
        assert!(store.inbox(&direct, &bot.id, false).unwrap().is_empty());
        assert_eq!(store.task_inbox(&t1.id, &bot.id, false).unwrap().len(), 1);
        assert_eq!(store.task_inbox(&t2.id, &bot.id, false).unwrap().len(), 1);

        // Direct Chat message routes only to Direct Chat.
        store
            .append_project(
                &direct,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &json!({"text": "hi direct", "mentions": [&bot.id]}).to_string(),
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        assert_eq!(store.inbox(&direct, &bot.id, false).unwrap().len(), 1);
        assert_eq!(store.task_inbox(&t1.id, &bot.id, false).unwrap().len(), 1);

        // Worker spawned from Task #1 delivers its settlement callback to Task #1 only.
        let worker = store
            .spawn_worker(&WorkerSpawn {
                task: t1.id.clone(),
                command: vec!["/bin/true".into()],
                cwd: "/tmp".into(),
                prompt: "check".into(),
                caller_project_id: None,
                caller_task_id: Some(t1.id.clone()),
                caller_bot_id: Some(bot.id.clone()),
                idempotency_key: "w-t1".into(),
            })
            .unwrap();
        assert_eq!(worker.caller_task_id.as_deref(), Some(t1.id.as_str()));
        store
            .settle_worker(&worker.id, WorkerState::Done, Some(0), None, None)
            .unwrap();
        let t1_mail = store.task_inbox(&t1.id, &bot.id, false).unwrap();
        assert_eq!(t1_mail.len(), 2);
        assert_eq!(t1_mail[1].kind, "worker_done");
        assert_eq!(store.inbox(&direct, &bot.id, false).unwrap().len(), 1);
        assert_eq!(store.task_inbox(&t2.id, &bot.id, false).unwrap().len(), 1);

        // New Task session appends session_reset and acks pre-existing Task #2 mail only.
        let (reset_rec, acked) = store.start_new_task_session(&t2.id, &bot.id).unwrap();
        assert_eq!(acked, 1);
        assert!(store.task_inbox(&t2.id, &bot.id, false).unwrap().is_empty());
        let records = store.read_task(&t2.id, 0, None).unwrap();
        let last = records.iter().find(|r| r.seq == reset_rec.seq).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(last.content.get()).unwrap()["type"],
            "session_reset"
        );
        assert_eq!(store.task_inbox(&t1.id, &bot.id, false).unwrap().len(), 2);

        // Closing Task #1 acks Task #1 unread mail while leaving Direct Chat untouched.
        store
            .transition_task(&t1.id, TaskStatus::Delivered, "Shipped", OWNER_AUTHOR, "")
            .unwrap();
        assert!(store.task_inbox(&t1.id, &bot.id, false).unwrap().is_empty());
        assert_eq!(store.inbox(&direct, &bot.id, false).unwrap().len(), 1);
    }
}
