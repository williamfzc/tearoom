//! Per-scope staged message buffer sitting in front of immutable Project and
//! Task Records. Messages wait here while a Bot is working so they can be
//! edited, withdrawn, or steered before committing atomically to a Record + inbox.
use super::{bot_threads::bot_direct_project_tx, bots::resolve_bot_tx, Store};
use crate::core::{generate_id, Record};
use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod sql;
use sql::{
    commit_staged_tx, find_next_unpaused_tx, get_staged_tx, list_matching_tx, read_staged_row,
    resolve_scope_tx, resolve_target_bots_tx, SELECT_COLS,
};
pub(super) use sql::{delete_staged_scope_tx, pause_orphaned_messages, pause_staged_for_bot_tx};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueueScope {
    Project,
    Task,
}

impl QueueScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Task => "task",
        }
    }
    pub fn parse(raw: &str) -> Result<Self> {
        match raw {
            "project" => Ok(Self::Project),
            "task" => Ok(Self::Task),
            _ => bail!("unknown queue scope {raw:?}; expected \"project\" or \"task\""),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StagedMessage {
    pub id: String,
    pub scope_type: QueueScope,
    pub scope_id: String,
    pub author: String,
    pub target_bots: Vec<String>,
    pub content: Value,
    pub position: i64,
    pub paused: bool,
    pub created: String,
    pub updated: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PoppedStaged {
    pub staged: StagedMessage,
    pub record: Record,
}

pub struct EnqueueStagedRequest<'a> {
    pub scope_type: QueueScope,
    pub scope_id: &'a str,
    pub author: &'a str,
    pub target_bots: &'a [String],
    pub content: &'a Value,
}

impl Store {
    pub fn enqueue_staged(&self, req: EnqueueStagedRequest<'_>) -> Result<StagedMessage> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let scope_id = resolve_scope_tx(&tx, req.scope_type, req.scope_id)?;
        sql::validate_staged_content(self, req.scope_type, &scope_id, req.content)?;
        let target_bots = resolve_target_bots_tx(&tx, req.scope_type, &scope_id, req.target_bots)?;
        let position: i64 = tx.query_row(
            "SELECT COALESCE(MAX(position),0)+1 FROM staged_messages WHERE scope_type=?1 AND scope_id=?2",
            params![req.scope_type.as_str(), scope_id],
            |r| r.get(0),
        )?;
        let id = generate_id("msg", "msg");
        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO staged_messages (id,scope_type,scope_id,author,target_bots_json,content_json,position,paused,created,updated)
             VALUES (?1,?2,?3,?4,?5,?6,?7,0,?8,?8)",
            params![id, req.scope_type.as_str(), scope_id, req.author,
                serde_json::to_string(&target_bots)?, serde_json::to_string(req.content)?, position, now],
        )?;
        let staged = StagedMessage {
            id,
            scope_type: req.scope_type,
            scope_id,
            author: req.author.to_owned(),
            target_bots,
            content: req.content.clone(),
            position,
            paused: false,
            created: now.clone(),
            updated: now,
        };
        tx.commit()?;
        Ok(staged)
    }

    pub fn get_staged_message(&self, id: &str) -> Result<Option<StagedMessage>> {
        let conn = self.conn()?;
        let sql = format!("SELECT {SELECT_COLS} FROM staged_messages WHERE id=?1");
        conn.query_row(&sql, params![id], read_staged_row)
            .optional()
            .map_err(Into::into)
    }

    pub fn list_staged_messages(
        &self,
        scope_type: QueueScope,
        scope_ref: &str,
    ) -> Result<Vec<StagedMessage>> {
        let conn = self.conn()?;
        let scope_id = resolve_scope_tx(&conn, scope_type, scope_ref)?;
        list_matching_tx(&conn, scope_type, Some(&scope_id))
    }

    pub fn update_staged_message(
        &self,
        id: &str,
        content: Option<&Value>,
        target_bots: Option<&[String]>,
    ) -> Result<StagedMessage> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut msg = get_staged_tx(&tx, id)?;
        if let Some(val) = content {
            sql::validate_staged_content(self, msg.scope_type, &msg.scope_id, val)?;
            msg.content = val.clone();
        }
        if let Some(bots) = target_bots {
            msg.target_bots = resolve_target_bots_tx(&tx, msg.scope_type, &msg.scope_id, bots)?;
        }
        msg.updated = Utc::now().to_rfc3339();
        tx.execute(
            "UPDATE staged_messages SET target_bots_json=?2, content_json=?3, updated=?4 WHERE id=?1",
            params![msg.id, serde_json::to_string(&msg.target_bots)?, serde_json::to_string(&msg.content)?, msg.updated],
        )?;
        tx.commit()?;
        Ok(msg)
    }

    pub fn cancel_staged_message(&self, id: &str) -> Result<StagedMessage> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let msg = get_staged_tx(&tx, id)?;
        tx.execute("DELETE FROM staged_messages WHERE id=?1", params![id])?;
        tx.commit()?;
        Ok(msg)
    }

    pub fn pop_next_to_record(
        &self,
        scope_type: QueueScope,
        scope_ref: &str,
        bot_ref: &str,
    ) -> Result<Option<PoppedStaged>> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let scope_id = resolve_scope_tx(&tx, scope_type, scope_ref)?;
        let bot_id = resolve_bot_tx(&tx, bot_ref)?.id;
        let Some(staged) = find_next_unpaused_tx(&tx, scope_type, Some(&scope_id), &bot_id)? else {
            return Ok(None);
        };
        let record = commit_staged_tx(self, &tx, &staged)?;
        tx.commit()?;
        Ok(Some(PoppedStaged { staged, record }))
    }

    pub fn pop_next_staged_for_bot(
        &self,
        project_id: &str,
        bot_id: &str,
    ) -> Result<Option<PoppedStaged>> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut next = find_next_unpaused_tx(&tx, QueueScope::Project, Some(project_id), bot_id)?;
        if next.is_none() && bot_direct_project_tx(&tx, bot_id)?.as_deref() == Some(project_id) {
            next = find_next_unpaused_tx(&tx, QueueScope::Task, None, bot_id)?;
        }
        let Some(staged) = next else {
            return Ok(None);
        };
        let record = commit_staged_tx(self, &tx, &staged)?;
        tx.commit()?;
        Ok(Some(PoppedStaged { staged, record }))
    }

    pub fn send_now_staged_message(&self, id: &str) -> Result<PoppedStaged> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let staged = get_staged_tx(&tx, id)?;
        let record = commit_staged_tx(self, &tx, &staged)?;
        tx.commit()?;
        Ok(PoppedStaged { staged, record })
    }

    /// Atomically commit all staged messages in a scope (even when paused) in
    /// FIFO position order so callers can deliver a single coalesced nudge or
    /// interrupt instead of N sequential pastes.
    pub fn send_now_staged_scope(
        &self,
        scope_type: QueueScope,
        scope_ref: &str,
    ) -> Result<Vec<PoppedStaged>> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let scope_id = resolve_scope_tx(&tx, scope_type, scope_ref)?;
        let items = list_matching_tx(&tx, scope_type, Some(&scope_id))?;
        let mut popped = Vec::with_capacity(items.len());
        for staged in items {
            let record = commit_staged_tx(self, &tx, &staged)?;
            popped.push(PoppedStaged { staged, record });
        }
        tx.commit()?;
        Ok(popped)
    }

    pub fn pause_staged_scope(
        &self,
        scope_type: QueueScope,
        scope_ref: &str,
        bot_ref: Option<&str>,
    ) -> Result<u64> {
        self.set_paused_scope(scope_type, Some(scope_ref), bot_ref, true)
    }

    pub fn resume_staged_scope(
        &self,
        scope_type: QueueScope,
        scope_ref: &str,
        bot_ref: Option<&str>,
    ) -> Result<u64> {
        self.set_paused_scope(scope_type, Some(scope_ref), bot_ref, false)
    }

    pub fn pause_staged_for_bot(&self, scope_type: QueueScope, bot_ref: &str) -> Result<u64> {
        self.set_paused_scope(scope_type, None, Some(bot_ref), true)
    }

    pub fn has_unpaused_staged_messages(&self) -> Result<bool> {
        let conn = self.conn()?;
        let n: i64 = conn.query_row(
            "SELECT COUNT(*) FROM staged_messages WHERE paused=0",
            [],
            |r| r.get(0),
        )?;
        Ok(n > 0)
    }

    fn set_paused_scope(
        &self,
        scope_type: QueueScope,
        scope_ref: Option<&str>,
        bot_ref: Option<&str>,
        paused: bool,
    ) -> Result<u64> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let scope_id = scope_ref
            .map(|r| resolve_scope_tx(&tx, scope_type, r))
            .transpose()?;
        let bot_id = bot_ref
            .map(|r| resolve_bot_tx(&tx, r).map(|b| b.id))
            .transpose()?;
        let now = Utc::now().to_rfc3339();
        let mut changed = 0u64;
        for msg in list_matching_tx(&tx, scope_type, scope_id.as_deref())? {
            if msg.paused == paused
                || bot_id
                    .as_deref()
                    .is_some_and(|b| !msg.target_bots.iter().any(|id| id == b))
            {
                continue;
            }
            if !paused {
                resolve_target_bots_tx(&tx, msg.scope_type, &msg.scope_id, &msg.target_bots)?;
            }
            tx.execute(
                "UPDATE staged_messages SET paused=?2, updated=?3 WHERE id=?1",
                params![msg.id, i64::from(paused), now],
            )?;
            changed += 1;
        }
        tx.commit()?;
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::OWNER_AUTHOR;
    use serde_json::json;

    #[test]
    fn enqueue_list_update_cancel_and_pop_project_messages() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Agy", &["echo".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();

        let first = store
            .enqueue_staged(EnqueueStagedRequest {
                scope_type: QueueScope::Project,
                scope_id: &project.id,
                author: OWNER_AUTHOR,
                target_bots: std::slice::from_ref(&bot.id),
                content: &json!({"text": "first", "mentions": [&bot.id]}),
            })
            .unwrap();
        let second = store
            .enqueue_staged(EnqueueStagedRequest {
                scope_type: QueueScope::Project,
                scope_id: &project.id,
                author: OWNER_AUTHOR,
                target_bots: std::slice::from_ref(&bot.id),
                content: &json!({"text": "second", "mentions": [&bot.id]}),
            })
            .unwrap();
        assert_eq!(first.position, 1);
        assert_eq!(second.position, 2);

        let edited = store
            .update_staged_message(
                &first.id,
                Some(&json!({"text": "first edited", "mentions": [&bot.id]})),
                None,
            )
            .unwrap();
        assert_eq!(edited.content["text"], "first edited");

        let listed = store
            .list_staged_messages(QueueScope::Project, &project.id)
            .unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].id, first.id);

        assert_eq!(
            store
                .pause_staged_scope(QueueScope::Project, &project.id, Some(&bot.id))
                .unwrap(),
            2
        );
        assert!(store
            .pop_next_to_record(QueueScope::Project, &project.id, &bot.id)
            .unwrap()
            .is_none());
        assert_eq!(
            store
                .resume_staged_scope(QueueScope::Project, &project.id, Some(&bot.id))
                .unwrap(),
            2
        );

        let popped = store
            .pop_next_to_record(QueueScope::Project, &project.id, &bot.id)
            .unwrap()
            .expect("expected first staged message");
        assert_eq!(popped.staged.id, first.id);
        assert_eq!(popped.record.seq, 1);
        let inbox = store.inbox(&project.id, &bot.id, false).unwrap();
        assert_eq!(inbox.len(), 1);
        assert_eq!(inbox[0].summary, "first edited");

        let canceled = store.cancel_staged_message(&second.id).unwrap();
        assert_eq!(canceled.id, second.id);
        assert!(store
            .list_staged_messages(QueueScope::Project, &project.id)
            .unwrap()
            .is_empty());
        assert_eq!(store.read_project(&project.id, 0, None).unwrap().len(), 1);
    }

    #[test]
    fn send_now_pops_even_when_paused_and_routes_task_to_direct_inbox() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Helper", &["echo".into()]).unwrap();
        let direct = store.bot_direct_project(&bot.id).unwrap().unwrap();
        let project = store.create_project("Board", &[]).unwrap();
        let task = store
            .create_task_with_author(
                &project.id,
                "Queue test",
                "",
                &[],
                std::slice::from_ref(&bot.id),
                OWNER_AUTHOR,
            )
            .unwrap();

        let staged = store
            .enqueue_staged(EnqueueStagedRequest {
                scope_type: QueueScope::Task,
                scope_id: &task.id,
                author: OWNER_AUTHOR,
                target_bots: std::slice::from_ref(&bot.id),
                content: &json!({"text": "urgent steer", "mentions": [&bot.id]}),
            })
            .unwrap();
        assert_eq!(
            store
                .pause_staged_scope(QueueScope::Task, &task.id, Some(&bot.id))
                .unwrap(),
            1
        );
        let popped = store.send_now_staged_message(&staged.id).unwrap();
        assert_eq!(popped.staged.id, staged.id);
        assert!(store
            .list_staged_messages(QueueScope::Task, &task.id)
            .unwrap()
            .is_empty());
        let inbox = store.inbox(&direct, &bot.id, false).unwrap();
        assert_eq!(inbox.len(), 1);
        assert!(inbox[0].summary.contains("urgent steer"));
    }

    #[test]
    fn send_now_staged_scope_commits_all_items_fifo_even_when_paused() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Agy", &["echo".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        for text in ["first", "second", "third"] {
            store
                .enqueue_staged(EnqueueStagedRequest {
                    scope_type: QueueScope::Project,
                    scope_id: &project.id,
                    author: OWNER_AUTHOR,
                    target_bots: std::slice::from_ref(&bot.id),
                    content: &json!({"text": text, "mentions": [&bot.id]}),
                })
                .unwrap();
        }
        store
            .pause_staged_scope(QueueScope::Project, &project.id, Some(&bot.id))
            .unwrap();

        let popped = store
            .send_now_staged_scope(QueueScope::Project, &project.id)
            .unwrap();
        let texts: Vec<_> = popped
            .iter()
            .map(|p| p.staged.content["text"].as_str().unwrap())
            .collect();
        assert_eq!(texts, vec!["first", "second", "third"]);
        assert!(store
            .list_staged_messages(QueueScope::Project, &project.id)
            .unwrap()
            .is_empty());
        assert_eq!(store.inbox(&project.id, &bot.id, false).unwrap().len(), 3);
    }
}
