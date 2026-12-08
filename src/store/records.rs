//! The Store's Record boundary. `append_project` commits a Record together
//! with everything it causes in one `BEGIN IMMEDIATE` transaction — unread
//! inbox rows for the Bots it addresses, the Task-side of a wake — so an event
//! and its notification can never land apart. Reads are pure and bounded by
//! the caller.
use super::attachments;
use super::bots::{ensure_direct_project_tx, resolve_bot_tx};
use super::inbox::{enqueue_tx, Source};
use super::knocks::reset_knock_tx;
use super::projects::resolve_project_tx;
use super::record_effects::{apply_wake_effects, apply_wake_firing, enqueue_mentions};
use super::streams::{append_tx, used_key_tx, Stream};
use super::task_events::with_woke_recipients;
use super::tasks::resolve_task_tx;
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
        let project = resolve_project_tx(&tx, project_ref)?;
        let value: Value = serde_json::from_str(req.content)?;
        let refs = attachments::from_content(&value)?;
        let replay = !req.idempotency_key.is_empty()
            && used_key_tx(
                &tx,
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
        let appended = append_tx(&tx, Stream::Project, &project.id, req)?;
        if appended.fresh {
            validate_project_mentions(&value, &project.bots)?;
            // A firing resumes Tasks; only the runtime may write one.
            if value["type"].as_str() == Some(WAKE_EVENT_TYPE) && author != RUNTIME_AUTHOR {
                bail!("a wake firing is written by Tearoom alone");
            }
            apply_wake_firing(&tx, &project, &value)?;
            apply_wake_effects(&tx, &project.id, &appended.record, &value)?;
            enqueue_mentions(&tx, &project, &appended.record, &value)?;
        }
        let record = appended.record;
        tx.commit()?;
        Ok(record)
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

    /// Append a Task Record and atomically notify assigned/mentioned Bots on
    /// their implicit direct Project mailboxes.
    pub fn append_task_comment(
        &self,
        task_ref: &str,
        req: AppendRequest<'_>,
        notify_bots: &[String],
    ) -> Result<Record> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = resolve_task_tx(&tx, task_ref)?;
        let value: Value = serde_json::from_str(req.content)?;
        let refs = attachments::from_content(&value)?;
        let replay = !req.idempotency_key.is_empty()
            && used_key_tx(&tx, Stream::Task, &task.id, req.author, req.idempotency_key)?.is_some();
        if !replay {
            attachments::validate(&self.task_files_dir(&task.id), &refs)?;
        }
        let mut seen: Vec<(String, String)> = Vec::new();
        for bot_ref in notify_bots {
            let bot = resolve_bot_tx(&tx, bot_ref)?;
            if seen.iter().any(|(id, _)| id == &bot.id) {
                continue;
            }
            seen.push((bot.id, bot.name));
        }
        let woke_ids: Vec<String> = seen.iter().map(|(id, _)| id.clone()).collect();
        let enriched = with_woke_recipients(req.content, &woke_ids);
        let req = AppendRequest {
            content: &enriched,
            ..req
        };
        let appended = append_tx(&tx, Stream::Task, &task.id, req)?;
        let mut direct_dirs = Vec::new();
        if appended.fresh && !seen.is_empty() {
            let value: Value = serde_json::from_str(appended.record.content.get())?;
            let text = value
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let summary = if text.is_empty() {
                format!("#{} {}", task.number, task.title)
            } else {
                format!("#{} {}: {text}", task.number, task.title)
            };
            let source = Source::TaskComment {
                task: &task.id,
                seq: appended.record.seq,
            };
            for (bot_id, bot_name) in &seen {
                let direct_id = ensure_direct_project_tx(&tx, bot_id, bot_name)?;
                enqueue_tx(&tx, &direct_id, bot_id, source, &summary)?;
                direct_dirs.push(direct_id);
            }
        }
        let record = appended.record;
        tx.commit()?;
        drop(conn);
        for direct_id in direct_dirs {
            self.ensure_project_files_dir(&direct_id)?;
        }
        Ok(record)
    }
}

/// Every stored Project recipient is either the owner or a Bot on that
/// Project. Keep this at the append boundary so structured CLI writes and
/// runtime-generated Records cannot leave an undeliverable mention behind.
fn validate_project_mentions(value: &Value, roster: &[String]) -> Result<()> {
    let Some(mentions) = value.get("mentions") else {
        return Ok(());
    };
    let Some(mentions) = mentions.as_array() else {
        bail!("mentions must be a JSON array")
    };
    for mention in mentions {
        let Some(recipient) = mention.as_str() else {
            bail!("mentions must contain recipient strings")
        };
        if recipient != crate::core::OWNER_AUTHOR && !roster.iter().any(|id| id == recipient) {
            bail!("recipient {recipient:?} is not on the Project roster")
        }
    }
    Ok(())
}
