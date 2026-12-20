//! The Store's Record boundary. `append_project` commits a Record together
//! with everything it causes in one `BEGIN IMMEDIATE` transaction — unread
//! inbox rows for the Bots it addresses, the Task-side of a wake — so an event
//! and its notification can never land apart. Reads are pure and bounded by
//! the caller.
use super::attachments;
use super::bots::resolve_bot_tx;
use super::inbox::{enqueue_bot_direct_tx, Source};
use super::knocks::reset_knock_tx;
use super::projects::resolve_project_tx;
use super::record_effects::{apply_wake_effects, apply_wake_firing, enqueue_mentions};
use super::streams::{append_tx, used_key_tx, Stream};
use super::task_events::with_woke_recipients;
use super::tasks::resolve_task_tx;
use super::worker_policy::apply_owner_policy_approval_tx;
use super::Store;
use crate::core::{AppendRequest, Record, RUNTIME_AUTHOR, WAKE_EVENT_TYPE};
use anyhow::{bail, Result};
use rusqlite::{params, TransactionBehavior};
use serde_json::{json, Value};

impl Store {
    /// A replay still goes through append_project, which compares fingerprints.
    pub(crate) fn has_project_record_key(
        &self,
        project: &str,
        author: &str,
        key: &str,
    ) -> Result<bool> {
        if key.is_empty() {
            return Ok(false);
        }
        let conn = self.conn()?;
        Ok(used_key_tx(&conn, Stream::Project, project, author, key)?.is_some())
    }

    pub fn append_project(&self, project_ref: &str, req: AppendRequest<'_>) -> Result<Record> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let record = self.append_project_tx(&tx, project_ref, req)?;
        tx.commit()?;
        Ok(record)
    }

    pub(super) fn append_project_tx(
        &self,
        tx: &rusqlite::Transaction<'_>,
        project_ref: &str,
        req: AppendRequest<'_>,
    ) -> Result<Record> {
        let project = resolve_project_tx(tx, project_ref)?;
        let value: Value = serde_json::from_str(req.content)?;
        let refs = attachments::from_content(&value)?;
        let replay = !req.idempotency_key.is_empty()
            && used_key_tx(
                tx,
                Stream::Project,
                &project.id,
                req.author,
                req.idempotency_key,
            )?
            .is_some();
        if !replay {
            attachments::validate(&self.project_files_dir(&project.id), &refs)?;
        }
        let author = req.author;
        let appended = append_tx(tx, Stream::Project, &project.id, req)?;
        if appended.fresh {
            validate_project_mentions(tx, author, &value, &project.bots)?;
            // A firing resumes Tasks; only the runtime may write one.
            if value["type"].as_str() == Some(WAKE_EVENT_TYPE) && author != RUNTIME_AUTHOR {
                bail!("a wake firing is written by Tearoom alone");
            }
            apply_wake_firing(tx, &project, &value)?;
            apply_wake_effects(tx, &project.id, &appended.record, &value)?;
            apply_owner_policy_approval_tx(
                tx,
                Stream::Project,
                &project.id,
                &appended.record,
                &value,
            )?;
            enqueue_mentions(tx, &project, &appended.record, &value)?;
        }
        Ok(appended.record)
    }

    /// Start one fresh conversation slice: append the owner-authored boundary,
    /// acknowledge every inbox item that existed before it, and clear knock
    /// backoff in the same write transaction. Later inbox rows stay unread.
    pub fn start_new_session(&self, project_ref: &str, bot_ref: &str) -> Result<(Record, u64)> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let project = resolve_project_tx(&tx, project_ref)?;
        let bot = resolve_bot_tx(&tx, bot_ref)?;
        if !project.bots.contains(&bot.id) {
            bail!("Bot {:?} is not on Project roster", bot.name);
        }
        let inbox_through: i64 = tx.query_row(
            "SELECT COALESCE(MAX(inbox_seq),0) FROM bot_inbox
             WHERE project_id=?1 AND bot_id=?2",
            params![project.id, bot.id],
            |row| row.get(0),
        )?;
        let content = json!({
            "type": "session_reset",
            "bot": bot.id,
            "text": "Started a new session",
            "inbox_through": inbox_through,
        })
        .to_string();
        let record = append_tx(
            &tx,
            Stream::Project,
            &project.id,
            AppendRequest {
                author: crate::core::OWNER_AUTHOR,
                content: &content,
                idempotency_key: "",
                allow_runtime_author: false,
            },
        )?
        .record;
        let acknowledged = tx.execute(
            "UPDATE bot_inbox SET acked_at=?3
             WHERE project_id=?1 AND bot_id=?2 AND acked_at IS NULL",
            params![project.id, bot.id, chrono::Utc::now().to_rfc3339()],
        )? as u64;
        reset_knock_tx(&tx, &project.id, &bot.id)?;
        tx.commit()?;
        Ok((record, acknowledged))
    }

    pub fn append_task(&self, task_ref: &str, req: AppendRequest<'_>) -> Result<Record> {
        self.append_task_comment(task_ref, req, &[])
    }

    /// Append a Task Record and atomically notify assigned/mentioned Bots in
    /// their Direct Project mailboxes when the Task is open.
    pub fn append_task_comment(
        &self,
        task_ref: &str,
        req: AppendRequest<'_>,
        notify_bots: &[String],
    ) -> Result<Record> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let record = self.append_task_comment_tx(&tx, task_ref, req, notify_bots)?;
        tx.commit()?;
        Ok(record)
    }

    pub(super) fn append_task_comment_tx(
        &self,
        tx: &rusqlite::Transaction<'_>,
        task_ref: &str,
        req: AppendRequest<'_>,
        notify_bots: &[String],
    ) -> Result<Record> {
        let task = resolve_task_tx(tx, task_ref)?;
        let value: Value = serde_json::from_str(req.content)?;
        let refs = attachments::from_content(&value)?;
        let replay = !req.idempotency_key.is_empty()
            && used_key_tx(tx, Stream::Task, &task.id, req.author, req.idempotency_key)?.is_some();
        if !replay {
            attachments::validate(&self.task_files_dir(&task.id), &refs)?;
        }
        let mut seen: Vec<String> = Vec::new();
        if !task.status.is_closed() {
            for bot_ref in notify_bots {
                let bot = resolve_bot_tx(tx, bot_ref)?;
                if !seen.contains(&bot.id) {
                    seen.push(bot.id);
                }
            }
        }
        let enriched = with_woke_recipients(req.content, &seen);
        let req = AppendRequest {
            content: &enriched,
            ..req
        };
        let appended = append_tx(tx, Stream::Task, &task.id, req)?;
        if appended.fresh {
            apply_owner_policy_approval_tx(tx, Stream::Task, &task.id, &appended.record, &value)?;
        }
        if appended.fresh && !seen.is_empty() {
            let value: Value = serde_json::from_str(appended.record.content.get())?;
            let text = value
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let summary = if text.is_empty() {
                format!("Task #{} {}", task.number, task.title)
            } else {
                format!("Task #{} {}: {text}", task.number, task.title)
            };
            let source = Source::TaskComment {
                task: &task.id,
                seq: appended.record.seq,
            };
            for bot_id in &seen {
                enqueue_bot_direct_tx(tx, bot_id, source, &summary)?;
            }
        }
        Ok(appended.record)
    }
}

/// Every stored Project recipient is either the owner or a Bot on that
/// Project. Keep this at the append boundary so structured CLI writes and
/// runtime-generated Records cannot leave an undeliverable mention behind.
fn validate_project_mentions(
    tx: &rusqlite::Transaction<'_>,
    author: &str,
    value: &Value,
    roster: &[String],
) -> Result<()> {
    let Some(mentions) = value.get("mentions") else {
        return Ok(());
    };
    let Some(mentions) = mentions.as_array() else {
        bail!("mentions must be a JSON array")
    };
    let task_wake = value["type"].as_str() == Some(WAKE_EVENT_TYPE)
        && value["wake_event"]["task"].as_str().is_some();
    for mention in mentions {
        let Some(recipient) = mention.as_str() else {
            bail!("mentions must contain recipient strings")
        };
        if recipient != crate::core::OWNER_AUTHOR
            && !roster.iter().any(|id| id == recipient)
            && !(task_wake && (author == RUNTIME_AUTHOR || resolve_bot_tx(tx, recipient).is_ok()))
        {
            bail!("recipient {recipient:?} is not on the Project roster")
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::TaskStatus;

    #[test]
    fn task_bound_wake_firing_routes_to_direct_inbox_on_decoupled_project() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("helper", &["echo".into()]).unwrap();
        let project = store.create_project("Board", &[]).unwrap();
        let task = store
            .create_task(&project.id, "Wait test", "", &[])
            .unwrap();
        store
            .transition_task(
                &task.id,
                TaskStatus::InProgress,
                "Working",
                crate::core::OWNER_AUTHOR,
                "",
            )
            .unwrap();
        let wake_json = json!({
            "text": "Check external reply",
            "wake": {"task": task.id, "to": [bot.id], "in": 60}
        })
        .to_string();
        let wake_rec = store
            .append_project(
                &project.id,
                AppendRequest {
                    author: crate::core::OWNER_AUTHOR,
                    content: &wake_json,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        assert_eq!(
            store.resolve_task(&task.id).unwrap().status,
            TaskStatus::Waiting
        );
        let firing = json!({
            "type": WAKE_EVENT_TYPE,
            "source_seq": wake_rec.seq,
            "mentions": [bot.id],
            "text": "Check external reply",
            "wake_event": {"ending": "fired", "task": task.id, "occurrence": 1}
        })
        .to_string();
        store
            .append_project(
                &project.id,
                AppendRequest {
                    author: RUNTIME_AUTHOR,
                    content: &firing,
                    idempotency_key: "fire-1",
                    allow_runtime_author: true,
                },
            )
            .unwrap();
        let updated = store.resolve_task(&task.id).unwrap();
        assert_eq!(updated.status, TaskStatus::InProgress);
        assert_eq!(updated.waiting_wake_seq, None);
        let direct = store.bot_direct_project(&bot.id).unwrap().unwrap();
        assert!(store
            .task_inbox(&task.id, &bot.id, false)
            .unwrap()
            .is_empty());
        let inbox = store.inbox(&direct, &bot.id, false).unwrap();
        assert_eq!(inbox.len(), 1);
        assert_eq!(inbox[0].kind, "wake");
        assert_eq!(inbox[0].ref_id, wake_rec.seq.to_string());
        assert!(inbox[0].summary.contains(&format!("Task #{}", task.number)));
    }
}
