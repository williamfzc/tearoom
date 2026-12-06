//! The Store's Record boundary. `append_project` commits a Record together
//! with everything it causes in one `BEGIN IMMEDIATE` transaction — unread
//! inbox rows for the Bots it addresses, the Task-side of a wake — so an event
//! and its notification can never land apart. Reads are pure and bounded by
//! the caller.
use super::projects::resolve_project_tx;
use super::record_effects::{apply_wake_effects, apply_wake_firing, enqueue_mentions};
use super::streams::{append_tx, used_key_tx, Stream};
use super::tasks::resolve_task_tx;
use super::Store;
use crate::core::{AppendRequest, Record, RUNTIME_AUTHOR, WAKE_EVENT_TYPE};
use anyhow::{bail, Result};
use rusqlite::TransactionBehavior;
use serde_json::Value;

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
        let author = req.author;
        let appended = append_tx(&tx, Stream::Project, &project.id, req)?;
        if appended.fresh {
            let value: Value = serde_json::from_str(appended.record.content.get())?;
            validate_project_mentions(&value, &project.bots)?;
            // A firing resumes Tasks; only the runtime may write one.
            if value["type"].as_str() == Some(WAKE_EVENT_TYPE) && author != RUNTIME_AUTHOR {
                bail!("a wake firing is written by Tearoom alone");
            }
            apply_wake_firing(&tx, &project.id, &value)?;
            apply_wake_effects(&tx, &project.id, &appended.record, &value)?;
            enqueue_mentions(&tx, &project, &appended.record, &value)?;
        }
        let record = appended.record;
        tx.commit()?;
        Ok(record)
    }

    pub fn append_task(&self, task_ref: &str, req: AppendRequest<'_>) -> Result<Record> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = resolve_task_tx(&tx, task_ref)?;
        let record = append_tx(&tx, Stream::Task, &task.id, req)?.record;
        tx.commit()?;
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
